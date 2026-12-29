import { beforeEach, describe, it } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { renderToStaticMarkup } from "react-dom/server";

import App from "../App";
import { AiRouterCard } from "../components/processing/AiRouterCard";
import { ConnectionGuideBanner } from "../components/input/ConnectionGuideBanner";
import { KeyframesQueue } from "../components/output/KeyframesQueue";
import { NewsGuardBanner } from "../components/input/NewsGuardBanner";
import { OnboardingTour, TOUR_STEPS } from "../components/chrome/OnboardingTour";
import { OverlayWireStatus } from "../components/output/OverlayWireStatus";
import { SurvivalMetrics } from "../components/input/SurvivalMetrics";
import { TopBar } from "../components/chrome/TopBar";
import {
  applyHitlApprovePreview,
  applyHitlRejectPreview,
  computeStrategyJournalEntries,
} from "../lib/cockpitLogic";
import {
  hasSeenTour,
  loadJournal,
  makeEntry,
  markTourSeen,
  saveJournal,
  type JournalEntry,
} from "../lib/journal";
import { computeNewsWindowState, resolveNewsBannerData } from "../lib/news";
import {
  INITIAL_COCKPIT_STATE,
  type CockpitState,
  type StrategyContract,
} from "../types/strategy";

function installMemoryStorage(): Map<string, string> {
  const store = new Map<string, string>();
  const mockStorage: Storage = {
    get length() {
      return store.size;
    },
    clear() {
      store.clear();
    },
    getItem(key: string) {
      return store.has(key) ? store.get(key)! : null;
    },
    key(index: number) {
      return Array.from(store.keys())[index] ?? null;
    },
    removeItem(key: string) {
      store.delete(key);
    },
    setItem(key: string, value: string) {
      store.set(key, String(value));
    },
  };
  Object.defineProperty(globalThis, "localStorage", {
    value: mockStorage,
    configurable: true,
    writable: true,
  });
  return store;
}

