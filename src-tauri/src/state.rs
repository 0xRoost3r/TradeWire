use crate::composer::triggers::TriggerQueue;
use chrono::Utc;
use serde::{Deserialize, Deserializer, Serialize};
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};

pub const DEFAULT_GEMINI_MODEL: &str = "gemini-4-helium";
pub const BTC_RESERVE_USD: f64 = 0.0;

pub fn configured_gemini_model() -> String {
    std::env::var("TRADEWIRE_GEMINI_MODEL")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_GEMINI_MODEL.to_string())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PriceZone {
    pub low: f64,
    pub high: f64,
}

fn default_trigger_type() -> String {
    "price_cross".to_string()
}

fn default_kf_status() -> String {
    "PENDING".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Keyframe {
    #[serde(default)]
    pub id: String,
    #[serde(default = "default_trigger_type")]
    pub trigger_type: String,
    #[serde(default)]
    pub price: Option<f64>,
    #[serde(default)]
    pub time_utc: Option<String>,
    #[serde(alias = "dir")]
    pub action: String,
    #[serde(default, alias = "label")]
    pub note: String,
    #[serde(default = "default_kf_status")]
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NewsGuard {
    pub title: String,
    pub impact: String,
    pub event_time_utc: i64,
    pub pre_news_active: bool,
    pub min_distance: i32,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct StrategyContract {
    pub schema_version: u32,
    pub rev: u64,
    pub login: String,
    pub symbol: String,
    pub mode: String,
    pub ai_model: String,
    pub buy_zone: Option<PriceZone>,
    pub sell_zone: Option<PriceZone>,
    pub mode_ea: String,
    pub volume: f64,
    pub multiplier: f64,
    pub volume_cap_tier: usize,
    pub distance: i32,
    pub takeprofit: i32,
    #[serde(default)]
    pub sl_pips: Option<i32>,
    pub stoploss: f64,
    pub hold_grid: bool,
    pub avg_buy: Option<f64>,
    pub avg_sell: Option<f64>,
    pub btc_reserve_lock: f64,
    pub model_used: String,
    pub latency_ms: u64,
    pub news_guard: Option<NewsGuard>,
    pub analysis_vi: String,
    pub keyframes: Vec<Keyframe>,
    pub updated_at: String,
}

fn default_schema_version() -> u32 {
    1
}

fn default_symbol() -> String {
    "XAUUSD".to_string()
}

fn default_mode() -> String {
    "AUTO_PILOT".to_string()
}

fn default_ai_model() -> String {
    configured_gemini_model()
}

fn default_mode_ea() -> String {
    "am".to_string()
}

fn default_volume() -> f64 {
    0.02
}

fn default_multiplier() -> f64 {
    1.3
}

fn default_btc_reserve() -> f64 {
    BTC_RESERVE_USD
}

#[derive(Deserialize)]
struct StrategyContractRaw {
    #[serde(default = "default_schema_version")]
    schema_version: u32,
    rev: u64,
    login: String,
    #[serde(default = "default_symbol")]
    symbol: String,
    #[serde(default = "default_mode")]
    mode: String,
    #[serde(default = "default_ai_model")]
    ai_model: String,
    #[serde(default)]
    buy_zone: Option<PriceZone>,
    #[serde(default)]
    sell_zone: Option<PriceZone>,
    #[serde(alias = "order_mode", default = "default_mode_ea")]
    mode_ea: String,
    #[serde(alias = "lot_base", default = "default_volume")]
    volume: f64,
    #[serde(alias = "lot_multiplier", default = "default_multiplier")]
    multiplier: f64,
    #[serde(default)]
    volume_cap_tier: usize,
    distance: i32,
    takeprofit: i32,
    #[serde(default)]
    sl_pips: Option<i32>,
    stoploss: f64,
    #[serde(default)]
    hold_grid: bool,
    #[serde(default)]
    avg_buy: Option<f64>,
    #[serde(default)]
    avg_sell: Option<f64>,
    #[serde(default = "default_btc_reserve")]
    btc_reserve_lock: f64,
    #[serde(default = "default_ai_model")]
    model_used: String,
    #[serde(default)]
    latency_ms: u64,
    #[serde(default)]
    news_guard: Option<NewsGuard>,
    #[serde(default)]
    pre_news_guard: Option<bool>,
    #[serde(default)]
    analysis_vi: String,
    #[serde(default)]
    keyframes: Vec<Keyframe>,
    #[serde(default)]
    updated_at: String,
}

impl<'de> Deserialize<'de> for StrategyContract {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = StrategyContractRaw::deserialize(deserializer)?;
        let news_guard = match raw.news_guard {
            Some(ng) => Some(ng),
            None => match raw.pre_news_guard {
                Some(true) => Some(NewsGuard {
                    title: "USD HIGH".to_string(),
                    impact: "HIGH".to_string(),
                    event_time_utc: 0,
                    pre_news_active: true,
                    min_distance: 120,
                }),
                _ => None,
            },
        };

        Ok(StrategyContract {
            schema_version: raw.schema_version,
            rev: raw.rev,
            login: raw.login,
            symbol: raw.symbol,
            mode: raw.mode,
            ai_model: raw.ai_model,
            buy_zone: raw.buy_zone,
            sell_zone: raw.sell_zone,
            mode_ea: raw.mode_ea,
            volume: raw.volume,
            multiplier: raw.multiplier,
            volume_cap_tier: raw.volume_cap_tier,
            distance: raw.distance,
            takeprofit: raw.takeprofit,
            sl_pips: raw.sl_pips,
            stoploss: raw.stoploss,
            hold_grid: raw.hold_grid,
            avg_buy: raw.avg_buy,
            avg_sell: raw.avg_sell,
            btc_reserve_lock: raw.btc_reserve_lock,
            model_used: raw.model_used,
            latency_ms: raw.latency_ms,
            news_guard,
            analysis_vi: raw.analysis_vi,
            keyframes: raw.keyframes,
            updated_at: raw.updated_at,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NewsEvent {
    pub title: String,
    pub currency: String,
    pub impact: String,
    pub timestamp_utc: String,
    #[serde(default)]
    pub event_time_utc: i64,
    #[serde(default)]
    pub seconds_until: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Mt5AccountSnapshot {
    pub connected: bool,
    pub login: String,
    pub symbol: String,
    pub bid: f64,
    pub ask: f64,
    #[serde(default)]
    pub digits: Option<i32>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub is_cent: Option<bool>,
    #[serde(default)]
    pub units_normalized: Option<bool>,
    pub equity: f64,
    pub balance: f64,
    pub floating_usd: f64,
    pub floating_pips: i32,
    pub open_lots: f64,
    #[serde(default)]
    pub avg_buy: Option<f64>,
    #[serde(default)]
    pub avg_sell: Option<f64>,
    #[serde(default)]
    pub btc_open: bool,
    #[serde(default)]
    pub xau_available_equity: f64,
    pub daily_pnl_cents: i32,
    pub daily_goal_cents: i32,
    pub overlay_attached: bool,
    pub last_sync_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AckStatus {
    pub rev: u64,
    pub login: String,
    pub applied_at: i64,
    pub status: String,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CockpitState {
    pub account: Mt5AccountSnapshot,
    pub strategy: StrategyContract,
    pub next_news: Option<NewsEvent>,
    #[serde(default)]
    pub news_headlines: Vec<crate::mt5::mcp_client::NewsHeadline>,
    #[serde(default)]
    pub economic_calendar: Vec<crate::mt5::mcp_client::CalendarItem>,
    #[serde(default)]
    pub h1_candles: Vec<crate::composer::inputs::CompactCandle>,
    #[serde(default)]
    pub open_positions: Vec<crate::mt5::mcp_client::OpenPosition>,
    #[serde(default)]
    pub pending_orders: Vec<crate::mt5::mcp_client::PendingOrder>,
    #[serde(default)]
    pub ack: Option<AckStatus>,
    #[serde(default)]
    pub pending_proposal: Option<StrategyContract>,
    #[serde(default)]
    pub mt5_detected: bool,
    #[serde(default)]
    pub ea_attached: bool,
    pub ai_provider: String,
    pub ai_status: String,
    #[serde(default)]
    pub ai_thinking: Option<String>,
    pub last_error: Option<String>,
}

impl Default for CockpitState {
    fn default() -> Self {
        let now = Utc::now();
        let news_time = now + chrono::Duration::seconds(3600 + 14 * 60 + 22);
        let news_epoch = news_time.timestamp();
        let model = configured_gemini_model();
        let default_equity = 13177.84;

        Self {
            account: Mt5AccountSnapshot {
                connected: false,
                login: "184185280".to_string(),
                symbol: "XAUUSD".to_string(),
                bid: 3641.65,
                ask: 3641.81,
                digits: None,
                currency: Some("USD".to_string()),
                is_cent: Some(false),
                units_normalized: Some(true),
                equity: default_equity,
                balance: 13182.64,
                floating_usd: -4.80,
                floating_pips: -48,
                open_lots: 0.09,
                avg_buy: Some(3641.73),
                avg_sell: None,
                btc_open: false,
                xau_available_equity: (default_equity - BTC_RESERVE_USD).max(0.0),
                daily_pnl_cents: 145,
                daily_goal_cents: 200,
                overlay_attached: false,
                last_sync_ms: 400,
            },
            strategy: StrategyContract {
                schema_version: 1,
                rev: 105,
                login: "184185280".to_string(),
                symbol: "XAUUSD".to_string(),
                mode: "AUTO_PILOT".to_string(),
                ai_model: model.clone(),
                buy_zone: Some(PriceZone {
                    low: 3631.0,
                    high: 3635.5,
                }),
                sell_zone: None,
                mode_ea: "am".to_string(),
                volume: 0.02,
                multiplier: 1.3,
                volume_cap_tier: 1,
                distance: 120,
                takeprofit: 25,
                sl_pips: Some(100),
                stoploss: -10000.0,
                hold_grid: false,
                avg_buy: Some(3641.73),
                avg_sell: None,
                btc_reserve_lock: BTC_RESERVE_USD,
                model_used: model,
                latency_ms: 1200,
                news_guard: Some(NewsGuard {
                    title: "USD CPI m/m".to_string(),
                    impact: "HIGH".to_string(),
                    event_time_utc: news_epoch,
                    pre_news_active: false,
                    min_distance: 120,
                }),
                analysis_vi: "Đang chờ kết nối MT5 state.json. Chiến lược mặc định sẵn sàng đồng bộ xuống TradeWire_Overlay.".to_string(),
                keyframes: vec![
                    Keyframe {
                        id: "kf-1".to_string(),
                        trigger_type: "price_cross".to_string(),
                        price: Some(3655.0),
                        time_utc: None,
                        action: "SELL".to_string(),
                        note: "Kháng cự H1".to_string(),
                        status: "PENDING".to_string(),
                    },
                    Keyframe {
                        id: "kf-2".to_string(),
                        trigger_type: "price_cross".to_string(),
                        price: Some(3622.0),
                        time_utc: None,
                        action: "HOLD".to_string(),
                        note: "HOLD_GRID 2000".to_string(),
                        status: "PENDING".to_string(),
                    },
                ],
                updated_at: now.to_rfc3339(),
            },
            next_news: Some(NewsEvent {
                title: "USD CPI m/m".to_string(),
                currency: "USD".to_string(),
                impact: "HIGH".to_string(),
                timestamp_utc: news_time.to_rfc3339(),
                event_time_utc: news_epoch,
                seconds_until: 3600 + 14 * 60 + 22,
            }),
            news_headlines: Vec::new(),
            economic_calendar: Vec::new(),
            h1_candles: Vec::new(),
            open_positions: Vec::new(),
            pending_orders: Vec::new(),
            ack: None,
            pending_proposal: None,
            mt5_detected: false,
            ea_attached: false,
            ai_provider: "gemini".to_string(),
            ai_status: "ready".to_string(),
            ai_thinking: None,
            last_error: None,
        }
    }
}

#[derive(Clone)]
pub struct AppState {
    pub inner: Arc<Mutex<CockpitState>>,
    pub settings: Arc<Mutex<crate::config::AppSettings>>,
    pub mt5_files_dir: Arc<Mutex<Option<PathBuf>>>,
    pub db_path: PathBuf,
    pub trigger_queue: Arc<Mutex<TriggerQueue>>,
    pub mutation_epoch: Arc<AtomicU64>,
    pub compose_mutex: Arc<tokio::sync::Mutex<()>>,
}

impl AppState {
    pub fn new(db_path: PathBuf) -> Self {
        Self {
            inner: Arc::new(Mutex::new(CockpitState::default())),
            settings: Arc::new(Mutex::new(crate::config::AppSettings::default())),
            mt5_files_dir: Arc::new(Mutex::new(None)),
            db_path,
            trigger_queue: Arc::new(Mutex::new(TriggerQueue::new())),
            mutation_epoch: Arc::new(AtomicU64::new(0)),
            compose_mutex: Arc::new(tokio::sync::Mutex::new(())),
        }
    }
}
