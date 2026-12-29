export type OperatingMode = "AUTO_PILOT" | "HITL" | "MANUAL";
export type ModeEa = "am" | "duong";
export type OrderMode = ModeEa;
export type KeyframeTriggerType = "price_cross" | "time_reached";
export type KeyframeAction = "BUY" | "SELL" | "HOLD" | "COMPOSE";
export type KeyframeStatus = "PENDING" | "HIT" | "EXPIRED" | "CANCELLED";
export type AiProviderId = "claude" | "openai" | "gemini" | "custom";

export const VOLUME_CAP_LADDER = [0.02, 0.09, 0.3, 0.51, 0.68] as const;

export const VOLUME_TIER_LABELS = [
  "SEED",
  "PROBE",
  "CORE",
  "HEAVY",
  "CAP",
] as const;

export interface PriceZone {
  low: number;
  high: number;
}

export interface Keyframe {
  id: string;
  trigger_type: KeyframeTriggerType;
  price: number | null;
  time_utc: string | null;
  action: KeyframeAction;
  note: string;
  status: KeyframeStatus;
}

export interface NewsGuard {
  title: string;
  impact: "HIGH" | "MEDIUM" | "LOW" | string;
  event_time_utc: number;
  pre_news_active: boolean;
  min_distance: number;
}

export interface AckStatus {
  rev: number;
  login: string;
  applied_at: number;
  status: "ok" | "error";
  error: string | null;
}

/**
 * Matches shared/strategy.schema.json & SPEC.md §3.1.
 */
export interface StrategyContract {
  schema_version: 1;
  rev: number;
  login: string;
  symbol: string;
  mode: OperatingMode;
  ai_model?: string;
  buy_zone: PriceZone | null;
  sell_zone: PriceZone | null;
  mode_ea: ModeEa;
  volume: number;
  multiplier: number;
  volume_cap_tier: number;
  distance: number;
  takeprofit: number;
  sl_pips?: number | null;
  stoploss: number;
  hold_grid: boolean;
  avg_buy: number | null;
  avg_sell: number | null;
  btc_reserve_lock: number;
  model_used: string;
  latency_ms: number;
  news_guard: NewsGuard | null;
  analysis_vi: string;
  keyframes: Keyframe[];
  updated_at: string;
  // Optional legacy aliases tolerated during transition
  order_mode?: string;
  lot_base?: number;
  lot_multiplier?: number;
  pre_news_guard?: boolean;
}

export interface NewsEvent {
  title: string;
  currency: string;
  impact: "HIGH" | "MEDIUM" | "LOW" | string;
  timestamp_utc: string;
  event_time_utc?: number;
  seconds_until?: number;
}

export interface Mt5AccountSnapshot {
  connected: boolean;
  login: string;
  symbol: string;
  bid: number;
  ask: number;
  digits?: number | null;
  currency?: string | null;
  is_cent?: boolean | null;
  units_normalized?: boolean | null;
  equity: number;
  balance: number;
  floating_usd: number;
  floating_pips: number;
  open_lots: number;
  avg_buy: number | null;
  avg_sell: number | null;
  btc_open: boolean;
  xau_available_equity: number;
  daily_pnl_cents: number;
  daily_goal_cents: number;
  overlay_attached: boolean;
  last_sync_ms: number;
}

export interface NewsHeadline {
  id: string;
  datetime: string;
  subject: string;
  category: string;
}

export interface CalendarItem {
  id: string;
  event_id: string;
  time: string;
  name: string;
  importance: string;
  country_id: string;
  actual: number | null;
  forecast: number | null;
  prev: number | null;
}

export type CompactCandle = [number, number, number, number, number];

export interface OpenPosition {
  ticket: string;
  symbol: string;
  side: string;
  volume: number;
  price_open: number;
  price_last: number;
  sl?: number | null;
  tp?: number | null;
  profit_usd: number;
  comment: string;
}

export interface PendingOrder {
  ticket: string;
  symbol: string;
  order_type: string;
  volume: number;
  price_open: number;
  sl?: number | null;
  tp?: number | null;
  comment: string;
}

export interface TradeActionResult {
  ok: boolean;
  action: string;
  symbol: string;
  tickets: string[];
  message: string;
}

