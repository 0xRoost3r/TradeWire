import type { JournalEntry, JournalKind } from "../../lib/journal";

interface JournalPanelProps {
  entries: JournalEntry[];
  onClose: () => void;
  onClear: () => void;
}

const KIND_STYLE: Record<JournalKind, { label: string; cls: string }> = {
  COMPOSE: { label: "COMPOSE", cls: "text-emerald-300 bg-emerald-500/15 border-emerald-500/30" },
  HOLD_GRID: { label: "HOLD_GRID", cls: "text-red-300 bg-red-500/15 border-red-500/30" },
  MANUAL: { label: "MANUAL", cls: "text-sky-300 bg-sky-500/15 border-sky-500/30" },
  MODE: { label: "MODE", cls: "text-violet-300 bg-violet-500/15 border-violet-500/30" },
  AI: { label: "AI", cls: "text-teal-300 bg-teal-500/15 border-teal-500/30" },
  KEYFRAME: { label: "KEYFRAME", cls: "text-amber-300 bg-amber-500/15 border-amber-500/30" },
  SYSTEM: { label: "SYSTEM", cls: "text-neutral-300 bg-neutral-500/15 border-neutral-500/30" },
};

function fmtTime(ts: number): string {
  return new Date(ts).toLocaleTimeString("vi-VN", {
    hour12: false,
    timeZone: "Asia/Ho_Chi_Minh",
  });
}

export function JournalPanel({ entries, onClose, onClear }: JournalPanelProps) {
  return (
    <div
      className="fixed inset-0 z-40 bg-black/60 flex justify-end"
      role="dialog"
      aria-modal="true"
      aria-label="Nhật ký giao dịch"
      onClick={onClose}
    >
      <div
        className="fluent-acrylic border-l border-white/10 w-[400px] max-w-full h-full flex flex-col shadow-2xl"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="px-3.5 py-2.5 border-b border-[#1F242D] flex items-center justify-between">
          <div>
            <div className="text-xs font-semibold text-neutral-100">Journal</div>
            <div className="text-[10px] text-neutral-500">
              Nhật ký mọi thay đổi chiến lược • {entries.length} mục • UTC+7
            </div>
          </div>
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={onClear}
              disabled={entries.length === 0}
              className="text-[10.5px] px-2 py-1 rounded border border-[#252C38] text-neutral-400 hover:text-neutral-200 disabled:opacity-40 cursor-pointer"
            >
              Xóa
            </button>
            <button
              type="button"
              onClick={onClose}
              className="text-[10.5px] px-2 py-1 rounded border border-[#252C38] text-neutral-200 hover:bg-[#1A1F29] cursor-pointer"
            >
              Đóng
            </button>
          </div>
        </div>

        <div className="overflow-y-auto p-3 space-y-1.5">
          {entries.length === 0 ? (
            <div className="text-[11px] text-neutral-500 text-center py-8">
              Chưa có ghi chép. Bấm Compose, Manual hoặc HOLD_GRID để bắt đầu.
            </div>
          ) : (
            entries.map((e) => {
              const k = KIND_STYLE[e.kind];
              return (
                <div
                  key={e.id}
                  className="bg-[#0D1015] border border-[#1B2029] rounded-md px-2.5 py-2"
                >
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-1.5 min-w-0">
                      <span
                        className={`text-[9px] font-bold px-1.5 py-0.5 rounded border ${k.cls}`}
                      >
                        {k.label}
                      </span>
                      <span className="text-[11px] font-medium text-neutral-200 truncate">
                        {e.title}
                      </span>
                    </div>
                    <span className="text-[10px] font-mono-num text-neutral-500 shrink-0">
                      {fmtTime(e.ts)} • #{e.rev}
                    </span>
                  </div>
                  {e.detail && (
                    <p className="text-[10.5px] leading-relaxed text-neutral-400 mt-1">
                      {e.detail}
                    </p>
                  )}
                </div>
              );
            })
          )}
        </div>
      </div>
    </div>
  );
}
