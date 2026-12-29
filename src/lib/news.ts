import type { NewsEvent, NewsGuard } from "../types/strategy";

export const PRE_NEWS_WINDOW_SECONDS = 900;

export interface ResolvedNewsBanner {
  title: string;
  impact: string;
  eventTimeUtc: number | null;
  preNewsActive: boolean;
  minDistance: number;
}

export interface NewsCountdownState {
  diffSeconds: number | null;
  inPreNewsWindow: boolean;
  guardActive: boolean;
  countdownLabel: string;
}

export function resolveNewsBannerData(
  news: NewsEvent | null,
  newsGuard: NewsGuard | null
): ResolvedNewsBanner | null {
  if (!news && !newsGuard) return null;

  let eventTimeUtc: number | null = null;
  if (
    newsGuard &&
    typeof newsGuard.event_time_utc === "number" &&
    Number.isFinite(newsGuard.event_time_utc)
  ) {
    eventTimeUtc = newsGuard.event_time_utc;
  } else if (
    news &&
    typeof news.event_time_utc === "number" &&
    Number.isFinite(news.event_time_utc)
  ) {
    eventTimeUtc = news.event_time_utc;
  } else if (news?.timestamp_utc) {
    const parsedMs = Date.parse(news.timestamp_utc);
    if (Number.isFinite(parsedMs)) {
      eventTimeUtc = Math.floor(parsedMs / 1000);
    }
  }

  return {
    title: newsGuard?.title || news?.title || "USD HIGH NEWS",
    impact: newsGuard?.impact || news?.impact || "HIGH",
    eventTimeUtc,
    preNewsActive: newsGuard?.pre_news_active ?? false,
    minDistance: newsGuard?.min_distance ?? 120,
  };
}

export function formatHms(totalSeconds: number): string {
  const safe = Math.max(0, Math.floor(totalSeconds));
  const h = String(Math.floor(safe / 3600)).padStart(2, "0");
  const m = String(Math.floor((safe % 3600) / 60)).padStart(2, "0");
  const s = String(safe % 60).padStart(2, "0");
  return `${h}:${m}:${s}`;
}

export function computeNewsWindowState(
  eventTimeUtc: number | null,
  nowMs: number,
  backendPreNewsActive = false
): NewsCountdownState {
  if (eventTimeUtc === null || !Number.isFinite(eventTimeUtc)) {
    return {
      diffSeconds: null,
      inPreNewsWindow: false,
      guardActive: backendPreNewsActive,
      countdownLabel: "00:00:00",
    };
  }

  const diffSeconds = Math.round(eventTimeUtc - nowMs / 1000);
  const inPreNewsWindow =
    diffSeconds >= -PRE_NEWS_WINDOW_SECONDS &&
    diffSeconds <= PRE_NEWS_WINDOW_SECONDS;
  const guardActive = backendPreNewsActive || inPreNewsWindow;

  let countdownLabel: string;
  if (diffSeconds >= 0) {
    countdownLabel = `T-${formatHms(diffSeconds)}`;
  } else if (diffSeconds >= -PRE_NEWS_WINDOW_SECONDS) {
    countdownLabel = `T+${formatHms(Math.abs(diffSeconds))}`;
  } else {
    countdownLabel = "00:00:00";
  }

  return {
    diffSeconds,
    inPreNewsWindow,
    guardActive,
    countdownLabel,
  };
}
