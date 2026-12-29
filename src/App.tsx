import { useCallback, useEffect, useRef, useState } from "react";
import {
  TopBar,
  ActionBar,
  JournalPanel,
  SettingsPanel,
  OnboardingTour,
} from "./components/chrome";
import {
  ConnectionGuideBanner,
  EconomyCalendarCard,
  NewsGuardBanner,
  NewsHeadlinesCard,
  SurvivalMetrics,
} from "./components/input";
import {
  VolumeCapLadder,
  AiRouterCard,
  AiResponseJsonCard,
  AiResponseTextCard,
} from "./components/processing";
import {
  OverlayWireStatus,
  KeyframesQueue,
  H1KeyframeChartCard,
  TradeExecutionCard,
} from "./components/output";
import {
  addKeyframe,
  approveProposal,
  closeSinglePosition,
  closeSymbolGrid,
  deleteKeyframe,
  deletePendingOrder,
  getCockpitState,
  onAiThinking,
  onCockpitStateUpdate,
  placeGridOrders,
  placeSingleOrder,
  rejectProposal,
  setAiProvider,
  setOperatingMode,
  toggleAlwaysOnTop,
  triggerCompose,
  triggerHoldGrid,
  type AddKeyframeInput,
} from "./lib/ipc";
import {
  applyHitlApprovePreview,
  applyHitlRejectPreview,
  computeStrategyJournalEntries,
  isCockpitStatePayload,
  type PendingReason,
} from "./lib/cockpitLogic";
import {
  hasSeenTour,
  loadJournal,
  makeEntry,
  markTourSeen,
  saveJournal,
  type JournalEntry,
} from "./lib/journal";
import {
  INITIAL_COCKPIT_STATE,
  getStrategyPreNewsActive,
  type AiProviderId,
  type CockpitState,
  type OperatingMode,
} from "./types/strategy";

