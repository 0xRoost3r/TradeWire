import { formatUsInt, formatUsNumber } from "../../lib/format";
import type {
  AiProviderId,
  OperatingMode,
  PriceZone,
  StrategyContract,
} from "../../types/strategy";

interface AiRouterCardProps {
  provider: AiProviderId;
  aiStatus: "ready" | "composing" | "fallback";
  latencyMs: number;
  modelUsed: string;
  analysisVi: string;
  mode?: OperatingMode;
  pendingProposal?: StrategyContract | null;
  busy?: boolean;
  onProviderChange: (provider: AiProviderId) => void;
  onApproveProposal?: () => void;
  onRejectProposal?: () => void;
}

function fmtZone(zone: PriceZone | null): string {
  if (!zone) return "null";
  return `${formatUsNumber(zone.low, 1)}–${formatUsNumber(zone.high, 1)}`;
}

export function AiRouterCard({
  provider,
  aiStatus,
  latencyMs,
  modelUsed,
  analysisVi,
  mode = "AUTO_PILOT",
  pendingProposal = null,
  busy = false,
  onProviderChange,
  onApproveProposal,
  onRejectProposal,
}: AiRouterCardProps) {
  const latencySec = (latencyMs / 1000).toFixed(1);
  const showProposal = pendingProposal !== null && mode === "HITL";

  return (
    <section className="panel rounded-lg p-2 space-y-1.5">
      <div className="flex items-center justify-between">
        <span className="text-[10px] uppercase tracking-wider text-neutral-400">
          AI Brain Router
        </span>
        <span className="text-[10px] font-mono-num text-neutral-500">
          {aiStatus === "composing"
            ? "Composing..."
            : aiStatus === "fallback"
              ? `Fallback • ${latencySec}s`
              : `${modelUsed} • ${latencySec}s`}
        </span>
      </div>

      <div className="grid grid-cols-4 gap-0.5 bg-[#14151A] p-0.5 rounded-md border border-white/6">
        {(
          [
            { id: "claude", label: "Claude" },
            { id: "openai", label: "OpenAI" },
            { id: "gemini", label: "Gemini" },
            { id: "custom", label: "AIProvider" },
          ] as const
        ).map((item) => (
          <button
            key={item.id}
            type="button"
            onClick={() => onProviderChange(item.id)}
            className={`text-[10px] font-medium py-0.5 rounded transition cursor-pointer truncate ${
              provider === item.id
                ? "bg-white/12 text-white font-semibold"
                : "text-zinc-400 hover:text-zinc-200"
            }`}
          >
            {item.label}
          </button>
        ))}
      </div>

      <p className="text-[11px] leading-snug text-zinc-300 bg-[#14151A] border border-white/6 rounded-md px-2 py-1.5 max-h-[120px] overflow-y-auto">
        {analysisVi}
      </p>

      {showProposal && pendingProposal && (
        <div
          role="region"
          aria-label="Đề xuất AI chờ duyệt"
          className="rounded-md border border-amber-400/50 bg-amber-500/10 p-2 space-y-1.5"
        >
          <div className="flex items-center justify-between gap-2">
            <span className="text-[10px] font-semibold uppercase tracking-wide text-amber-300">
              Đề xuất AI chờ duyệt (HITL)
            </span>
            <span className="text-[10px] font-mono-num text-amber-200">
              Dist {formatUsInt(pendingProposal.distance)} • TP {formatUsInt(pendingProposal.takeprofit)}
            </span>
          </div>

          <div className="grid grid-cols-2 gap-2 text-[10.5px] font-mono-num text-neutral-200">
            <span>BUY: {fmtZone(pendingProposal.buy_zone)}</span>
            <span>SELL: {fmtZone(pendingProposal.sell_zone)}</span>
          </div>

          <p className="text-[11px] leading-snug text-neutral-200">
            {pendingProposal.analysis_vi}
          </p>

          <div className="grid grid-cols-2 gap-1.5 pt-0.5">
            <button
              type="button"
              disabled={busy}
              onClick={onApproveProposal}
              className="text-[11px] font-semibold py-1.5 rounded-md bg-emerald-500/20 hover:bg-emerald-500/30 disabled:opacity-50 text-emerald-300 border border-emerald-500/50 transition cursor-pointer"
            >
              Duyệt (Approve)
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={onRejectProposal}
              className="text-[11px] font-medium py-1.5 rounded-md bg-[#161B24] hover:bg-[#1F2633] disabled:opacity-50 text-neutral-300 border border-[#252C38] transition cursor-pointer"
            >
              Bỏ qua (Reject)
            </button>
          </div>
        </div>
      )}
    </section>
  );
}
