import { beforeEach, describe, it } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { Children, isValidElement, type ReactElement, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";

import App from "../App";
import { ActionBar } from "../components/chrome/ActionBar";
import { AiRouterCard } from "../components/processing/AiRouterCard";
import { ConnectionGuideBanner } from "../components/input/ConnectionGuideBanner";
import { JournalPanel } from "../components/chrome/JournalPanel";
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
  type JournalKind,
} from "../lib/journal";
import {
  INITIAL_COCKPIT_STATE,
  type CockpitState,
  type OperatingMode,
  type StrategyContract,
} from "../types/strategy";

interface AnyElementProps {
  children?: ReactNode;
  onClick?: () => void;
  onChange?: (event: { target: { value: string } }) => void;
  disabled?: boolean;
  "aria-label"?: string;
  "aria-pressed"?: boolean;
}

function collectElements(
  node: ReactNode,
  predicate: (el: ReactElement<AnyElementProps>) => boolean,
  acc: Array<ReactElement<AnyElementProps>> = []
): Array<ReactElement<AnyElementProps>> {
  if (!node) return acc;
  if (Array.isArray(node)) {
    for (const child of node) collectElements(child, predicate, acc);
    return acc;
  }
  if (isValidElement<AnyElementProps>(node)) {
    if (predicate(node)) {
      acc.push(node);
    }
    if (node.props.children !== undefined) {
      Children.forEach(node.props.children, (child) => {
        collectElements(child, predicate, acc);
      });
    }
  }
  return acc;
}

function textContent(node: ReactNode): string {
  if (typeof node === "string" || typeof node === "number") return String(node);
  if (Array.isArray(node)) return node.map(textContent).join("");
  if (isValidElement<AnyElementProps>(node)) {
    return textContent(node.props.children);
  }
  return "";
}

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