export default function App() {
  const [state, setState] = useState<CockpitState>(INITIAL_COCKPIT_STATE);
  const [pinned, setPinned] = useState(false);
  const [busy, setBusy] = useState(false);
  const [flashKey, setFlashKey] = useState(0);
  const [journal, setJournal] = useState<JournalEntry[]>(() => loadJournal());
  const [showJournal, setShowJournal] = useState(false);
  const [showSettings, setShowSettings] = useState(false);
  const [showTour, setShowTour] = useState(() => !hasSeenTour());

  const reasonRef = useRef<PendingReason | null>(null);
  const prevStrategyRef = useRef(state.strategy);
  const hydratedRef = useRef(false);

  const addEntries = useCallback((entries: JournalEntry[]) => {
    if (entries.length === 0) return;
    setJournal((prev) => {
      const next = [...entries, ...prev].slice(0, 200);
      saveJournal(next);
      return next;
    });
  }, []);

  const addEntry = useCallback(
    (entry: JournalEntry) => {
      addEntries([entry]);
    },
    [addEntries]
  );

  // Journal: log every strategy revision change + keyframe hits after initial hydration.
  useEffect(() => {
    const prev = prevStrategyRef.current;
    const cur = state.strategy;

    const entries = computeStrategyJournalEntries(prev, cur, reasonRef.current);
    if (cur.rev !== prev.rev) {
      reasonRef.current = null;
      setFlashKey((k) => k + 1);
    }
    if (entries.length > 0) {
      addEntries(entries);
    }

    prevStrategyRef.current = cur;
  }, [state.strategy, addEntries]);

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    let unlistenThinking: (() => void) | undefined;

    getCockpitState()
      .then((initial) => {
        if (cancelled) return;
        if (initial) {
          if (!hydratedRef.current) {
            hydratedRef.current = true;
            prevStrategyRef.current = initial.strategy;
          }
          setState(initial);
        } else {
          hydratedRef.current = true;
        }
      })
      .catch(() => {
        if (!cancelled) {
          hydratedRef.current = true;
        }
      });

    onCockpitStateUpdate((next) => {
      if (cancelled) return;
      if (!hydratedRef.current) {
        hydratedRef.current = true;
        prevStrategyRef.current = next.strategy;
      }
      setState(next);
    }).then((fn) => {
      if (cancelled) {
        fn();
      } else {
        unlisten = fn;
      }
    });

    onAiThinking((text) => {
      if (cancelled) return;
      setState((prev) => ({
        ...prev,
        ai_thinking: text || null,
      }));
    }).then((fn) => {
      if (cancelled) {
        fn();
      } else {
        unlistenThinking = fn;
      }
    });

    return () => {
      cancelled = true;
      unlisten?.();
      unlistenThinking?.();
    };
  }, []);

  const finishTour = () => {
    markTourSeen();
    setShowTour(false);
  };

  const handleModeChange = async (mode: OperatingMode) => {
    reasonRef.current = { kind: "MODE", title: `Đổi chế độ sang ${mode}` };
    const updated = await setOperatingMode(mode).catch(() => null);
    setState((prev) => ({
      ...prev,
      pending_proposal: mode === "HITL" ? prev.pending_proposal : null,
      strategy: updated ?? {
        ...prev.strategy,
        mode,
        rev: prev.strategy.rev + 1,
        analysis_vi:
          mode === "MANUAL"
            ? "Đã chuyển sang chế độ MANUAL. Tạm dừng AI tự động, giữ nguyên vùng vẽ hiện tại trên MT5."
            : `Đã chuyển sang chế độ ${mode}.`,
      },
    }));
  };

  const handleTogglePin = async () => {
    const next = !pinned;
    setPinned(next);
    addEntry(
      makeEntry(
        "SYSTEM",
        next ? "Ghim cửa sổ luôn nổi" : "Bỏ ghim cửa sổ",
        "",
        state.strategy.rev
      )
    );
    await toggleAlwaysOnTop(next).catch(() => {});
  };

  const handleProviderChange = async (provider: AiProviderId) => {
    await setAiProvider(provider).catch(() => {});
    const labelMap: Record<AiProviderId, string> = {
      claude: "Claude",
      openai: "OpenAI",
      gemini: "Gemini",
      custom: "AIProvider (Custom)",
    };
    addEntry(
      makeEntry(
        "SYSTEM",
        `Chuyển AI Brain Router sang ${labelMap[provider]}`,
        "",
        state.strategy.rev
      )
    );
    setState((prev) => ({
      ...prev,
      ai_provider: provider,
    }));
  };

  const handleCompose = async () => {
    setBusy(true);
    setState((prev) => ({ ...prev, ai_thinking: null }));
    reasonRef.current = { kind: "COMPOSE", title: "Compose thủ công" };
    try {
      const updated = await triggerCompose("MANUAL").catch(() => null);
      setState((prev) => ({
        ...prev,
        pending_proposal: null,
        strategy: updated ?? {
          ...prev.strategy,
          rev: prev.strategy.rev + 1,
          hold_grid: false,
          buy_zone: { low: 3631.0, high: 3635.5 },
          sell_zone: null,
          distance: 120,
          takeprofit: 25,
          analysis_vi:
            "Đã đồng bộ lại vùng buy_zone xuống MT5 Overlay. Giữ distance 120 pips phòng biến động CPI.",
          updated_at: new Date().toISOString(),
        },
      }));
    } finally {
      setBusy(false);
    }
  };

  const handleManual = async () => {
    reasonRef.current = { kind: "MANUAL", title: "Chuyển sang MANUAL" };
    const updated = await setOperatingMode("MANUAL").catch(() => null);
    setState((prev) => ({
      ...prev,
      pending_proposal: null,
      strategy: updated ?? {
        ...prev.strategy,
        mode: "MANUAL",
        rev: prev.strategy.rev + 1,
        analysis_vi:
          "Đã chuyển sang chế độ MANUAL. Tạm dừng AI tự động, giữ nguyên vùng vẽ hiện tại trên MT5.",
      },
    }));
  };

  const handleHoldGrid = async () => {
    setBusy(true);
    reasonRef.current = { kind: "HOLD_GRID", title: "HOLD_GRID khẩn cấp" };
    try {
      const updated = await triggerHoldGrid().catch(() => null);
      setState((prev) => ({
        ...prev,
        pending_proposal: null,
        strategy: updated ?? {
          ...prev.strategy,
          rev: prev.strategy.rev + 1,
          hold_grid: true,
          buy_zone: null,
          sell_zone: null,
          distance: 2000,
          takeprofit: 20,
          analysis_vi:
            "Đã kích hoạt HOLD_GRID khẩn cấp: xóa cả 2 zone trên MT5, nới distance = 2000, khóa TP = 20 pips để bảo vệ vốn.",
          updated_at: new Date().toISOString(),
        },
      }));
    } finally {
      setBusy(false);
    }
  };

  const handleApproveProposal = async () => {
    setBusy(true);
    reasonRef.current = { kind: "COMPOSE", title: "Duyệt đề xuất AI (HITL)" };
    try {
      const res = await approveProposal().catch(() => null);
      if (isCockpitStatePayload(res)) {
        setState(res);
      } else if (res) {
        setState((prev) => ({
          ...prev,
          strategy: res,
          pending_proposal: null,
          ai_status: "ready",
        }));
      } else {
        setState((prev) => applyHitlApprovePreview(prev));
      }
    } finally {
      setBusy(false);
    }
  };

  const handleRejectProposal = async () => {
    setBusy(true);
    try {
      const res = await rejectProposal().catch(() => null);
      addEntry(
        makeEntry(
          "SYSTEM",
          "Từ chối đề xuất AI (HITL)",
          "Giữ nguyên chiến lược hiện tại.",
          state.strategy.rev
        )
      );
      if (isCockpitStatePayload(res)) {
        setState(res);
      } else {
        setState((prev) => applyHitlRejectPreview(prev));
      }
    } finally {
      setBusy(false);
    }
  };

  const handleAddKeyframe = async (input: AddKeyframeInput) => {
    reasonRef.current = {
      kind: "KEYFRAME",
      title: `Thêm keyframe ${input.action} ${input.price ?? ""}`.trim(),
    };
    const updated = await addKeyframe(input).catch(() => null);
    setState((prev) => ({
      ...prev,
      strategy: updated ?? {
        ...prev.strategy,
        rev: prev.strategy.rev + 1,
        keyframes: [
          ...prev.strategy.keyframes,
          {
            id: `kf-user-${Date.now()}`,
            trigger_type: input.triggerType,
            price: input.price,
            time_utc: input.timeUtc,
            action: input.action,
            note: input.note,
            status: "PENDING",
          },
        ],
      },
    }));
  };

  const handleDeleteKeyframe = async (id: string) => {
    reasonRef.current = { kind: "KEYFRAME", title: "Xóa keyframe" };
    const updated = await deleteKeyframe(id).catch(() => null);
    setState((prev) => ({
      ...prev,
      strategy: updated ?? {
        ...prev.strategy,
        rev: prev.strategy.rev + 1,
        keyframes: prev.strategy.keyframes.filter((k) => k.id !== id),
      },
    }));
  };

  const isAnalyzing = busy || state.ai_status === "composing";
  const isFeedLoading = state.mt5_detected && state.account.connected;
  const [elapsedMs, setElapsedMs] = useState(0);

  useEffect(() => {
    if (!isAnalyzing) {
      setElapsedMs(0);
      return;
    }
    const start = Date.now();
    setElapsedMs(0);
    const id = window.setInterval(() => {
      setElapsedMs(Date.now() - start);
    }, 100);
    return () => window.clearInterval(id);
  }, [isAnalyzing]);

  return (
    <div className="h-screen overflow-hidden w-full bg-[#141518] flex flex-col justify-between">
      <TopBar
        connected={state.account.connected}
        mt5Detected={state.mt5_detected}
        eaAttached={state.ea_attached}
        login={state.account.login}
        mode={state.strategy.mode}
        pinned={pinned}
        journalCount={journal.length}
        onModeChange={handleModeChange}
        onTogglePin={handleTogglePin}
        onOpenJournal={() => setShowJournal(true)}
        onOpenHelp={() => setShowTour(true)}
        onOpenSettings={() => setShowSettings(true)}
      />

      {isAnalyzing && (
        <div
          className="h-[2px] w-full tw-skeleton shrink-0"
          role="progressbar"
          aria-label="Đang phân tích và xử lý chiến lược"
        />
      )}

      <main className="grid grid-cols-3 gap-2.5 px-3 py-2 flex-1 min-h-0 overflow-hidden">
        {/* Layer 1: INPUT */}
        <section
          aria-label="Input Layer"
          className="flex flex-col gap-2 min-h-0 overflow-hidden pr-0.5"
        >
          <div className="flex items-center justify-between border-b border-white/8 pb-1 shrink-0">
            <span className="text-[9.5px] font-mono-num font-semibold uppercase tracking-widest text-zinc-400">
              01 · INPUT
            </span>
            <span className="text-[9px] text-zinc-500">MT5 · News · Account</span>
          </div>

          <div className="shrink-0">
            <ConnectionGuideBanner
              mt5Detected={state.mt5_detected}
              eaAttached={state.ea_attached}
              connected={state.account.connected}
            />
          </div>

          <div id="tour-news" className="shrink-0">
            <NewsGuardBanner
              news={state.next_news}
              newsGuard={state.strategy.news_guard}
              preNewsGuard={getStrategyPreNewsActive(state.strategy)}
            />
          </div>

          <div id="tour-metrics" className="shrink-0">
            <SurvivalMetrics
              account={state.account}
              btcReserveLock={state.strategy.btc_reserve_lock}
              avgBuy={state.strategy.avg_buy}
              avgSell={state.strategy.avg_sell}
            />
          </div>

          <div className="flex flex-col gap-2 flex-1 min-h-0">
            <EconomyCalendarCard
              items={state.economic_calendar}
              loading={isFeedLoading && (state.economic_calendar?.length ?? 0) === 0}
            />
            <NewsHeadlinesCard
              headlines={state.news_headlines}
              loading={isFeedLoading && (state.news_headlines?.length ?? 0) === 0}
            />
          </div>
        </section>

        {/* Layer 2: PROCESSING */}
        <section
          aria-label="Processing Layer"
          className="flex flex-col gap-2 min-h-0 overflow-y-auto pr-0.5"
        >
          <div className="flex items-center justify-between border-b border-white/8 pb-1 shrink-0">
            <span className="text-[9.5px] font-mono-num font-semibold uppercase tracking-widest text-zinc-400">
              02 · PROCESSING
            </span>
            <span className="text-[9px] text-zinc-500">Cap · AI · Guardrails</span>
          </div>

          <div id="tour-ladder">
            <VolumeCapLadder
              tier={state.strategy.volume_cap_tier}
              openLots={state.account.open_lots}
            />
          </div>

          <div id="tour-ai" className="shrink-0">
            <AiRouterCard
              provider={state.ai_provider}
              aiStatus={state.ai_status}
              latencyMs={state.strategy.latency_ms}
              modelUsed={state.strategy.model_used}
              analysisVi={state.strategy.analysis_vi}
              mode={state.strategy.mode}
              pendingProposal={state.pending_proposal}
              busy={busy}
              onProviderChange={handleProviderChange}
              onApproveProposal={handleApproveProposal}
              onRejectProposal={handleRejectProposal}
            />
          </div>

          <div className="flex flex-col gap-2 flex-1 min-h-0">
            <AiResponseJsonCard
              strategy={state.strategy}
              loading={isAnalyzing}
              elapsedMs={elapsedMs}
            />
            <AiResponseTextCard
              strategy={state.strategy}
              loading={isAnalyzing}
              thinking={state.ai_thinking}
              elapsedMs={elapsedMs}
            />
          </div>
        </section>

        {/* Layer 3: OUTPUT */}
        <section
          aria-label="Output Layer"
          className="flex flex-col gap-2 min-h-0 overflow-hidden pr-0.5"
        >
          <div className="flex items-center justify-between border-b border-white/8 pb-1 shrink-0">
            <span className="text-[9.5px] font-mono-num font-semibold uppercase tracking-widest text-zinc-400">
              03 · OUTPUT
            </span>
            <span className="text-[9px] text-zinc-500">MT5 Wire · Keyframes</span>
          </div>

          <div id="tour-overlay" className="shrink-0">
            <OverlayWireStatus
              strategy={state.strategy}
              digits={state.account.digits}
              ack={state.ack}
              lastSyncMs={state.account.last_sync_ms}
              overlayAttached={state.account.overlay_attached}
              flashKey={flashKey}
            />
          </div>

          <H1KeyframeChartCard
            symbol={state.account.symbol || state.strategy.symbol}
            digits={state.account.digits}
            bid={state.account.bid}
            candles={state.h1_candles}
            keyframes={state.strategy.keyframes}
            avgBuy={state.strategy.avg_buy}
            avgSell={state.strategy.avg_sell}
            loading={isFeedLoading && (state.h1_candles?.length ?? 0) === 0}
          />

          <TradeExecutionCard
            symbol={state.account.symbol || state.strategy.symbol}
            digits={state.account.digits}
            connected={state.account.connected}
            positions={state.open_positions}
            pendingOrders={state.pending_orders}
            onPlaceSingle={async (input) => {
              const res = await placeSingleOrder(input);
              if (res) {
                addEntry(makeEntry("SYSTEM", res.action, res.message, state.strategy.rev));
              }
              return res;
            }}
            onPlaceGrid={async (input) => {
              const res = await placeGridOrders(input);
              if (res) {
                addEntry(makeEntry("SYSTEM", res.action, res.message, state.strategy.rev));
              }
              return res;
            }}
            onCloseSingle={async (ticket, sym) => {
              const res = await closeSinglePosition(ticket, sym);
              if (res) {
                addEntry(makeEntry("SYSTEM", res.action, res.message, state.strategy.rev));
              }
              return res;
            }}
            onDeletePending={async (ticket, sym) => {
              const res = await deletePendingOrder(ticket, sym);
              if (res) {
                addEntry(makeEntry("SYSTEM", res.action, res.message, state.strategy.rev));
              }
              return res;
            }}
            onCloseGrid={async (sym) => {
              const res = await closeSymbolGrid(sym);
              if (res) {
                addEntry(makeEntry("SYSTEM", res.action, res.message, state.strategy.rev));
              }
              return res;
            }}
          />

          <div id="tour-keyframes" className="flex-1 min-h-0">
            <KeyframesQueue
              keyframes={state.strategy.keyframes}
              symbol={state.account.symbol || state.strategy.symbol}
              digits={state.account.digits}
              defaultPrice={state.account.bid}
              onAddKeyframe={handleAddKeyframe}
              onDeleteKeyframe={handleDeleteKeyframe}
            />
          </div>
        </section>
      </main>

      <div id="tour-actions">
        <ActionBar
          busy={busy}
          elapsedMs={elapsedMs}
          hasPendingProposal={
            state.strategy.mode === "HITL" && state.pending_proposal !== null
          }
          onCompose={handleCompose}
          onManual={handleManual}
          onHoldGrid={handleHoldGrid}
        />
      </div>

      {showJournal && (
        <JournalPanel
          entries={journal}
          onClose={() => setShowJournal(false)}
          onClear={() => {
            setJournal([]);
            saveJournal([]);
          }}
        />
      )}

      {showSettings && (
        <SettingsPanel
          cockpitState={state}
          onClose={() => setShowSettings(false)}
          onSaved={(saved) => {
            const activeModel =
              saved.ai_provider === "claude"
                ? saved.claude_model
                : saved.ai_provider === "openai"
                  ? saved.openai_model
                  : saved.ai_provider === "custom"
                    ? saved.custom_model || "default"
                    : saved.gemini_model;
            setState((prev) => ({
              ...prev,
              ai_provider: saved.ai_provider,
              account: {
                ...prev.account,
                daily_goal_cents: saved.daily_goal_cents,
              },
              strategy: {
                ...prev.strategy,
                symbol: saved.symbol,
                mode_ea: saved.mode_ea,
                volume: saved.volume,
                multiplier: saved.multiplier,
                stoploss: saved.stoploss_cents,
                btc_reserve_lock: saved.btc_reserve_lock,
                ai_model: activeModel,
              },
            }));
            addEntry(
              makeEntry(
                "SYSTEM",
                "Lưu cấu hình Settings",
                `link=${saved.mt5_link_mode}, provider=${saved.ai_provider}, model=${activeModel}, symbol=${saved.symbol}, vol=${saved.volume}, sl=${saved.stoploss_cents}c`,
                state.strategy.rev
              )
            );
          }}
        />
      )}

      {showTour && <OnboardingTour onFinish={finishTour} />}
    </div>
  );
}
