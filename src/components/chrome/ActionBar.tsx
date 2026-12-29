import { Spinner } from "./Spinner";

interface ActionBarProps {
  busy: boolean;
  elapsedMs?: number;
  hasPendingProposal?: boolean;
  onCompose: () => void;
  onManual: () => void;
  onHoldGrid: () => void;
}

export function ActionBar({
  busy,
  elapsedMs = 0,
  hasPendingProposal = false,
  onCompose,
  onManual,
  onHoldGrid,
}: ActionBarProps) {
  const sec = (elapsedMs / 1000).toFixed(1);
  return (
    <footer className="px-3 py-1.5 border-t border-white/8 bg-[#18191E] flex items-center justify-between gap-3 shrink-0">
      <div className="flex items-center gap-2 min-w-0">
        <span className="text-[9.5px] font-mono-num uppercase tracking-wider text-zinc-500 whitespace-nowrap">
          INPUT → PROCESSING → OUTPUT
        </span>
        {hasPendingProposal && (
          <span className="text-[10px] text-amber-400 truncate">
            • Có đề xuất AI đang chờ duyệt
          </span>
        )}
      </div>
      <div className="grid grid-cols-3 gap-1.5 w-[340px] shrink-0">
        <button
          type="button"
          disabled={busy}
          onClick={onCompose}
          className="text-[11px] font-semibold py-1 rounded-md bg-zinc-100 hover:bg-white disabled:opacity-70 text-zinc-950 border border-transparent transition cursor-pointer inline-flex items-center justify-center gap-1.5"
        >
          {busy ? (
            <>
              <Spinner className="w-3 h-3 text-zinc-950" />
              <span className="font-mono-num">
                {elapsedMs > 0 ? `Xử lý ${sec}s` : "Đang xử lý..."}
              </span>
            </>
          ) : (
            "⚡ Compose"
          )}
        </button>
        <button
          type="button"
          disabled={busy}
          onClick={onManual}
          className="text-[11px] font-medium py-1 rounded-md bg-white/8 hover:bg-white/14 disabled:opacity-50 text-zinc-200 border border-white/10 transition cursor-pointer"
        >
          Manual
        </button>
        <button
          type="button"
          disabled={busy}
          onClick={onHoldGrid}
          className="text-[11px] font-semibold py-1 rounded-md bg-[#22191B] hover:bg-red-500/20 disabled:opacity-50 text-red-400 border border-red-500/35 transition cursor-pointer"
        >
          HOLD_GRID
        </button>
      </div>
    </footer>
  );
}
