use crate::composer::guardrails::compute_xau_available_equity;
use crate::state::{CockpitState, NewsEvent};
use chrono::{DateTime, Datelike, NaiveDateTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::thread;
use std::time::Duration;

pub const MAX_OHLC_BARS: usize = 48;
pub const PRE_NEWS_WINDOW_SECS: i64 = 900;

/// Compact OHLC candle tuple `[timestamp_sec, open, high, low, close]` to keep
/// LLM prompt token footprint minimal.
pub type CompactCandle = (i64, f64, f64, f64, f64);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComposerInputBundle {
    pub login: String,
    pub symbol: String,
    pub bid: f64,
    pub ask: f64,
    pub equity: f64,
    pub xau_available_equity: f64,
    pub floating_usd: f64,
    pub open_lots: f64,
    pub avg_buy: Option<f64>,
    pub avg_sell: Option<f64>,
    pub btc_open: bool,
    pub m5_candles: Vec<CompactCandle>,
    pub h1_candles: Vec<CompactCandle>,
    pub m5_csv: String,
    pub h1_csv: String,
    pub next_usd_high_news: Option<NewsEvent>,
    pub pre_news_active: bool,
    #[serde(default)]
    pub news_headlines: Vec<crate::mt5::mcp_client::NewsHeadline>,
    #[serde(default)]
    pub economic_calendar: Vec<crate::mt5::mcp_client::CalendarItem>,
}

#[derive(Debug, Deserialize)]
struct RawBarObject {
    #[serde(alias = "ts", alias = "time")]
    timestamp: Option<i64>,
    #[serde(alias = "o")]
    open: f64,
    #[serde(alias = "h")]
    high: f64,
    #[serde(alias = "l")]
    low: f64,
    #[serde(alias = "c")]
    close: f64,
}

#[derive(Debug, Deserialize)]
struct RawNewsEntry {
    title: String,
    #[serde(default)]
    currency: String,
    #[serde(default)]
    impact: String,
    #[serde(default)]
    timestamp_utc: String,
    #[serde(default)]
    event_time_utc: i64,
}

fn read_file_with_retry(path: &Path) -> Option<String> {
    for attempt in 0..3 {
        match fs::read_to_string(path) {
            Ok(s) => return Some(s),
            Err(_) if attempt < 2 => thread::sleep(Duration::from_millis(15)),
            Err(_) => return None,
        }
    }
    None
}

/// Parses OHLC bars from `m5.json` / `h1.json` text.
/// Supports:
/// 1. JSON array of tuples: `[[ts, o, h, l, c], ...]`
/// 2. JSON object with `"bars"`: `{"bars": [[ts, o, h, l, c], ...]}`
/// 3. JSON array of objects: `[{"timestamp": ts, "open": o, ...}, ...]`
/// 4. Compact CSV lines: `ts,o,h,l,c` (with optional header)
/// Returns up to the last 48 bars (oldest -> newest).
pub fn parse_bars_content(raw: &str) -> Vec<CompactCandle> {
    let trimmed = raw.trim().trim_start_matches('\u{feff}');
    if trimmed.is_empty() {
        return Vec::new();
    }

    let mut bars: Vec<CompactCandle> = if let Ok(v) = serde_json::from_str::<Vec<CompactCandle>>(trimmed) {
        v
    } else if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
        if let Some(arr) = val.get("bars").and_then(|b| b.as_array()) {
            arr.iter()
                .filter_map(|item| serde_json::from_value::<CompactCandle>(item.clone()).ok())
                .collect()
        } else if let Ok(objs) = serde_json::from_value::<Vec<RawBarObject>>(val) {
            objs.into_iter()
                .map(|o| (o.timestamp.unwrap_or(0), o.open, o.high, o.low, o.close))
                .collect()
        } else {
            Vec::new()
        }
    } else {
        trimmed
            .lines()
            .filter_map(|line| {
                let parts: Vec<&str> = line.split(',').map(|p| p.trim()).collect();
                if parts.len() < 5 {
                    return None;
                }
                let ts = parts[0].parse::<i64>().ok()?;
                let o = parts[1].parse::<f64>().ok()?;
                let h = parts[2].parse::<f64>().ok()?;
                let l = parts[3].parse::<f64>().ok()?;
                let c = parts[4].parse::<f64>().ok()?;
                Some((ts, o, h, l, c))
            })
            .collect()
    };

    bars.retain(|b| b.1.is_finite() && b.2.is_finite() && b.3.is_finite() && b.4.is_finite());
    if bars.len() > MAX_OHLC_BARS {
        bars = bars.split_off(bars.len() - MAX_OHLC_BARS);
    }
    bars
}

/// Reads and parses up to 48 bars from `<bridge_dir>/<filename>`.
pub fn load_bars_from_file(path: &Path) -> Vec<CompactCandle> {
    if !path.is_file() {
        return Vec::new();
    }
    read_file_with_retry(path)
        .map(|raw| parse_bars_content(&raw))
        .unwrap_or_default()
}

