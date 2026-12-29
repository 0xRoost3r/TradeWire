import { useEffect, useRef } from "react";
import type { StrategyContract } from "../../types/strategy";
import { Spinner } from "../chrome/Spinner";

interface AiResponseTextCardProps {
  strategy: StrategyContract;
  loading?: boolean;
  thinking?: string | null;
  elapsedMs?: number;
}

export function AiResponseTextCard({
  strategy,
  loading = false,
  thinking = null,
  elapsedMs = 0,
}: AiResponseTextCardProps) {
  const isMock = strategy.latency_ms === 0;
  const elapsedSec = (elapsedMs / 1000).toFixed(1);
  const thinkingRef = useRef<HTMLDivElement | null>(null);
  const text =
    strategy.analysis_vi?.trim() ||
    "Chưa có nội dung phân tích. Nhấn Compose để nhận phản hồi mới từ AI Router.";

  useEffect(() => {
    if (loading && thinkingRef.current) {
      thinkingRef.current.scrollTop = thinkingRef.current.scrollHeight;
    }
  }, [loading, thinking]);

  return (
    <section className="panel rounded-lg p-2 flex flex-col gap-1.5 flex-1 min-h-0">
      <div className="flex items-center justify-between shrink-0">
        <div className="flex items-center gap-1.5">
          <span className="text-[9.5px] uppercase tracking-wider text-zinc-400">
            Response · Text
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
          {strategy.model_used || strategy.ai_model || "gemini-4-helium"}
        </span>
      </div>

      {loading ? (
        <div className="flex-1 min-h-0 flex flex-col gap-1.5 overflow-hidden">
          <div className="flex items-center justify-between gap-2 text-[10px] text-zinc-300 shrink-0">
            <div className="flex items-center gap-1.5">
              <Spinner className="w-3 h-3 text-amber-400" />
              <span>
                {thinking
                  ? "AI đang suy luận trực tiếp..."
                  : "Đang chờ luồng suy luận từ AI..."}
              </span>
            </div>
            <span className="font-mono-num text-zinc-400">{elapsedSec}s</span>
          </div>

          {thinking ? (
            <div
              ref={thinkingRef}
              className="flex-1 min-h-0 bg-[#14151A] border border-white/6 border-l-2 border-l-amber-400 rounded px-2 py-1.5 overflow-y-auto"
            >
              <div className="text-[8.5px] uppercase tracking-wider text-amber-400 mb-0.5 font-mono-num">
                AI Thinking (Live)
              </div>
              <div className="text-[9.5px] leading-snug text-zinc-300 font-mono-num whitespace-pre-wrap break-words">
                {thinking}
              </div>
            </div>
          ) : (
            <div className="flex-1 min-h-0 overflow-hidden bg-[#14151A] border border-white/6 rounded p-2 space-y-1.5">
              <div className="h-2.5 rounded tw-skeleton w-full" />
              <div className="h-2.5 rounded tw-skeleton w-5/6" />
              <div className="h-2.5 rounded tw-skeleton w-2/3" />
            </div>
          )}
        </div>
      ) : (
        <div className="flex-1 min-h-0 flex flex-col gap-1.5 overflow-hidden">
          {thinking && (
            <div className="bg-[#14151A] border border-white/6 border-l-2 border-l-amber-400 rounded px-2 py-1.5 max-h-[84px] overflow-y-auto shrink-0">
              <div className="text-[8.5px] uppercase tracking-wider text-amber-400 mb-0.5 font-mono-num">
                AI Thinking
              </div>
              <div className="text-[9.5px] leading-snug text-zinc-400 font-mono-num whitespace-pre-wrap break-words">
                {thinking}
              </div>
            </div>
          )}
          <div className="flex-1 min-h-0 overflow-auto bg-[#14151A] border border-white/6 rounded p-2 text-[10.5px] leading-relaxed text-zinc-200 whitespace-pre-wrap break-words">
            {text}
          </div>
        </div>
      )}
    </section>
  );
}
