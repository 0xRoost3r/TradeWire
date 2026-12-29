import type { StrategyContract } from "../../types/strategy";
import { Spinner } from "../chrome/Spinner";

interface AiResponseJsonCardProps {
  strategy: StrategyContract;
  loading?: boolean;
  elapsedMs?: number;
}

export function AiResponseJsonCard({
  strategy,
  loading = false,
  elapsedMs = 0,
}: AiResponseJsonCardProps) {
  const isMock = strategy.latency_ms === 0;
  const elapsedSec = (elapsedMs / 1000).toFixed(1);
  const payload = {
    symbol: strategy.symbol,
    mode: strategy.mode,
    hold_grid: strategy.hold_grid,
    distance: strategy.distance,
    takeprofit: strategy.takeprofit,
    sl_pips: strategy.sl_pips ?? null,
    buy_zone: strategy.buy_zone,
    sell_zone: strategy.sell_zone,
    keyframes_count: strategy.keyframes.length,
    model: strategy.model_used || strategy.ai_model || "gemini-4-helium",
  };

  return (
    <section className="panel rounded-lg p-2 flex flex-col gap-1.5 flex-1 min-h-0">
      <div className="flex items-center justify-between shrink-0">
        <div className="flex items-center gap-1.5">
          <span className="text-[9.5px] uppercase tracking-wider text-zinc-400">
            Response · JSON
          </span>
          <span className="text-[8.5px] font-mono-num uppercase px-1 py-0.2 rounded bg-white/8 text-zinc-300 inline-flex items-center gap-1">
            {loading ? (
              <>
                <Spinner className="w-2.5 h-2.5 text-zinc-300" />
                <span>Đang phân tích · {elapsedSec}s</span>
              </>
            ) : isMock ? (
              "MOCK"
            ) : (
              "LIVE"
            )}
          </span>
        </div>
        <span className="text-[9px] font-mono-num text-zinc-500">
          rev #{strategy.rev} ·{" "}
          {loading ? `${elapsedSec}s` : `${strategy.latency_ms.toLocaleString("en-US")}ms`}
        </span>
      </div>

      <div className="grid grid-cols-3 gap-1 shrink-0 font-mono-num text-[9.5px]">
        <div className="bg-[#14151A] border border-white/6 rounded px-1.5 py-1">
          <div className="text-[8.5px] text-zinc-500">DIST</div>
          <div className="text-zinc-200">
            {strategy.distance.toLocaleString("en-US")}
          </div>
        </div>
        <div className="bg-[#14151A] border border-white/6 rounded px-1.5 py-1">
          <div className="text-[8.5px] text-zinc-500">TP</div>
          <div className="text-zinc-200">
            {strategy.takeprofit.toLocaleString("en-US")}
          </div>
        </div>
        <div className="bg-[#14151A] border border-white/6 rounded px-1.5 py-1">
          <div className="text-[8.5px] text-zinc-500">KF</div>
          <div className="text-zinc-200">{strategy.keyframes.length}</div>
        </div>
      </div>

      {loading ? (
        <div className="flex-1 min-h-0 overflow-hidden bg-[#14151A] border border-white/6 rounded p-2 space-y-1.5">
          <div className="h-2.5 rounded tw-skeleton w-2/5" />
          <div className="h-2.5 rounded tw-skeleton w-3/4" />
          <div className="h-2.5 rounded tw-skeleton w-1/2" />
          <div className="h-2.5 rounded tw-skeleton w-4/5" />
        </div>
      ) : (
        <pre className="flex-1 min-h-0 overflow-auto bg-[#14151A] border border-white/6 rounded p-2 text-[9.5px] leading-relaxed font-mono-num text-zinc-300 whitespace-pre-wrap break-words">
          {JSON.stringify(payload, null, 2)}
        </pre>
      )}
    </section>
  );
}