pub fn format_candles_csv(candles: &[CompactCandle]) -> String {
    candles
        .iter()
        .map(|(ts, o, h, l, c)| format!("{},{:.2},{:.2},{:.2},{:.2}", ts, o, h, l, c))
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse_event_epoch(entry: &RawNewsEntry) -> Option<i64> {
    if entry.event_time_utc > 0 {
        return Some(entry.event_time_utc);
    }
    let ts = entry.timestamp_utc.trim();
    if ts.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(ts) {
        return Some(dt.timestamp());
    }
    if let Ok(ndt) = NaiveDateTime::parse_from_str(ts, "%Y.%m.%d %H:%M:%S")
        .or_else(|_| NaiveDateTime::parse_from_str(ts, "%Y-%m-%d %H:%M:%S"))
        .or_else(|_| NaiveDateTime::parse_from_str(ts, "%Y.%m.%d %H:%M"))
    {
        return Some(Utc.from_utc_datetime(&ndt).timestamp());
    }
    None
}

/// Parses `news.json` content and returns the next active or upcoming USD HIGH
/// calendar event in the current week (or within `[-900s, +7d]`), relative to `now_utc`.
pub fn parse_next_usd_high_news(raw: &str, now_utc: i64) -> Option<NewsEvent> {
    let trimmed = raw.trim().trim_start_matches('\u{feff}');
    if trimmed.is_empty() {
        return None;
    }

    let entries: Vec<RawNewsEntry> = serde_json::from_str(trimmed).ok()?;
    let now_dt = Utc.timestamp_opt(now_utc, 0).single()?;
    let current_iso_week = now_dt.iso_week();
    let max_lookahead = now_utc + 7 * 86_400;

    let mut candidates: Vec<NewsEvent> = entries
        .into_iter()
        .filter(|e| {
            e.currency.trim().eq_ignore_ascii_case("USD")
                && e.impact.trim().eq_ignore_ascii_case("HIGH")
        })
        .filter_map(|e| {
            let epoch = parse_event_epoch(&e)?;
            let ev_dt = Utc.timestamp_opt(epoch, 0).single()?;
            let in_current_week = ev_dt.iso_week() == current_iso_week;
            let in_active_window = epoch >= now_utc - PRE_NEWS_WINDOW_SECS && epoch <= max_lookahead;
            if !(in_current_week || in_active_window) {
                return None;
            }
            if epoch < now_utc - PRE_NEWS_WINDOW_SECS {
                return None;
            }
            let ts_str = if !e.timestamp_utc.trim().is_empty() {
                e.timestamp_utc
            } else {
                ev_dt.to_rfc3339()
            };
            Some(NewsEvent {
                title: e.title,
                currency: "USD".to_string(),
                impact: "HIGH".to_string(),
                timestamp_utc: ts_str,
                event_time_utc: epoch,
                seconds_until: epoch - now_utc,
            })
        })
        .collect();

    candidates.sort_by_key(|ev| ev.event_time_utc);
    candidates.into_iter().next()
}

pub fn load_next_news_from_file(path: &Path, now_utc: i64) -> Option<NewsEvent> {
    if !path.is_file() {
        return None;
    }
    let raw = read_file_with_retry(path)?;
    parse_next_usd_high_news(&raw, now_utc)
}

pub fn is_pre_news_window(event_time_utc: i64, now_utc: i64) -> bool {
    event_time_utc > 0
        && now_utc >= event_time_utc - PRE_NEWS_WINDOW_SECS
        && now_utc <= event_time_utc + PRE_NEWS_WINDOW_SECS
}

/// Collects market snapshots, compact M5/H1 tuples (from `bridge_dir` if provided),
/// and USD HIGH calendar data.
pub fn collect_inputs(state: &CockpitState) -> ComposerInputBundle {
    collect_inputs_with_dir(state, None)
}

pub fn collect_inputs_with_dir(
    state: &CockpitState,
    bridge_dir: Option<&Path>,
) -> ComposerInputBundle {
    let now_utc = Utc::now().timestamp();
    let (m5_candles, h1_candles, disk_news) = if let Some(dir) = bridge_dir {
        (
            load_bars_from_file(&dir.join("m5.json")),
            load_bars_from_file(&dir.join("h1.json")),
            load_next_news_from_file(&dir.join("news.json"), now_utc),
        )
    } else {
        (Vec::new(), Vec::new(), None)
    };

    let next_usd_high_news = disk_news
        .or_else(|| {
            state
                .next_news
                .clone()
                .filter(|n| n.currency == "USD" && n.impact == "HIGH")
                .map(|mut n| {
                    if n.event_time_utc <= 0 {
                        if let Ok(dt) = DateTime::parse_from_rfc3339(&n.timestamp_utc) {
                            n.event_time_utc = dt.timestamp();
                        }
                    }
                    if n.event_time_utc > 0 {
                        n.seconds_until = n.event_time_utc - now_utc;
                    }
                    n
                })
        });

    let pre_news_active = next_usd_high_news
        .as_ref()
        .is_some_and(|n| is_pre_news_window(n.event_time_utc, now_utc))
        || state
            .strategy
            .news_guard
            .as_ref()
            .is_some_and(|ng| ng.pre_news_active);

    let m5_csv = format_candles_csv(&m5_candles);
    let h1_csv = format_candles_csv(&h1_candles);
    let xau_available_equity = compute_xau_available_equity(state.account.equity);

    ComposerInputBundle {
        login: state.account.login.clone(),
        symbol: state.account.symbol.clone(),
        bid: state.account.bid,
        ask: state.account.ask,
        equity: state.account.equity,
        xau_available_equity,
        floating_usd: state.account.floating_usd,
        open_lots: state.account.open_lots,
        avg_buy: state.account.avg_buy,
        avg_sell: state.account.avg_sell,
        btc_open: state.account.btc_open,
        m5_candles,
        h1_candles,
        m5_csv,
        h1_csv,
        next_usd_high_news,
        pre_news_active,
        news_headlines: state.news_headlines.clone(),
        economic_calendar: state.economic_calendar.clone(),
    }
}