describe("TradeWire M2 Frontend Tests", () => {
  let backingStore: Map<string, string>;

  beforeEach(() => {
    backingStore = installMemoryStorage();
  });

  it("initial state prevents false green flash before hydration", () => {
    assert.equal(INITIAL_COCKPIT_STATE.account.connected, false);
    assert.equal(INITIAL_COCKPIT_STATE.account.overlay_attached, false);
    assert.equal(INITIAL_COCKPIT_STATE.mt5_detected, false);
    assert.equal(INITIAL_COCKPIT_STATE.ea_attached, false);
    assert.equal(INITIAL_COCKPIT_STATE.ack, null);
    assert.equal(INITIAL_COCKPIT_STATE.pending_proposal, null);
    assert.equal(INITIAL_COCKPIT_STATE.strategy.mode_ea, "am");
    assert.equal(INITIAL_COCKPIT_STATE.strategy.volume, 0.02);
    assert.equal(INITIAL_COCKPIT_STATE.strategy.multiplier, 1.3);
  });

  it("computes news countdown and [-900s, +900s] Pre-News window accurately", () => {
    const eventTimeUtc = 1_766_674_200; // fixed epoch seconds

    const resolved = resolveNewsBannerData(null, {
      title: "USD CPI m/m",
      impact: "HIGH",
      event_time_utc: eventTimeUtc,
      pre_news_active: false,
      min_distance: 120,
    });
    assert.ok(resolved);
    assert.equal(resolved.eventTimeUtc, eventTimeUtc);

    // T - 3600s -> outside window
    const farBefore = computeNewsWindowState(
      eventTimeUtc,
      (eventTimeUtc - 3600) * 1000
    );
    assert.equal(farBefore.inPreNewsWindow, false);
    assert.equal(farBefore.guardActive, false);
    assert.equal(farBefore.countdownLabel, "T-01:00:00");

    // T - 900s -> exact start boundary
    const preStart = computeNewsWindowState(
      eventTimeUtc,
      (eventTimeUtc - 900) * 1000
    );
    assert.equal(preStart.inPreNewsWindow, true);
    assert.equal(preStart.guardActive, true);
    assert.equal(preStart.countdownLabel, "T-00:15:00");

    // T + 450s -> post-news active window
    const postMid = computeNewsWindowState(
      eventTimeUtc,
      (eventTimeUtc + 450) * 1000
    );
    assert.equal(postMid.inPreNewsWindow, true);
    assert.equal(postMid.guardActive, true);
    assert.equal(postMid.countdownLabel, "T+00:07:30");

    // T + 900s -> exact end boundary
    const postEnd = computeNewsWindowState(
      eventTimeUtc,
      (eventTimeUtc + 900) * 1000
    );
    assert.equal(postEnd.inPreNewsWindow, true);
    assert.equal(postEnd.guardActive, true);
    assert.equal(postEnd.countdownLabel, "T+00:15:00");

    // T + 901s -> exited window
    const afterWindow = computeNewsWindowState(
      eventTimeUtc,
      (eventTimeUtc + 901) * 1000
    );
    assert.equal(afterWindow.inPreNewsWindow, false);
    assert.equal(afterWindow.guardActive, false);
    assert.equal(afterWindow.countdownLabel, "00:00:00");

    const bannerHtml = renderToStaticMarkup(
      <NewsGuardBanner
        news={null}
        newsGuard={{
          title: "USD CPI m/m",
          impact: "HIGH",
          event_time_utc: eventTimeUtc,
          pre_news_active: false,
          min_distance: 120,
        }}
        nowMs={(eventTimeUtc - 600) * 1000}
      />
    );
    assert.match(bannerHtml, /PRE-NEWS ACTIVE/);
    assert.match(bannerHtml, /T-00:10:00/);
    assert.match(bannerHtml, /font-mono-num/);
  });

  it("persists journal under tradewire.journal.v1, enforces max 200 entries, and clears cleanly", () => {
    assert.deepEqual(loadJournal(), []);

    const many: JournalEntry[] = Array.from({ length: 240 }, (_, i) =>
      makeEntry("COMPOSE", `Entry ${i}`, `Detail ${i}`, 100 + i)
    );
    saveJournal(many);

    const raw = backingStore.get("tradewire.journal.v1");
    assert.ok(raw);
    const loaded = loadJournal();
    assert.equal(loaded.length, 200);
    assert.equal(loaded[0].title, "Entry 0");
    assert.equal(loaded[199].title, "Entry 199");

    saveJournal([]);
    assert.deepEqual(loadJournal(), []);
  });

  it("suppresses spurious initial-mount journal entry and deduplicates HIT keyframes", () => {
    const base = INITIAL_COCKPIT_STATE.strategy;

    // Initial mount / unchanged rev: 0 entries
    assert.deepEqual(computeStrategyJournalEntries(base, base, null), []);

    // Real COMPOSE rev change: 1 COMPOSE entry
    const rev106: StrategyContract = {
      ...base,
      rev: 106,
      analysis_vi: "Cập nhật buy_zone mới",
      keyframes: [
        {
          id: "kf-1",
          trigger_type: "price_cross",
          price: 3655,
          time_utc: null,
          action: "SELL",
          note: "Kháng cự H1",
          status: "PENDING",
        },
      ],
    };
    const composeEntries = computeStrategyJournalEntries(base, rev106, {
      kind: "COMPOSE",
      title: "Compose thủ công",
    });
    assert.equal(composeEntries.length, 1);
    assert.equal(composeEntries[0].kind, "COMPOSE");
    assert.equal(composeEntries[0].rev, 106);

    // Keyframe transitions PENDING -> HIT alongside rev bump
    const rev107Hit: StrategyContract = {
      ...rev106,
      rev: 107,
      keyframes: [{ ...rev106.keyframes[0], status: "HIT" }],
    };
    const hitEntries = computeStrategyJournalEntries(rev106, rev107Hit, null);
    assert.equal(hitEntries.length, 2);
    assert.equal(hitEntries[0].kind, "AI");
    assert.equal(hitEntries[1].kind, "KEYFRAME");

    // Subsequent update keeping same HIT keyframe must NOT emit duplicate KEYFRAME entry
    const rev108StillHit: StrategyContract = {
      ...rev107Hit,
      rev: 108,
    };
    const nextEntries = computeStrategyJournalEntries(
      rev107Hit,
      rev108StillHit,
      null
    );
    assert.equal(nextEntries.length, 1);
    assert.equal(nextEntries[0].kind, "AI");
  });

  it("manages tradewire.onboarding.v1 flag and keeps all tour step targets in App", () => {
    assert.equal(hasSeenTour(), false);
    markTourSeen();
    assert.equal(backingStore.get("tradewire.onboarding.v1"), "1");
    assert.equal(hasSeenTour(), true);

    assert.equal(TOUR_STEPS.length, 10);
    const appHtml = renderToStaticMarkup(<App />);
    assert.match(appHtml, /h-screen overflow-hidden/);
    assert.match(appHtml, /grid-cols-3/);
    for (const step of TOUR_STEPS) {
      if (step.target) {
        assert.ok(
          appHtml.includes(`id="${step.target}"`),
          `Expected App markup to include tour target id="${step.target}"`
        );
      }
    }

    const tourHtml = renderToStaticMarkup(<OnboardingTour onFinish={() => {}} />);
    assert.match(tourHtml, /1 \/ 10/);
    assert.match(tourHtml, /Tiếp/);
    assert.match(tourHtml, /Bỏ qua/);
  });

  it("renders TopBar connection status, aria-pressed pin state, and new-user guidance", () => {
    const offlineBar = renderToStaticMarkup(
      <TopBar
        connected={false}
        mt5Detected={false}
        eaAttached={false}
        login=""
        mode="AUTO_PILOT"
        pinned={false}
        journalCount={0}
        onModeChange={() => {}}
        onTogglePin={() => {}}
        onOpenJournal={() => {}}
        onOpenHelp={() => {}}
      />
    );
    assert.match(offlineBar, /MT5 Offline/);
    assert.match(offlineBar, /aria-pressed="false"/);
    assert.doesNotMatch(offlineBar, /MT5 Connected/);

    const waitingEaBar = renderToStaticMarkup(
      <TopBar
        connected={false}
        mt5Detected={true}
        eaAttached={false}
        login="184185280"
        mode="HITL"
        pinned={true}
        journalCount={2}
        onModeChange={() => {}}
        onTogglePin={() => {}}
        onOpenJournal={() => {}}
        onOpenHelp={() => {}}
      />
    );
    assert.match(waitingEaBar, /Chờ EA/);
    assert.match(waitingEaBar, /aria-pressed="true"/);

    const connectedBar = renderToStaticMarkup(
      <TopBar
        connected={true}
        mt5Detected={true}
        eaAttached={true}
        login="184185280"
        mode="AUTO_PILOT"
        pinned={false}
        journalCount={0}
        onModeChange={() => {}}
        onTogglePin={() => {}}
        onOpenJournal={() => {}}
        onOpenHelp={() => {}}
      />
    );
    assert.match(connectedBar, /MT5 Connected/);

    const guideNoMt5 = renderToStaticMarkup(
      <ConnectionGuideBanner
        mt5Detected={false}
        eaAttached={false}
        connected={false}
      />
    );
    assert.match(guideNoMt5, /Chưa mở MetaTrader 5/);

    const guideNoEa = renderToStaticMarkup(
      <ConnectionGuideBanner
        mt5Detected={true}
        eaAttached={false}
        connected={false}
      />
    );
    assert.match(guideNoEa, /TradeWire_EA/);
    assert.match(guideNoEa, /XAUUSD/);

    const guideConnected = renderToStaticMarkup(
      <ConnectionGuideBanner
        mt5Detected={true}
        eaAttached={true}
        connected={true}
      />
    );
    assert.equal(guideConnected, "");
  });

  it("renders HITL pending_proposal Approve/Reject UI and transitions cleanly", () => {
    const proposal: StrategyContract = {
      ...INITIAL_COCKPIT_STATE.strategy,
      rev: 106,
      mode: "HITL",
      buy_zone: { low: 3630.0, high: 3634.0 },
      sell_zone: null,
      distance: 150,
      takeprofit: 30,
      analysis_vi: "Đề xuất dời vùng mua xuống 3630-3634.",
    };

    const html = renderToStaticMarkup(
      <AiRouterCard
        provider="gemini"
        aiStatus="ready"
        latencyMs={950}
        modelUsed="gemini-4-helium"
        analysisVi="Hiện tại giữ nguyên."
        mode="HITL"
        pendingProposal={proposal}
        onProviderChange={() => {}}
        onApproveProposal={() => {}}
        onRejectProposal={() => {}}
      />
    );
    assert.match(html, /Đề xuất AI chờ duyệt \(HITL\)/);
    assert.match(html, /Duyệt \(Approve\)/);
    assert.match(html, /Bỏ qua \(Reject\)/);
    assert.match(html, /3,630\.0–3,634\.0/);

    const hitlState: CockpitState = {
      ...INITIAL_COCKPIT_STATE,
      strategy: { ...INITIAL_COCKPIT_STATE.strategy, rev: 105, mode: "HITL" },
      pending_proposal: proposal,
    };

    const approved = applyHitlApprovePreview(hitlState);
    assert.equal(approved.pending_proposal, null);
    assert.equal(approved.strategy.rev, 106);
    assert.equal(approved.strategy.distance, 150);

    const rejected = applyHitlRejectPreview(hitlState);
    assert.equal(rejected.pending_proposal, null);
    assert.equal(rejected.strategy.rev, 105);
  });

  it("renders SurvivalMetrics, OverlayWireStatus, KeyframesQueue, and enforces tabular-nums", () => {
    const css = readFileSync("src/index.css", "utf8");
    assert.match(css, /font-variant-numeric:\s*tabular-nums/);

    const metricsHtml = renderToStaticMarkup(
      <SurvivalMetrics
        account={{
          ...INITIAL_COCKPIT_STATE.account,
          connected: true,
          equity: 13177.84,
          xau_available_equity: 9177.84,
          btc_open: true,
          daily_pnl_cents: 145,
          daily_goal_cents: 200,
        }}
        btcReserveLock={4000}
        avgBuy={3641.73}
        avgSell={null}
      />
    );
    assert.match(metricsHtml, /Equity \(USD\)/);
    assert.match(metricsHtml, /XAUUSD/);
    assert.match(metricsHtml, /145.*\/.*200c/);
    assert.match(metricsHtml, /BUY 3,641\.73/);
    assert.match(metricsHtml, /font-mono-num/);

    const overlayHtml = renderToStaticMarkup(
      <OverlayWireStatus
        strategy={{
          ...INITIAL_COCKPIT_STATE.strategy,
          mode_ea: "duong",
          volume: 0.03,
          multiplier: 1.5,
          stoploss: -10000,
        }}
        ack={{
          rev: 105,
          login: "184185280",
          applied_at: 1766674201,
          status: "ok",
          error: null,
        }}
        lastSyncMs={250}
        overlayAttached={true}
        flashKey={1}
      />
    );
    assert.match(overlayHtml, /ACK #105/);
    assert.match(overlayHtml, /duong • 0\.03×1\.5/);
    assert.match(overlayHtml, /-10,000c/);
    assert.match(overlayHtml, /sync-flash/);

    const keyframesHtml = renderToStaticMarkup(
      <KeyframesQueue
        keyframes={[
          {
            id: "kf-p",
            trigger_type: "price_cross",
            price: 3655.0,
            time_utc: null,
            action: "SELL",
            note: "Kháng cự H1",
            status: "PENDING",
          },
          {
            id: "kf-t",
            trigger_type: "time_reached",
            price: null,
            time_utc: "2026-12-26T13:30:00Z",
            action: "COMPOSE",
            note: "Phiên Mỹ mở cửa",
            status: "PENDING",
          },
        ]}
      />
    );
    assert.match(keyframesHtml, /3,655\.00/);
    assert.match(keyframesHtml, /13:30 UTC/);
    assert.match(keyframesHtml, /PRICE/);
    assert.match(keyframesHtml, /TIME/);
  });
});
