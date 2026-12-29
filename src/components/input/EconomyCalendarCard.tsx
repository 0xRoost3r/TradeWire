import type { CalendarItem } from "../../types/strategy";
import { formatHanoiDateTime } from "../../lib/time";
import { Spinner } from "../chrome/Spinner";

interface EconomyCalendarCardProps {
  items?: CalendarItem[];
  loading?: boolean;
}

function fmtVal(value: number | null): string {
  if (value === null || Number.isNaN(value)) return "—";
  return value.toLocaleString("en-US", {
    minimumFractionDigits: 0,
    maximumFractionDigits: 2,
  });
}

function fmtTime(iso: string): string {
  return formatHanoiDateTime(iso);
}

function impactTone(importance: string): string {
  const low = importance.toLowerCase();
  if (low.includes("high")) return "border-l-2 border-l-red-400";
  if (low.includes("moderate") || low.includes("medium")) {
    return "border-l-2 border-l-amber-400";
  }
  return "border-l-2 border-l-white/15";
}

function impactLabel(importance: string): string {
  const low = importance.toLowerCase();
  if (low.includes("high")) return "HIGH";
  if (low.includes("moderate") || low.includes("medium")) return "MED";
  return "LOW";
}

export function EconomyCalendarCard({
  items = [],
  loading = false,
}: EconomyCalendarCardProps) {
  return (
    <section className="panel rounded-lg p-2 flex flex-col gap-1 flex-1 min-h-0">
      <div className="flex items-center justify-between shrink-0">
        <div className="flex items-center gap-1.5">
          <span className="text-[9.5px] uppercase tracking-wider text-zinc-400">
            Economy Calendar (This Week · UTC+7)
          </span>
          {loading && <Spinner className="w-2.5 h-2.5 text-zinc-400" />}
        </div>
        <span className="text-[9.5px] font-mono-num text-zinc-500">
          {items.length}
        </span>
      </div>

      {items.length === 0 ? (
        loading ? (
          <div className="space-y-1.5 flex-1 min-h-0 overflow-hidden bg-[#14151A] border border-white/6 rounded p-2">
            <div className="flex items-center gap-1.5 text-[10px] text-zinc-400">
              <Spinner className="w-3 h-3 text-zinc-400" />
              <span>Đang tải lịch kinh tế từ MT5...</span>
            </div>
            {[0, 1, 2].map((i) => (
              <div key={i} className="space-y-1">
                <div className="h-2.5 rounded tw-skeleton w-4/5" />
                <div className="h-2 rounded tw-skeleton w-1/2" />
              </div>
            ))}
          </div>
        ) : (
          <div className="text-[10px] text-zinc-500 bg-[#14151A] border border-white/6 rounded px-2 py-1 flex-1 min-h-0 flex items-center">
            Chưa có lịch kinh tế tuần này (bật MT5 MCP để tự tải)
          </div>
        )
      ) : (
        <div className="space-y-1 flex-1 min-h-0 overflow-y-auto pr-0.5">
          {items.map((item) => {
            const isUs = item.country_id === "840";
            const imp = impactLabel(item.importance);
            return (
              <div
                key={`${item.id}-${item.event_id}`}
                title={`${item.time} • ${item.importance}\n${item.name}`}
                className={`bg-[#14151A] border border-white/6 rounded px-2 py-1 space-y-0.5 ${impactTone(
                  item.importance
                )}`}
              >
                <div className="flex items-center justify-between gap-2">
                  <span className="text-[10px] text-zinc-200 truncate">
                    {item.name}
                  </span>
                  <div className="flex items-center gap-1 shrink-0 font-mono-num text-[9px] text-zinc-400">
                    {isUs && (
                      <span className="px-1 rounded bg-white/8 text-zinc-200">
                        US
                      </span>
                    )}
                    <span
                      className={
                        imp === "HIGH"
                          ? "text-red-400"
                          : imp === "MED"
                          ? "text-amber-400"
                          : "text-zinc-500"
                      }
                    >
                      {imp}
                    </span>
                  </div>
                </div>
                <div className="flex items-center justify-between text-[9px] font-mono-num text-zinc-500">
                  <span>{fmtTime(item.time)}</span>
                  <span className="space-x-2">
                    <span>A:{fmtVal(item.actual)}</span>
                    <span>F:{fmtVal(item.forecast)}</span>
                    <span>P:{fmtVal(item.prev)}</span>
                  </span>
                </div>
              </div>
            );
          })}
        </div>
      )}
    </section>
  );
}