export interface CockpitState {
  account: Mt5AccountSnapshot;
  strategy: StrategyContract;
  next_news: NewsEvent | null;
  news_headlines?: NewsHeadline[];
  economic_calendar?: CalendarItem[];
  h1_candles?: CompactCandle[];
  open_positions?: OpenPosition[];
  pending_orders?: PendingOrder[];
  ack: AckStatus | null;
  pending_proposal: StrategyContract | null;
  mt5_detected: boolean;
  ea_attached: boolean;
  ai_provider: AiProviderId;
  ai_status: "ready" | "composing" | "fallback";
  ai_thinking?: string | null;
  last_error: string | null;
}

export function getStrategyModeEa(strategy: StrategyContract): ModeEa {
  const raw = strategy.mode_ea ?? strategy.order_mode;
  return raw === "duong" ? "duong" : "am";
}

export function getStrategyVolume(strategy: StrategyContract): number {
  return strategy.volume ?? strategy.lot_base ?? 0.02;
}

export function getStrategyMultiplier(strategy: StrategyContract): number {
  return strategy.multiplier ?? strategy.lot_multiplier ?? 1.3;
}

export function getStrategyPreNewsActive(strategy: StrategyContract): boolean {
  return strategy.news_guard?.pre_news_active ?? strategy.pre_news_guard ?? false;
}

export const INITIAL_COCKPIT_STATE: CockpitState = {
  account: {
    connected: false,
    login: "",
    symbol: "XAUUSD",
    bid: 0,
    ask: 0,
    equity: 0,
    balance: 0,
    floating_usd: 0,
    floating_pips: 0,
    open_lots: 0,
    avg_buy: null,
    avg_sell: null,
    btc_open: false,
    xau_available_equity: 0,
    daily_pnl_cents: 0,
    daily_goal_cents: 200,
    overlay_attached: false,
    last_sync_ms: 0,
  },
  strategy: {
    schema_version: 1,
    rev: 105,
    login: "",
    symbol: "XAUUSD",
    mode: "AUTO_PILOT",
    ai_model: "gemini-4-helium",
    buy_zone: { low: 3631.0, high: 3635.5 },
    sell_zone: null,
    mode_ea: "am",
    volume: 0.02,
    multiplier: 1.3,
    volume_cap_tier: 1,
    distance: 120,
    takeprofit: 25,
    stoploss: -10000,
    hold_grid: false,
    avg_buy: null,
    avg_sell: null,
    btc_reserve_lock: 4000,
    model_used: "gemini-4-helium",
    latency_ms: 0,
    news_guard: null,
    analysis_vi:
      "Đang chờ kết nối MetaTrader 5 và TradeWire_EA. Chiến lược mặc định sẵn sàng đồng bộ.",
    keyframes: [],
    updated_at: new Date().toISOString(),
  },
  next_news: null,
  ack: null,
  pending_proposal: null,
  mt5_detected: false,
  ea_attached: false,
  ai_provider: "gemini",
  ai_status: "ready",
  last_error: null,
};

export type Mt5LinkMode = "auto" | "instance" | "manual";

export interface AppSettings {
  mt5_link_mode: Mt5LinkMode;
  linked_data_folder: string | null;
  gemini_api_key: string | null;
  gemini_model: string;
  claude_api_key: string | null;
  claude_model: string;
  openai_api_key: string | null;
  openai_model: string;
  custom_base_url: string;
  custom_api_key: string | null;
  custom_model: string;
  ai_provider: AiProviderId;
  default_mode: OperatingMode;
  symbol: string;
  mode_ea: ModeEa;
  volume: number;
  multiplier: number;
  stoploss_cents: number;
  btc_reserve_lock: number;
  daily_goal_cents: number;
  mcp_enabled: boolean;
  mcp_terminal_url: string;
  mcp_metaeditor_url: string;
  mcp_auth_token: string | null;
}

export interface McpTestResult {
  ok: boolean;
  latency_ms: number;
  server: string | null;
  login: string | null;
  connection_state: string | null;
  ea_chart: string | null;
  target_chart_has_ea: boolean;
  message: string;
}

export interface DetectedMt5Instance {
  pid: number;
  exe_path: string;
  data_folder: string;
  portable: boolean;
  has_bridge_dir: boolean;
  has_state_json: boolean;
}

export interface SettingsAutoFill {
  settings: AppSettings;
  api_key_source: "saved" | "env" | "none";
  model_source: "saved" | "env" | "default";
  detected_instances: DetectedMt5Instance[];
  active_data_folder: string | null;
}

export interface LlmTestResult {
  ok: boolean;
  latency_ms: number;
  status_code: number | null;
  message: string;
}