describe("TradeWire Acceptance & UI Contract Tests (TC-E & TC-F)", () => {
  let backingStore: Map<string, string>;

  beforeEach(() => {
    backingStore = installMemoryStorage();
  });

  it("validates TS strategy shape against shared/strategy.schema.json", () => {
    const schema = JSON.parse(
      readFileSync("shared/strategy.schema.json", "utf8")
    ) as { required: string[]; properties: Record<string, unknown> };

    const sample: StrategyContract = {
      ...INITIAL_COCKPIT_STATE.strategy,
      login: "184185280",
      avg_buy: 3641.73,
      avg_sell: null,
      news_guard: {
        title: "USD CPI m/m",
        impact: "HIGH",
        event_time_utc: 1_766_674_200,
        pre_news_active: false,
        min_distance: 120,
      },
    };

    for (const key of schema.required) {
      assert.ok(
        key in sample,
        `INITIAL_COCKPIT_STATE.strategy missing schema required key "${key}"`
      );
    }
    assert.equal(sample.schema_version, 1);
    assert.ok(sample.rev >= 1);
    assert.ok(sample.stoploss <= 0);
  });

  it("TC-E01: ActionBar triggers Compose, Manual, HOLD_GRID and disables when busy", () => {
    const calls: string[] = [];

    const tree = ActionBar({
      busy: false,
      hasPendingProposal: true,
      onCompose: () => calls.push("compose"),
      onManual: () => calls.push("manual"),
      onHoldGrid: () => calls.push("hold_grid"),
    });

    const buttons = collectElements(tree, (el) => el.type === "button");
    assert.equal(buttons.length, 3);

    const composeBtn = buttons.find((b) => textContent(b).includes("Compose"));
    const manualBtn = buttons.find((b) => textContent(b).includes("Manual"));
    const holdBtn = buttons.find((b) => textContent(b).includes("HOLD_GRID"));
    assert.ok(composeBtn && manualBtn && holdBtn);

    composeBtn.props.onClick?.();
    manualBtn.props.onClick?.();
    holdBtn.props.onClick?.();
    assert.deepEqual(calls, ["compose", "manual", "hold_grid"]);

    const busyHtml = renderToStaticMarkup(
      <ActionBar
        busy={true}
        hasPendingProposal={true}
        onCompose={() => {}}
        onManual={() => {}}
        onHoldGrid={() => {}}
      />
    );
    assert.match(busyHtml, /Có đề xuất AI đang chờ duyệt/);
    assert.match(busyHtml, /disabled=""/);

    // Verify 1 journal entry per action transition
    const s0 = INITIAL_COCKPIT_STATE.strategy;
    const sHold: StrategyContract = {
      ...s0,
      rev: s0.rev + 1,
      hold_grid: true,
      buy_zone: null,
      sell_zone: null,
      distance: 2000,
      takeprofit: 20,
    };
    const eHold = computeStrategyJournalEntries(s0, sHold, {
      kind: "HOLD_GRID",
      title: "HOLD_GRID khẩn cấp",
    });
    assert.equal(eHold.length, 1);
    assert.equal(eHold[0].kind, "HOLD_GRID");
    assert.equal(eHold[0].rev, sHold.rev);

    const sManual: StrategyContract = { ...sHold, rev: sHold.rev + 1, mode: "MANUAL" };
    const eManual = computeStrategyJournalEntries(sHold, sManual, {
      kind: "MANUAL",
      title: "Chuyển sang MANUAL",
    });
    assert.equal(eManual.length, 1);
    assert.equal(eManual[0].kind, "MANUAL");
  });

  it("TC-E02: enforces 1280x800 live IDE window geometry and tabular-nums numeric discipline", () => {
    const tauriConf = JSON.parse(
      readFileSync("src-tauri/tauri.conf.json", "utf8")
    ) as { app: { windows: Array<{ width: number; height: number; resizable: boolean }> } };
    const win = tauriConf.app.windows[0];
    assert.equal(win.width, 1280);
    assert.equal(win.height, 800);
    assert.equal(win.resizable, true);

    const css = readFileSync("src/index.css", "utf8");
    assert.match(css, /\.font-mono-num\s*\{[^}]*font-variant-numeric:\s*tabular-nums/);

    const metricsHtml = renderToStaticMarkup(
      <SurvivalMetrics
        account={{
          ...INITIAL_COCKPIT_STATE.account,
          connected: true,
          equity: 13177.84,
          xau_available_equity: 9177.84,
          floating_usd: -4.8,
          floating_pips: -48,
          daily_pnl_cents: 145,
          daily_goal_cents: 200,
        }}
        btcReserveLock={4000}
        avgBuy={3641.73}
        avgSell={null}
      />
    );
    assert.match(metricsHtml, /font-mono-num/);

    const newsHtml = renderToStaticMarkup(
      <NewsGuardBanner
        news={null}
        newsGuard={{
          title: "USD CPI m/m",
          impact: "HIGH",
          event_time_utc: 1_766_674_200,
          pre_news_active: false,
          min_distance: 120,
        }}
        nowMs={1_766_673_600_000}
      />
    );
    assert.match(newsHtml, /font-mono-num/);

    const overlayHtml = renderToStaticMarkup(
      <OverlayWireStatus
        strategy={INITIAL_COCKPIT_STATE.strategy}
        ack={null}
        lastSyncMs={250}
        overlayAttached={false}
        flashKey={0}
      />
    );
    assert.match(overlayHtml, /font-mono-num/);
  });

  it("TC-F01: TopBar pin aria-pressed toggles visual state and invokes mode/pin/journal/help handlers", () => {
    const events: string[] = [];
    const modes: OperatingMode[] = [];

    const unpinnedTree = TopBar({
      connected: true,
      mt5Detected: true,
      eaAttached: true,
      login: "184185280",
      mode: "AUTO_PILOT",
      pinned: false,
      journalCount: 3,
      onModeChange: (m) => modes.push(m),
      onTogglePin: () => events.push("pin"),
      onOpenJournal: () => events.push("journal"),
      onOpenHelp: () => events.push("help"),
    });

    const unpinnedHtml = renderToStaticMarkup(unpinnedTree);
    assert.match(unpinnedHtml, /aria-pressed="false"/);
    assert.match(unpinnedHtml, /rotate-45/);
    assert.match(unpinnedHtml, /fill="none"/);

    const pinBtn = collectElements(
      unpinnedTree,
      (el) => el.type === "button" && el.props["aria-pressed"] !== undefined
    )[0];
    const journalBtn = collectElements(
      unpinnedTree,
      (el) => el.type === "button" && el.props["aria-label"] === "Mở Journal"
    )[0];
    const helpBtn = collectElements(
      unpinnedTree,
      (el) => el.type === "button" && el.props["aria-label"] === "Mở hướng dẫn"
    )[0];
    const modeSelect = collectElements(
      unpinnedTree,
      (el) => el.type === "select"
    )[0];

    assert.ok(pinBtn && journalBtn && helpBtn && modeSelect);
    pinBtn.props.onClick?.();
    journalBtn.props.onClick?.();
    helpBtn.props.onClick?.();
    modeSelect.props.onChange?.({ target: { value: "HITL" } });

    assert.deepEqual(events, ["pin", "journal", "help"]);
    assert.deepEqual(modes, ["HITL"]);

    const pinnedHtml = renderToStaticMarkup(
      <TopBar
        connected={true}
        mt5Detected={true}
        eaAttached={true}
        login="184185280"
        mode="HITL"
        pinned={true}
        journalCount={3}
        onModeChange={() => {}}
        onTogglePin={() => {}}
        onOpenJournal={() => {}}
        onOpenHelp={() => {}}
      />
    );
    assert.match(pinnedHtml, /aria-pressed="true"/);
    assert.match(pinnedHtml, /bg-white\/14/);
    assert.match(pinnedHtml, /fill="currentColor"/);
    assert.doesNotMatch(pinnedHtml, /rotate-45/);
  });

  it("TC-F02 & TC-F03: OnboardingTour auto-opens on first run, skips/persists, reopens via ?, and covers 10 tour targets", () => {
    // Fresh run (no localStorage flag) -> App auto-opens OnboardingTour
    assert.equal(hasSeenTour(), false);
    const firstRunAppHtml = renderToStaticMarkup(<App />);
    assert.match(firstRunAppHtml, /aria-label="Hướng dẫn cho người mới"/);
    assert.match(firstRunAppHtml, /Chào mừng đến TradeWire/);
    assert.match(firstRunAppHtml, /1 \/ 10/);
    assert.match(firstRunAppHtml, /Bỏ qua/);

    // Verify all 10 TOUR_STEPS targets exist in App
    assert.equal(TOUR_STEPS.length, 10);
    for (const step of TOUR_STEPS) {
      if (step.target) {
        assert.ok(
          firstRunAppHtml.includes(`id="${step.target}"`),
          `Missing onboarding target #${step.target}`
        );
      }
    }

    // Mark tour seen -> subsequent App launch does not auto-open tour
    markTourSeen();
    assert.equal(backingStore.get("tradewire.onboarding.v1"), "1");
    assert.equal(hasSeenTour(), true);
    const returningAppHtml = renderToStaticMarkup(<App />);
    assert.doesNotMatch(returningAppHtml, /aria-label="Hướng dẫn cho người mới"/);
    assert.doesNotMatch(returningAppHtml, /Chào mừng đến TradeWire/);

    // Clicking '?' button reopens tour via onOpenHelp callback
    let reopened = false;
    const topTree = TopBar({
      connected: false,
      mt5Detected: false,
      eaAttached: false,
      login: "",
      mode: "AUTO_PILOT",
      pinned: false,
      journalCount: 0,
      onModeChange: () => {},
      onTogglePin: () => {},
      onOpenJournal: () => {},
      onOpenHelp: () => {
        reopened = true;
      },
    });
    const helpBtn = collectElements(
      topTree,
      (el) => el.type === "button" && el.props["aria-label"] === "Mở hướng dẫn"
    )[0];
    helpBtn.props.onClick?.();
    assert.equal(reopened, true);

    const tourHtml = renderToStaticMarkup(<OnboardingTour onFinish={() => {}} />);
    assert.match(tourHtml, /Chào mừng đến TradeWire/);
    assert.match(tourHtml, /Quay lại/);
    assert.match(tourHtml, /Tiếp/);
  });

  it("TC-F04..F06: JournalPanel renders all kinds, persists across restart, and clears on Xóa", () => {
    const kinds: JournalKind[] = [
      "COMPOSE",
      "HOLD_GRID",
      "MANUAL",
      "MODE",
      "AI",
      "KEYFRAME",
      "SYSTEM",
    ];
    const entries: JournalEntry[] = kinds.map((k, idx) =>
      makeEntry(k, `Sự kiện ${k}`, `Chi tiết #${110 + idx}`, 110 + idx)
    );
    saveJournal(entries);

    // Simulate app restart by reading back from localStorage
    const reloaded = loadJournal();
    assert.equal(reloaded.length, kinds.length);

    let cleared = false;
    let closed = false;
    const panelTree = JournalPanel({
      entries: reloaded,
      onClose: () => {
        closed = true;
      },
      onClear: () => {
        cleared = true;
        saveJournal([]);
      },
    });

    const panelHtml = renderToStaticMarkup(panelTree);
    for (const k of kinds) {
      assert.match(panelHtml, new RegExp(k));
    }
    assert.match(panelHtml, /UTC\+7/);
    assert.match(panelHtml, /#110/);

    const buttons = collectElements(panelTree, (el) => el.type === "button");
    const clearBtn = buttons.find((b) => textContent(b).trim() === "Xóa");
    const closeBtn = buttons.find((b) => textContent(b).trim() === "Đóng");
    assert.ok(clearBtn && closeBtn);
    assert.equal(clearBtn.props.disabled, false);

    clearBtn.props.onClick?.();
    closeBtn.props.onClick?.();
    assert.equal(cleared, true);
    assert.equal(closed, true);
    assert.deepEqual(loadJournal(), []);

    const emptyPanelHtml = renderToStaticMarkup(
      <JournalPanel entries={[]} onClose={() => {}} onClear={() => {}} />
    );
    assert.match(emptyPanelHtml, /Chưa có ghi chép/);
  });

  it("HITL Approve/Reject UI invokes handlers and updates state cleanly", () => {
    const proposal: StrategyContract = {
      ...INITIAL_COCKPIT_STATE.strategy,
      rev: 109,
      mode: "HITL",
      buy_zone: null,
      sell_zone: { low: 3652.0, high: 3657.0 },
      distance: 140,
      takeprofit: 30,
      analysis_vi: "Đề xuất HITL mở vùng SELL 3652-3657.",
    };

    const actions: string[] = [];
    const cardTree = AiRouterCard({
      provider: "gemini",
      aiStatus: "ready",
      latencyMs: 820,
      modelUsed: "gemini-4-helium",
      analysisVi: "Chiến lược hiện tại giữ nguyên.",
      mode: "HITL",
      pendingProposal: proposal,
      busy: false,
      onProviderChange: () => {},
      onApproveProposal: () => actions.push("approve"),
      onRejectProposal: () => actions.push("reject"),
    });

    const buttons = collectElements(cardTree, (el) => el.type === "button");
    const approveBtn = buttons.find((b) =>
      textContent(b).includes("Duyệt (Approve)")
    );
    const rejectBtn = buttons.find((b) =>
      textContent(b).includes("Bỏ qua (Reject)")
    );
    assert.ok(approveBtn && rejectBtn);

    approveBtn.props.onClick?.();
    rejectBtn.props.onClick?.();
    assert.deepEqual(actions, ["approve", "reject"]);

    // Non-HITL mode hides pending proposal panel
    const autoHtml = renderToStaticMarkup(
      <AiRouterCard
        provider="gemini"
        aiStatus="ready"
        latencyMs={820}
        modelUsed="gemini-4-helium"
        analysisVi="AUTO_PILOT"
        mode="AUTO_PILOT"
        pendingProposal={proposal}
        onProviderChange={() => {}}
      />
    );
    assert.doesNotMatch(autoHtml, /Duyệt \(Approve\)/);

    const hitlState: CockpitState = {
      ...INITIAL_COCKPIT_STATE,
      strategy: { ...INITIAL_COCKPIT_STATE.strategy, rev: 108, mode: "HITL" },
      pending_proposal: proposal,
    };
    const afterApprove = applyHitlApprovePreview(hitlState);
    assert.equal(afterApprove.strategy.rev, 109);
    assert.equal(afterApprove.pending_proposal, null);
    assert.deepEqual(afterApprove.strategy.sell_zone, { low: 3652.0, high: 3657.0 });

    const afterReject = applyHitlRejectPreview(hitlState);
    assert.equal(afterReject.strategy.rev, 108);
    assert.equal(afterReject.pending_proposal, null);
  });

  it("ConnectionGuideBanner handles !mt5_detected, mt5_detected && !ea_attached, and fully connected states", () => {
    const noMt5 = renderToStaticMarkup(
      <ConnectionGuideBanner
        mt5Detected={false}
        eaAttached={false}
        connected={false}
      />
    );
    assert.match(noMt5, /Chưa mở MetaTrader 5/);
    assert.match(noMt5, /\/portable/);

    const noEa = renderToStaticMarkup(
      <ConnectionGuideBanner
        mt5Detected={true}
        eaAttached={false}
        connected={false}
      />
    );
    assert.match(noEa, /Đã thấy MT5 — Cần gắn TradeWire_EA lên chart XAUUSD/);
    assert.match(noEa, /Template → TradeWire/);

    const attachedButDisconnected = renderToStaticMarkup(
      <ConnectionGuideBanner
        mt5Detected={true}
        eaAttached={true}
        connected={false}
      />
    );
    assert.match(attachedButDisconnected, /Cần gắn TradeWire_EA/);

    const ok = renderToStaticMarkup(
      <ConnectionGuideBanner
        mt5Detected={true}
        eaAttached={true}
        connected={true}
      />
    );
    assert.equal(ok, "");
  });
});
