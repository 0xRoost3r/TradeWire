import type { NewsHeadline } from "../../types/strategy";
import { formatHanoiDateTime } from "../../lib/time";
import { Spinner } from "../chrome/Spinner";

interface NewsHeadlinesCardProps {
  headlines?: NewsHeadline[];
  loading?: boolean;
}

export function NewsHeadlinesCard({
  headlines = [],
  loading = false,
}: NewsHeadlinesCardProps) {
  return (
    <section className="panel rounded-lg p-2 flex flex-col gap-1 flex-1 min-h-0">
      <div className="flex items-center justify-between shrink-0">
        <div className="flex items-center gap-1.5">
          <span className="text-[9.5px] uppercase tracking-wider text-zinc-400">
            MT5 News (Last Week – Today · UTC+7)
          </span>
          {loading && <Spinner className="w-2.5 h-2.5 text-zinc-400" />}
        </div>
        <span className="text-[9.5px] font-mono-num text-zinc-500">
          {headlines.length}
        </span>
      </div>

      {headlines.length === 0 ? (
        loading ? (
          <div className="space-y-1.5 flex-1 min-h-0 overflow-hidden bg-[#14151A] border border-white/6 rounded p-2">
            <div className="flex items-center gap-1.5 text-[10px] text-zinc-400">
              <Spinner className="w-3 h-3 text-zinc-400" />
              <span>Đang tải tin tức MT5...</span>
            </div>
            {[0, 1, 2].map((i) => (
              <div key={i} className="space-y-1">
                <div className="h-2.5 rounded tw-skeleton w-5/6" />
                <div className="h-2 rounded tw-skeleton w-1/3" />
              </div>
            ))}
          </div>
        ) : (
          <div className="text-[10px] text-zinc-500 bg-[#14151A] border border-white/6 rounded px-2 py-1 flex-1 min-h-0 flex items-center">
            Chưa có tiêu đề báo chí (bật MT5 MCP để tự tải)
          </div>
        )
      ) : (
        <div className="space-y-1 flex-1 min-h-0 overflow-y-auto pr-0.5">
          {headlines.map((item) => {
            const stamp = formatHanoiDateTime(item.datetime);
            return (
              <div
                key={item.id || item.subject}
                title={`${item.category ? item.category + " • " : ""}${item.datetime}\n${item.subject}`}
                className="flex items-start justify-between gap-2 text-[10px] leading-snug bg-[#14151A] border border-white/6 rounded px-2 py-1"
              >
                <span className="text-zinc-200 line-clamp-2">{item.subject}</span>
                <span className="text-[9px] font-mono-num text-zinc-500 shrink-0">
                  {stamp}
                </span>
              </div>
            );
          })}
        </div>
      )}
    </section>
  );
}
