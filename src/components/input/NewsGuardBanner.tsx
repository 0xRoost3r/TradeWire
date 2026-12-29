import { useEffect, useState } from "react";
import { formatUsInt } from "../../lib/format";
import { computeNewsWindowState, resolveNewsBannerData } from "../../lib/news";
import type { NewsEvent, NewsGuard } from "../../types/strategy";

interface NewsGuardBannerProps {
  news: NewsEvent | null;
  newsGuard?: NewsGuard | null;
  preNewsGuard?: boolean;
  nowMs?: number;
}

export function NewsGuardBanner({
  news,
  newsGuard = null,
  preNewsGuard = false,
  nowMs: externalNowMs,
}: NewsGuardBannerProps) {
  const [internalNowMs, setInternalNowMs] = useState<number>(() => Date.now());
  const effectiveNowMs = externalNowMs ?? internalNowMs;

  const resolved = resolveNewsBannerData(news, newsGuard);
  const eventTimeUtc = resolved?.eventTimeUtc ?? null;

  useEffect(() => {
    if (externalNowMs !== undefined || !resolved) return;
    setInternalNowMs(Date.now());
    const id = window.setInterval(() => {
      setInternalNowMs(Date.now());
    }, 1000);
    return () => window.clearInterval(id);
  }, [externalNowMs, eventTimeUtc, Boolean(resolved)]);

  if (!resolved) {
    return (
      <section className="panel rounded-lg px-2.5 py-1.5 flex items-center justify-between">
        <span className="text-[11px] text-zinc-400">
          Không có tin USD HIGH sắp tới
        </span>
        <span className="text-[9.5px] font-mono-num text-zinc-500">
          UTC+7
        </span>
      </section>
    );
  }

  const countdown = computeNewsWindowState(
    resolved.eventTimeUtc,
    effectiveNowMs,
    resolved.preNewsActive || preNewsGuard
  );

  return (
    <section
      className={`panel rounded-lg px-2.5 py-1.5 flex items-center justify-between gap-2 transition-colors ${
        countdown.guardActive ? "border-l-2 border-l-amber-400" : ""
      }`}
    >
      <div className="flex items-start gap-2 min-w-0">
        <div
          className={`mt-0.5 shrink-0 ${
            countdown.guardActive ? "text-amber-400" : "text-zinc-400"
          }`}
          aria-hidden="true"
        >
          <svg
            className="w-4 h-4"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="2"
          >
            <path d="M18 8a6 6 0 0 0-12 0c0 7-3 9-3 9h18s-3-2-3-9" />
            <path d="M13.73 21a2 2 0 0 1-3.46 0" />
          </svg>
        </div>
        <div className="min-w-0">
          <div className="flex items-center gap-1.5">
            <span className="text-[11px] font-semibold tracking-wide text-zinc-100 uppercase truncate">
              {resolved.title}
            </span>
            <span className="text-[9px] font-semibold px-1.5 py-0.2 rounded bg-white/8 text-zinc-300 border border-white/10 shrink-0">
              {resolved.impact}
            </span>
          </div>
          <p
            className={`text-[10px] leading-tight mt-0.5 truncate ${
              countdown.guardActive
                ? "text-amber-300 font-medium"
                : "text-neutral-400"
            }`}
          >
            {countdown.guardActive
              ? `PRE-NEWS ACTIVE • Ép distance ≥ ${formatUsInt(resolved.minDistance)}`
              : `Pre-News Guard tự bật [T-15m..T+15m] (Dist ≥ ${formatUsInt(resolved.minDistance)})`}
          </p>
        </div>
      </div>

      <div className="text-right shrink-0">
        <div
          className={`font-mono-num text-sm font-bold tracking-tight ${
            countdown.guardActive ? "text-amber-400" : "text-zinc-100"
          }`}
        >
          {countdown.countdownLabel}
        </div>
        <div className="text-[9.5px] font-mono-num text-neutral-500">
          UTC+7
        </div>
      </div>
    </section>
  );
}
