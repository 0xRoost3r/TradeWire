use crate::composer::inputs::CompactCandle;
use crate::mt5::bridge::normalize_snapshot_to_usd;
use crate::state::Mt5AccountSnapshot;
use anyhow::{anyhow, Context, Result};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Strict 8-tool read-only whitelist for MT5 Terminal MCP.
/// All trading, file I/O, tester, service, profile, alert, and DOM tools are excluded from `call_tool`.
pub const ALLOWED_TOOLS: [&str; 8] = [
    "get_trading_account_info",
    "get_trading_open_positions",
    "list_open_charts",
    "get_chart_history",
    "economic_calendar_list_values",
    "economic_calendar_get_event_by_id",
    "get_news_list",
    "get_terminal_info",
];

/// Explicit 4-tool trade execution whitelist invoked ONLY by user-triggered TradeWire order commands.
pub const TRADE_TOOLS: [&str; 4] = [
    "trade_send_market_order",
    "trade_send_pending_order",
    "trade_close_single_position",
    "trade_delete_order",
];

pub fn is_tool_allowed(tool_name: &str) -> bool {
    ALLOWED_TOOLS.contains(&tool_name)
}

pub fn is_trade_tool_allowed(tool_name: &str) -> bool {
    TRADE_TOOLS.contains(&tool_name)
}

/// Exness Gold pip size invariant (GEMINI.md): $1.00 = 10 pips (pip_size = 0.10)
/// regardless of whether the broker uses 2 or 3 digits.
pub fn pip_size_for_symbol(symbol: &str, digits: Option<i32>) -> f64 {
    let upper = symbol.trim().to_uppercase();
    if upper.contains("XAU") || upper.contains("GOLD") {
        return 0.10;
    }
    match digits {
        Some(3) => 0.01,
        Some(5) => 0.0001,
        Some(2) => 0.01,
        _ => 0.0001,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct McpTestResult {
    pub ok: bool,
    pub latency_ms: u64,
    pub server: Option<String>,
    pub login: Option<String>,
    pub connection_state: Option<String>,
    pub ea_chart: Option<String>,
    pub target_chart_has_ea: bool,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NewsHeadline {
    pub id: String,
    pub datetime: String,
    pub subject: String,
    pub category: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CalendarItem {
    pub id: String,
    pub event_id: String,
    pub time: String,
    pub name: String,
    pub importance: String,
    pub country_id: String,
    pub actual: Option<f64>,
    pub forecast: Option<f64>,
    pub prev: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct OpenPosition {
    pub ticket: String,
    pub symbol: String,
    pub side: String,
    pub volume: f64,
    pub price_open: f64,
    pub price_last: f64,
    #[serde(default)]
    pub sl: Option<f64>,
    #[serde(default)]
    pub tp: Option<f64>,
    pub profit_usd: f64,
    pub comment: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PendingOrder {
    pub ticket: String,
    pub symbol: String,
    pub order_type: String,
    pub volume: f64,
    pub price_open: f64,
    #[serde(default)]
    pub sl: Option<f64>,
    #[serde(default)]
    pub tp: Option<f64>,
    pub comment: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TradeActionResult {
    pub ok: bool,
    pub action: String,
    pub symbol: String,
    pub tickets: Vec<String>,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct McpChartSummary {
    pub chart_id: String,
    pub symbol: String,
    pub period: String,
    pub digits: Option<i32>,
    pub expert_name: Option<String>,
    pub has_overlay: bool,
}

pub struct Mt5McpClient {
    url: String,
    auth_token: String,
    http: Client,
    session_id: Mutex<Option<String>>,
}

impl Mt5McpClient {
    pub fn new(url: impl Into<String>, auth_token: impl Into<String>) -> Result<Self> {
        let http = Client::builder()
            .timeout(Duration::from_secs(4))
            .build()
            .context("Failed to build MCP HTTP client")?;
        Ok(Self {
            url: url.into().trim().to_string(),
            auth_token: auth_token.into().trim().to_string(),
            http,
            session_id: Mutex::new(None),
        })
    }

    fn auth_header(&self) -> String {
        format!("Bearer {}", self.auth_token)
    }

    async fn initialize_session(&self) -> Result<String> {
        let body = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "tradewire", "version": "0.1.0" }
            }
        });

        let resp = self
            .http
            .post(&self.url)
            .header("Authorization", self.auth_header())
            .header("Accept", "application/json, text/event-stream")
            .json(&body)
            .send()
            .await
            .context("Failed to connect to MT5 MCP initialize endpoint")?;

        if !resp.status().is_success() {
            return Err(anyhow!("MT5 MCP initialize returned HTTP {}", resp.status()));
        }

        let sid = resp
            .headers()
            .get("mcp-session-id")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string())
            .ok_or_else(|| anyhow!("Missing Mcp-Session-Id header from MT5 MCP"))?;

        // Complete MCP Streamable HTTP handshake.
        let _ = self
            .http
            .post(&self.url)
            .header("Authorization", self.auth_header())
            .header("Accept", "application/json, text/event-stream")
            .header("Mcp-Session-Id", &sid)
            .json(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
            .send()
            .await;

        if let Ok(mut guard) = self.session_id.lock() {
            *guard = Some(sid.clone());
        }
        Ok(sid)
    }

    async fn current_or_init_session(&self) -> Result<String> {
        if let Ok(guard) = self.session_id.lock() {
            if let Some(ref sid) = *guard {
                return Ok(sid.clone());
            }
        }
        self.initialize_session().await
    }

    /// Calls a whitelisted read-only MT5 MCP tool. Rejects any tool outside `ALLOWED_TOOLS`.
    pub async fn call_tool(&self, tool_name: &str, arguments: Value) -> Result<Value> {
        if !is_tool_allowed(tool_name) {
            return Err(anyhow!(
                "MCP tool '{}' is blocked by TradeWire's 8-tool allowlist",
                tool_name
            ));
        }

        let sid = self.current_or_init_session().await?;
        let raw = self.send_tool_call(&sid, tool_name, &arguments).await?;

        // Retry once if MT5 restarted or session expired (-32600).
        if raw["error"]["code"].as_i64() == Some(-32600) {
            let new_sid = self.initialize_session().await?;
            return self.extract_tool_json(
                &self.send_tool_call(&new_sid, tool_name, &arguments).await?,
                tool_name,
            );
        }

        self.extract_tool_json(&raw, tool_name)
    }

    /// Calls an explicitly whitelisted MT5 MCP trade execution tool (`TRADE_TOOLS`).
    pub async fn call_trade_tool(&self, tool_name: &str, arguments: Value) -> Result<Value> {
        if !is_trade_tool_allowed(tool_name) {
            return Err(anyhow!(
                "MCP trade tool '{}' is blocked by TradeWire's 4-tool trade allowlist",
                tool_name
            ));
        }

        let sid = self.current_or_init_session().await?;
        let raw = self.send_tool_call(&sid, tool_name, &arguments).await?;

        if raw["error"]["code"].as_i64() == Some(-32600) {
            let new_sid = self.initialize_session().await?;
            return self.extract_tool_json(
                &self.send_tool_call(&new_sid, tool_name, &arguments).await?,
                tool_name,
            );
        }

        self.extract_tool_json(&raw, tool_name)
    }

    /// Places a single pending LIMIT order (`buy_limit` below live price / `sell_limit` above live price)
    /// with mandatory Stop Loss (`sl_pips`) and Take Profit (`tp_pips`).
    #[allow(clippy::too_many_arguments)]
    pub async fn place_limit_order(
        &self,
        symbol: &str,
        side: &str,
        volume: f64,
        entry_price: Option<f64>,
        sl_pips: i32,
        tp_pips: i32,
        digits: Option<i32>,
        ref_price: f64,
        comment: &str,
    ) -> Result<TradeActionResult> {
        let sym = symbol.trim();
        let norm_side = match side.trim().to_lowercase().as_str() {
            "sell" | "sell_limit" => "sell",
            _ => "buy",
        };
        let vol = ((volume.clamp(0.01, 1.0)) * 100.0).round() / 100.0;
        if sym.is_empty() || vol < 0.01 {
            return Err(anyhow!("Symbol hoặc khối lượng không hợp lệ."));
        }
        let pip_sz = pip_size_for_symbol(sym, digits);
        let dec = digits.unwrap_or(3).clamp(0, 6) as i32;
        let factor = 10_f64.powi(dec);
        let round_p = |p: f64| (p * factor).round() / factor;

        let min_gap = 15.0 * pip_sz;
        let raw_entry = match entry_price.filter(|p| p.is_finite() && *p > 0.0) {
            Some(p) => {
                if ref_price > 0.0 {
                    if norm_side == "buy" {
                        p.min(ref_price - min_gap)
                    } else {
                        p.max(ref_price + min_gap)
                    }
                } else {
                    p
                }
            }
            None => {
                if ref_price <= 0.0 {
                    return Err(anyhow!("Thiếu giá tham chiếu để đặt lệnh Limit."));
                }
                if norm_side == "buy" {
                    (ref_price - 25.0 * pip_sz).max(pip_sz)
                } else {
                    ref_price + 25.0 * pip_sz
                }
            }
        };

        let sl_p = sl_pips.clamp(20, 1000) as f64;
        let tp_p = tp_pips.clamp(20, 1000) as f64;
        let price = round_p(raw_entry.max(pip_sz));
        let (order_type, sl, tp) = if norm_side == "sell" {
            (
                "sell_limit",
                round_p(price + sl_p * pip_sz),
                round_p((price - tp_p * pip_sz).max(pip_sz)),
            )
        } else {
            (
                "buy_limit",
                round_p((price - sl_p * pip_sz).max(pip_sz)),
                round_p(price + tp_p * pip_sz),
            )
        };

        let args = json!({
            "symbol": sym,
            "type": order_type,
            "volume": vol,
            "price": price,
            "sl": sl,
            "tp": tp,
            "comment": comment.chars().take(31).collect::<String>(),
        });

        let res = self.call_trade_tool("trade_send_pending_order", args).await?;
        let ok = res["ok"].as_bool().unwrap_or(false)
            || res["retcode"].as_i64() == Some(10009);
        let ticket = extract_ticket_from_trade_response(&res);
        if !ok {
            let err_msg = res["error"]
                .as_str()
                .or_else(|| res["comment"].as_str())
                .unwrap_or("MT5 từ chối lệnh Limit");
            return Err(anyhow!("{}", err_msg));
        }
        let tickets = ticket.into_iter().collect::<Vec<_>>();
        Ok(TradeActionResult {
            ok: true,
            action: format!("LIMIT_{}", norm_side.to_uppercase()),
            symbol: sym.to_string(),
            message: format!(
                "Đã đặt {} {} lot {} @ {} (SL {}, TP {}, ticket #{}).",
                order_type.to_uppercase(),
                vol,
                sym,
                price,
                sl,
                tp,
                tickets.first().map(|s| s.as_str()).unwrap_or("—")
            ),
            tickets,
        })
    }

    /// Places a grid of 100% PENDING LIMIT orders (`buy_limit` below live price / `sell_limit` above live price),
    /// each with its own Stop Loss (`sl_pips`) and Take Profit (`tp_pips`). Never places market orders.
    #[allow(clippy::too_many_arguments)]
    pub async fn place_grid_orders(
        &self,
        symbol: &str,
        side: &str,
        base_volume: f64,
        multiplier: f64,
        levels: usize,
        distance_pips: i32,
        sl_pips: i32,
        tp_pips: i32,
        digits: Option<i32>,
        ref_price: f64,
        anchor_price: Option<f64>,
    ) -> Result<TradeActionResult> {
        let sym = symbol.trim();
        let norm_side = match side.trim().to_lowercase().as_str() {
            "sell" | "sell_limit" => "sell",
            _ => "buy",
        };
        let clamped_levels = levels.clamp(2, 6);
        let dist = distance_pips.clamp(10, 2000);
        let mult = multiplier.clamp(1.0, 2.0);
        let base_vol = ((base_volume.clamp(0.01, 1.0)) * 100.0).round() / 100.0;
        if sym.is_empty() || ref_price <= 0.0 {
            return Err(anyhow!("Thiếu symbol hoặc giá tham chiếu để đặt lưới Limit."));
        }

        let pip_sz = pip_size_for_symbol(sym, digits);
        let min_gap = 15.0 * pip_sz;
        let first_entry = match anchor_price.filter(|p| p.is_finite() && *p > 0.0) {
            Some(p) => {
                if norm_side == "buy" {
                    p.min(ref_price - min_gap)
                } else {
                    p.max(ref_price + min_gap)
                }
            }
            None => {
                if norm_side == "buy" {
                    (ref_price - (dist as f64) * pip_sz).max(pip_sz)
                } else {
                    ref_price + (dist as f64) * pip_sz
                }
            }
        };

        let mut tickets: Vec<String> = Vec::new();
        let mut errors: Vec<String> = Vec::new();
        let mut cur_vol = base_vol;

        for lvl in 0..clamped_levels {
            if lvl > 0 {
                cur_vol = ((cur_vol * mult).clamp(0.01, 1.0) * 100.0).round() / 100.0;
            }
            let step_offset = (lvl as f64) * (dist as f64) * pip_sz;
            let entry = if norm_side == "sell" {
                first_entry + step_offset
            } else {
                (first_entry - step_offset).max(pip_sz)
            };

            match self
                .place_limit_order(
                    sym,
                    norm_side,
                    cur_vol,
                    Some(entry),
                    sl_pips,
                    tp_pips,
                    digits,
                    ref_price,
                    &format!("TW_LIM_L{}", lvl),
                )
                .await
            {
                Ok(r) => tickets.extend(r.tickets),
                Err(e) => errors.push(format!("L{}: {}", lvl, e)),
            }
        }

        if tickets.is_empty() && !errors.is_empty() {
            return Err(anyhow!("Đặt lưới Limit thất bại: {}", errors.join("; ")));
        }

        let summary = if errors.is_empty() {
            format!(
                "Đã đặt lưới {} LIMIT {} tầng trên {} ({} lệnh chờ, bước {} pips, SL {} / TP {}).",
                norm_side.to_uppercase(),
                clamped_levels,
                sym,
                tickets.len(),
                dist,
                sl_pips.clamp(20, 1000),
                tp_pips.clamp(20, 1000),
            )
        } else {
            format!(
                "Đặt lưới {} LIMIT trên {}: thành công {} lệnh, lỗi: {}.",
                norm_side.to_uppercase(),
                sym,
                tickets.len(),
                errors.join("; ")
            )
        };

        Ok(TradeActionResult {
            ok: true,
            action: format!("GRID_LIMIT_{}", norm_side.to_uppercase()),
            symbol: sym.to_string(),
            tickets,
            message: summary,
        })
    }

    pub async fn close_single_position(
        &self,
        symbol: &str,
        position_ticket: &str,
    ) -> Result<TradeActionResult> {
        let sym = symbol.trim();
        let ticket = position_ticket.trim();
        if sym.is_empty() || ticket.is_empty() {
            return Err(anyhow!("Thiếu symbol hoặc ticket để đóng lệnh."));
        }
        let res = self
            .call_trade_tool(
                "trade_close_single_position",
                json!({
                    "symbol": sym,
                    "position_ticket": ticket,
                }),
            )
            .await?;
        let ok = res["ok"].as_bool().unwrap_or(false)
            || res["retcode"].as_i64() == Some(10009);
        if !ok {
            let msg = res["error"]
                .as_str()
                .or_else(|| res["comment"].as_str())
                .unwrap_or("MT5 từ chối đóng lệnh");
            return Err(anyhow!("{}", msg));
        }
        Ok(TradeActionResult {
            ok: true,
            action: "CLOSE_SINGLE".to_string(),
            symbol: sym.to_string(),
            tickets: vec![ticket.to_string()],
            message: format!("Đã đóng lệnh #{} ({}).", ticket, sym),
        })
    }

    pub async fn delete_pending_order(
        &self,
        symbol: &str,
        order_ticket: &str,
    ) -> Result<TradeActionResult> {
        let sym = symbol.trim();
        let ticket = order_ticket.trim();
        if sym.is_empty() || ticket.is_empty() {
            return Err(anyhow!("Thiếu symbol hoặc order_ticket để hủy lệnh chờ."));
        }
        let res = self
            .call_trade_tool(
                "trade_delete_order",
                json!({
                    "symbol": sym,
                    "order_ticket": ticket,
                }),
            )
            .await?;
        let ok = res["ok"].as_bool().unwrap_or(false)
            || res["retcode"].as_i64() == Some(10009);
        if !ok {
            let msg = res["error"]
                .as_str()
                .or_else(|| res["comment"].as_str())
                .unwrap_or("MT5 từ chối hủy lệnh chờ");
            return Err(anyhow!("{}", msg));
        }
        Ok(TradeActionResult {
            ok: true,
            action: "DELETE_PENDING".to_string(),
            symbol: sym.to_string(),
            tickets: vec![ticket.to_string()],
            message: format!("Đã hủy lệnh chờ #{} ({}).", ticket, sym),
        })
    }

    /// Closes all open positions AND deletes all pending orders on `symbol`.
    pub async fn close_symbol_grid(&self, symbol: &str) -> Result<TradeActionResult> {
        let sym = symbol.trim();
        if sym.is_empty() {
            return Err(anyhow!("Thiếu symbol để đóng lưới."));
        }
        let pos_json = self.get_open_positions().await?;
        let (positions, orders) = parse_positions_and_orders(&pos_json, sym, false);

        let mut closed: Vec<String> = Vec::new();
        let mut errors: Vec<String> = Vec::new();

        for p in positions {
            match self.close_single_position(&p.symbol, &p.ticket).await {
                Ok(_) => closed.push(p.ticket),
                Err(e) => errors.push(format!("pos #{}: {}", p.ticket, e)),
            }
        }
        for o in orders {
            match self.delete_pending_order(&o.symbol, &o.ticket).await {
                Ok(_) => closed.push(o.ticket),
                Err(e) => errors.push(format!("ord #{}: {}", o.ticket, e)),
            }
        }

        if !errors.is_empty() && closed.is_empty() {
            return Err(anyhow!("Đóng lưới thất bại: {}", errors.join("; ")));
        }

        let message = if closed.is_empty() && errors.is_empty() {
            format!("Không có lệnh mở hoặc lệnh chờ nào trên {}.", sym)
        } else if errors.is_empty() {
            format!("Đã đóng toàn bộ lưới trên {} ({} lệnh).", sym, closed.len())
        } else {
            format!(
                "Đã đóng {} lệnh trên {}, lỗi: {}.",
                closed.len(),
                sym,
                errors.join("; ")
            )
        };

        Ok(TradeActionResult {
            ok: true,
            action: "CLOSE_GRID".to_string(),
            symbol: sym.to_string(),
            tickets: closed,
            message,
        })
    }

    async fn send_tool_call(&self, sid: &str, tool_name: &str, arguments: &Value) -> Result<Value> {
        let body = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": tool_name,
                "arguments": arguments
            }
        });

        let resp = self
            .http
            .post(&self.url)
            .header("Authorization", self.auth_header())
            .header("Accept", "application/json, text/event-stream")
            .header("Mcp-Session-Id", sid)
            .json(&body)
            .send()
            .await
            .with_context(|| format!("MCP call failed for '{}'", tool_name))?;

        if !resp.status().is_success() {
            return Err(anyhow!(
                "MCP tool '{}' returned HTTP {}",
                tool_name,
                resp.status()
            ));
        }

        resp.json::<Value>()
            .await
            .with_context(|| format!("Invalid JSON-RPC envelope from '{}'", tool_name))
    }

    fn extract_tool_json(&self, envelope: &Value, tool_name: &str) -> Result<Value> {
        if let Some(err) = envelope.get("error") {
            return Err(anyhow!(
                "MCP error in '{}': {}",
                tool_name,
                err["message"].as_str().unwrap_or("unknown error")
            ));
        }

        let text = envelope["result"]["content"][0]["text"]
            .as_str()
            .ok_or_else(|| anyhow!("Empty content from MCP tool '{}'", tool_name))?;

        serde_json::from_str::<Value>(text)
            .with_context(|| format!("Invalid inner JSON from MCP tool '{}'", tool_name))
    }

    pub async fn get_terminal_info(&self) -> Result<Value> {
        self.call_tool("get_terminal_info", json!({})).await
    }

    pub async fn get_account_info(&self) -> Result<Value> {
        self.call_tool("get_trading_account_info", json!({})).await
    }

    pub async fn get_open_positions(&self) -> Result<Value> {
        self.call_tool("get_trading_open_positions", json!({})).await
    }

    pub async fn list_open_charts(&self) -> Result<Value> {
        self.call_tool("list_open_charts", json!({})).await
    }

    /// Fetches up to `max_bars` compact OHLC tuples `[epoch_sec, open, high, low, close]`
    /// directly via the whitelisted `get_chart_history` MCP tool.
    pub async fn get_compact_candles(
        &self,
        symbol: &str,
        period: &str,
        hours_back: i64,
        max_bars: usize,
    ) -> Result<Vec<CompactCandle>> {
        let now = chrono::Utc::now();
        let from = now - chrono::Duration::hours(hours_back);
        let raw = self
            .call_tool(
                "get_chart_history",
                json!({
                    "symbol": symbol,
                    "period": period,
                    "datetime_from": from.format("%Y-%m-%dT%H:%M:%S").to_string(),
                    "datetime_to": now.format("%Y-%m-%dT%H:%M:%S").to_string()
                }),
            )
            .await?;

        let arr = raw["history"].as_array().cloned().unwrap_or_default();
        let start = arr.len().saturating_sub(max_bars);
        let mut out = Vec::with_capacity(arr.len() - start);
        for bar in &arr[start..] {
            let ts = bar["time"]
                .as_str()
                .and_then(|s| chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").ok())
                .map(|dt| dt.and_utc().timestamp())
                .unwrap_or(0);
            let o = bar["open"].as_f64().unwrap_or(0.0);
            let h = bar["high"].as_f64().unwrap_or(0.0);
            let l = bar["low"].as_f64().unwrap_or(0.0);
            let c = bar["close"].as_f64().unwrap_or(0.0);
            if ts > 0 && c > 0.0 {
                out.push((ts, o, h, l, c));
            }
        }
        Ok(out)
    }

    /// Fetches recent MT5 News tab headlines via the whitelisted `get_news_list` MCP tool.
    pub async fn get_news_subjects(
        &self,
        hours_back: i64,
        max_items: usize,
    ) -> Result<Vec<NewsHeadline>> {
        let now = chrono::Utc::now();
        let from = now - chrono::Duration::hours(hours_back);
        let raw = self
            .call_tool(
                "get_news_list",
                json!({
                    "datetime_from": from.format("%Y-%m-%dT%H:%M:%S").to_string(),
                    "datetime_to": now.format("%Y-%m-%dT%H:%M:%S").to_string()
                }),
            )
            .await?;

        Ok(parse_news_headlines(&raw, max_items))
    }

    /// Fetches current-week (Monday–Sunday UTC) economic calendar values from MT5 MCP
    /// and enriches event metadata via `economic_calendar_get_event_by_id`.
    /// Returns only Medium and High importance events (sorted chronologically).
    pub async fn get_current_week_calendar(&self, max_items: usize) -> Result<Vec<CalendarItem>> {
        use chrono::{Datelike, Duration, NaiveTime, Utc};

        let now = Utc::now();
        let days_from_monday = now.weekday().num_days_from_monday() as i64;
        let week_start = (now - Duration::days(days_from_monday))
            .date_naive()
            .and_time(NaiveTime::from_hms_opt(0, 0, 0).unwrap());
        let week_end = (week_start + Duration::days(6))
            .date()
            .and_time(NaiveTime::from_hms_opt(23, 59, 59).unwrap());

        let raw = self
            .call_tool(
                "economic_calendar_list_values",
                json!({
                    "datetime_from": week_start.format("%Y-%m-%dT%H:%M:%S").to_string(),
                    "datetime_to": week_end.format("%Y-%m-%dT%H:%M:%S").to_string()
                }),
            )
            .await?;

        let values = raw["values"].as_array().cloned().unwrap_or_default();
        let mut event_cache: std::collections::HashMap<String, (String, String, String)> =
            std::collections::HashMap::new();
        let mut items: Vec<CalendarItem> = Vec::new();
        let mut lookups = 0usize;

        for val in values {
            let id = val["id"].as_str().unwrap_or("").to_string();
            let event_id = val["event_id"].as_str().unwrap_or("").to_string();
            let time = val["time"].as_str().unwrap_or("").to_string();
            if event_id.is_empty() || time.is_empty() {
                continue;
            }

            let meta = if let Some(cached) = event_cache.get(&event_id) {
                cached.clone()
            } else {
                if lookups >= 250 {
                    continue;
                }
                lookups += 1;
                let ev_raw = match self
                    .call_tool(
                        "economic_calendar_get_event_by_id",
                        json!({ "event_id": event_id }),
                    )
                    .await
                {
                    Ok(v) => v,
                    Err(_) => continue,
                };
                let ev = &ev_raw["event"];
                let name = ev["name"].as_str().unwrap_or("").trim().to_string();
                let importance = ev["importance"].as_str().unwrap_or("").trim().to_string();
                let country_id = ev["country_id"].as_str().unwrap_or("").trim().to_string();
                let tuple = (name, importance, country_id);
                event_cache.insert(event_id.clone(), tuple.clone());
                tuple
            };

            if meta.0.is_empty() {
                continue;
            }

            items.push(CalendarItem {
                id,
                event_id,
                time,
                name: meta.0,
                importance: meta.1,
                country_id: meta.2,
                actual: val["actual_value"].as_f64(),
                forecast: val["forecast_value"].as_f64(),
                prev: val["prev_value"].as_f64(),
            });
        }

        Ok(filter_and_sort_calendar_items(items, max_items))
    }

    /// Combines account info, open positions, and open charts into a USD-normalized snapshot,
    /// plus parsed open positions & pending orders for the active symbol.
    pub async fn fetch_snapshot_with_orders(
        &self,
        fallback_symbol: &str,
        daily_goal_cents: i32,
    ) -> Result<(
        Mt5AccountSnapshot,
        bool,
        bool,
        Vec<OpenPosition>,
        Vec<PendingOrder>,
    )> {
        let acct_json = self.get_account_info().await?;
        let pos_json = self
            .get_open_positions()
            .await
            .unwrap_or_else(|_| json!({"positions": [], "orders": []}));
        let charts_json = self
            .list_open_charts()
            .await
            .unwrap_or_else(|_| json!({"charts": []}));

        let target_symbol =
            detect_ea_symbol(&charts_json).unwrap_or_else(|| fallback_symbol.to_string());

        let (snapshot, ea_attached, overlay_attached) = build_snapshot_from_mcp(
            &acct_json,
            &pos_json,
            &charts_json,
            &target_symbol,
            daily_goal_cents,
        );
        let is_cent = snapshot.is_cent.unwrap_or(false);
        let (positions, orders) =
            parse_positions_and_orders(&pos_json, &snapshot.symbol, is_cent);
        Ok((snapshot, ea_attached, overlay_attached, positions, orders))
    }

/// Combines account info, open positions, and open charts into a USD-normalized snapshot.
    /// Automatically follows whichever chart currently has `TradeWire_EA` attached (hot-swap!).
    pub async fn fetch_snapshot(
        &self,
        fallback_symbol: &str,
        daily_goal_cents: i32,
    ) -> Result<(Mt5AccountSnapshot, bool, bool)> {
        let acct_json = self.get_account_info().await?;
        let pos_json = self.get_open_positions().await.unwrap_or_else(|_| json!({"positions": []}));
        let charts_json = self.list_open_charts().await.unwrap_or_else(|_| json!({"charts": []}));

        let target_symbol = detect_ea_symbol(&charts_json).unwrap_or_else(|| fallback_symbol.to_string());

        Ok(build_snapshot_from_mcp(
            &acct_json,
            &pos_json,
            &charts_json,
            &target_symbol,
            daily_goal_cents,
        ))
    }

    pub async fn test_connection(&self, target_symbol: &str) -> McpTestResult {
        let start = Instant::now();
        let term = match self.get_terminal_info().await {
            Ok(v) => v,
            Err(e) => {
                return McpTestResult {
                    ok: false,
                    latency_ms: start.elapsed().as_millis() as u64,
                    server: None,
                    login: None,
                    connection_state: None,
                    ea_chart: None,
                    target_chart_has_ea: false,
                    message: e.to_string(),
                };
            }
        };

        let conn_state = term["terminal"]["connection"]["state"]
            .as_str()
            .map(|s| s.to_string());
        let server = term["terminal"]["connection"]["server"]
            .as_str()
            .map(|s| s.to_string());

        let login = self
            .get_account_info()
            .await
            .ok()
            .and_then(|v| v["account"]["login"].as_str().map(|s| s.to_string()));

        let charts = self
            .list_open_charts()
            .await
            .ok()
            .map(|v| parse_charts(&v))
            .unwrap_or_default();

        let ea_chart = charts
            .iter()
            .find(|c| {
                c.expert_name
                    .as_deref()
                    .is_some_and(|n| n.contains("TradeWire_EA"))
            })
            .map(|c| format!("{},{}", c.symbol, c.period));

        let target_chart_has_ea = charts.iter().any(|c| {
            symbol_matches(&c.symbol, target_symbol)
                && c.expert_name
                    .as_deref()
                    .is_some_and(|n| n.contains("TradeWire_EA"))
        });

        let msg = match (&ea_chart, target_chart_has_ea) {
            (Some(_), true) => format!(
                "Kết nối MCP OK ({}) — EA đang gắn đúng chart {}.",
                server.as_deref().unwrap_or("MT5"),
                target_symbol
            ),
            (Some(other), false) => format!(
                "Kết nối MCP OK ({}) — Lưu ý: EA đang ở {}, chưa gắn {}.",
                server.as_deref().unwrap_or("MT5"),
                other,
                target_symbol
            ),
            (None, _) => format!(
                "Kết nối MCP OK ({}) — Chưa phát hiện TradeWire_EA trên chart.",
                server.as_deref().unwrap_or("MT5")
            ),
        };

        McpTestResult {
            ok: true,
            latency_ms: start.elapsed().as_millis() as u64,
            server,
            login,
            connection_state: conn_state,
            ea_chart,
            target_chart_has_ea,
            message: msg,
        }
    }
}

pub fn parse_news_headlines(raw: &Value, max_items: usize) -> Vec<NewsHeadline> {
    raw["news"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let subject = item["subject"].as_str().unwrap_or("").trim().to_string();
                    if subject.is_empty() {
                        return None;
                    }
                    Some(NewsHeadline {
                        id: item["id"].as_str().unwrap_or("").to_string(),
                        datetime: item["datetime"].as_str().unwrap_or("").to_string(),
                        subject,
                        category: item["category"].as_str().unwrap_or("").trim().to_string(),
                    })
                })
                .take(max_items)
                .collect()
        })
        .unwrap_or_default()
}

pub fn filter_and_sort_calendar_items(
    items: Vec<CalendarItem>,
    max_items: usize,
) -> Vec<CalendarItem> {
    let mut filtered: Vec<CalendarItem> = items
        .into_iter()
        .filter(|it| {
            let imp = it.importance.to_lowercase();
            imp.contains("high") || imp.contains("medium") || imp.contains("moderate")
        })
        .collect();

    filtered.sort_by(|a, b| a.time.cmp(&b.time));
    filtered.truncate(max_items);
    filtered
}

fn json_ticket(v: &Value) -> String {
    v.as_str()
        .map(|s| s.trim().to_string())
        .or_else(|| v.as_u64().map(|n| n.to_string()))
        .or_else(|| v.as_i64().map(|n| n.to_string()))
        .unwrap_or_default()
}

fn extract_ticket_from_trade_response(res: &Value) -> Option<String> {
    for candidate in [
        &res["order"],
        &res["position"],
        &res["deal"],
        &res["ticket"],
        &res["order_ticket"],
        &res["position_ticket"],
        &res["result"]["order"],
        &res["result"]["position"],
        &res["result"]["deal"],
    ] {
        let t = json_ticket(candidate);
        if !t.is_empty() && t != "0" {
            return Some(t);
        }
    }
    None
}

pub fn parse_positions_and_orders(
    pos_json: &Value,
    target_symbol: &str,
    is_cent: bool,
) -> (Vec<OpenPosition>, Vec<PendingOrder>) {
    let div = if is_cent { 100.0 } else { 1.0 };
    let positions = pos_json["positions"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|p| {
                    let sym = p["symbol"].as_str().unwrap_or("");
                    if !symbol_matches(sym, target_symbol) {
                        return None;
                    }
                    let ticket = json_ticket(&p["position_id"]);
                    let ticket = if !ticket.is_empty() {
                        ticket
                    } else {
                        json_ticket(&p["ticket"])
                    };
                    if ticket.is_empty() {
                        return None;
                    }
                    Some(OpenPosition {
                        ticket,
                        symbol: sym.to_string(),
                        side: p["action"].as_str().unwrap_or("buy").to_uppercase(),
                        volume: p["volume"].as_f64().unwrap_or(0.0),
                        price_open: p["price_open"].as_f64().unwrap_or(0.0),
                        price_last: p["price_last"].as_f64().unwrap_or(0.0),
                        sl: p["stop_loss"]
                            .as_f64()
                            .or_else(|| p["sl"].as_f64())
                            .filter(|v| *v > 0.0),
                        tp: p["take_profit"]
                            .as_f64()
                            .or_else(|| p["tp"].as_f64())
                            .filter(|v| *v > 0.0),
                        profit_usd: p["profit"].as_f64().unwrap_or(0.0) / div,
                        comment: p["comment"].as_str().unwrap_or("").to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let orders = pos_json["orders"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|o| {
                    let sym = o["symbol"].as_str().unwrap_or("");
                    if !symbol_matches(sym, target_symbol) {
                        return None;
                    }
                    let ticket = json_ticket(&o["order_id"]);
                    let ticket = if !ticket.is_empty() {
                        ticket
                    } else {
                        json_ticket(&o["ticket"])
                    };
                    if ticket.is_empty() {
                        return None;
                    }
                    let order_type = o["type"]
                        .as_str()
                        .or_else(|| o["action"].as_str())
                        .unwrap_or("pending")
                        .to_string();
                    let vol = o["volume_current"]
                        .as_f64()
                        .or_else(|| o["volume"].as_f64())
                        .or_else(|| o["volume_initial"].as_f64())
                        .unwrap_or(0.0);
                    let price_open = o["price_order"]
                        .as_f64()
                        .or_else(|| o["price"].as_f64())
                        .or_else(|| o["price_open"].as_f64())
                        .unwrap_or(0.0);
                    let sl = o["stop_loss"]
                        .as_f64()
                        .or_else(|| o["sl"].as_f64())
                        .or_else(|| o["price_sl"].as_f64())
                        .filter(|v| *v > 0.0);
                    let tp = o["take_profit"]
                        .as_f64()
                        .or_else(|| o["tp"].as_f64())
                        .or_else(|| o["price_tp"].as_f64())
                        .filter(|v| *v > 0.0);
                    Some(PendingOrder {
                        ticket,
                        symbol: sym.to_string(),
                        order_type,
                        volume: vol,
                        price_open,
                        sl,
                        tp,
                        comment: o["comment"].as_str().unwrap_or("").to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    (positions, orders)
}

/// Returns the exact broker symbol of the chart that currently has `TradeWire_EA` attached.
/// Preserves lowercase broker suffixes (e.g. `BTCUSDc`, `XAUUSDc`).
pub fn detect_ea_symbol(charts_json: &Value) -> Option<String> {
    parse_charts(charts_json)
        .into_iter()
        .find(|c| {
            c.expert_name
                .as_deref()
                .is_some_and(|n| n.contains("TradeWire_EA"))
        })
        .map(|c| c.symbol)
        .filter(|s| !s.trim().is_empty())
}

pub fn symbol_matches(actual: &str, target: &str) -> bool {
    let a = actual.trim();
    let t = target.trim();
    if a == t {
        return true;
    }
    // Match Exness broker suffix variants (e.g. XAUUSD vs XAUUSDc) without altering stored casing.
    let au = a.to_uppercase();
    let tu = t.to_uppercase();
    if tu == "XAUUSD" || tu == "XAU" || tu == "GOLD" {
        return au.starts_with("XAU") || au.starts_with("GOLD");
    }
    if tu.starts_with("BTC") {
        return au.starts_with("BTC");
    }
    au == tu
}

pub fn parse_charts(charts_json: &Value) -> Vec<McpChartSummary> {
    charts_json["charts"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .map(|c| {
                    let expert_name = c["expert"]["name"].as_str().map(|s| s.to_string());
                    let has_overlay = c["indicators"]
                        .as_array()
                        .is_some_and(|inds| {
                            inds.iter().any(|i| {
                                i["short_name"]
                                    .as_str()
                                    .is_some_and(|s| s.contains("TradeWire_Overlay"))
                                    || i["path"]
                                        .as_str()
                                        .is_some_and(|s| s.contains("TradeWire_Overlay"))
                            })
                        });
                    McpChartSummary {
                        chart_id: c["chart_id"].as_str().unwrap_or("").to_string(),
                        symbol: c["symbol"].as_str().unwrap_or("").to_string(),
                        period: c["period"].as_str().unwrap_or("").to_string(),
                        digits: c["digits"].as_i64().map(|d| d as i32),
                        expert_name,
                        has_overlay,
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Pure builder converting raw MT5 MCP JSON responses into a USD-normalized snapshot.
/// Returns `(snapshot, ea_attached, overlay_attached)`.
pub fn build_snapshot_from_mcp(
    acct_json: &Value,
    pos_json: &Value,
    charts_json: &Value,
    target_symbol: &str,
    daily_goal_cents: i32,
) -> (Mt5AccountSnapshot, bool, bool) {
    let acc = &acct_json["account"];
    let conn_state = acct_json["terminal"]["connection"]["state"]
        .as_str()
        .unwrap_or("");
    let connected = conn_state.eq_ignore_ascii_case("synchronized");

    let login = acc["login"].as_str().unwrap_or("").to_string();
    let currency = acc["currency"].as_str().map(|s| s.to_string());
    let balance = acc["balance"].as_f64().unwrap_or(0.0);
    let equity = acc["equity"].as_f64().unwrap_or(0.0);
    let profit = acc["profit"].as_f64().unwrap_or(0.0);

    let charts = parse_charts(charts_json);
    let target_chart = charts.iter().find(|c| symbol_matches(&c.symbol, target_symbol));
    let ea_attached = charts.iter().any(|c| {
        c.expert_name
            .as_deref()
            .is_some_and(|n| n.contains("TradeWire_EA"))
    });
    let overlay_attached = charts.iter().any(|c| c.has_overlay);

    let mut resolved_symbol = target_chart
        .map(|c| c.symbol.clone())
        .unwrap_or_else(|| target_symbol.trim().to_string());
    let target_digits = target_chart.and_then(|c| c.digits);

    let mut open_lots = 0.0;
    let mut buy_lots = 0.0;
    let mut buy_wprice = 0.0;
    let mut sell_lots = 0.0;
    let mut sell_wprice = 0.0;
    let mut weighted_pips = 0.0;
    let mut sym_floating_raw = 0.0;
    let mut last_price = 0.0;

    if let Some(positions) = pos_json["positions"].as_array() {
        for p in positions {
            let sym = p["symbol"].as_str().unwrap_or("");
            if !symbol_matches(sym, target_symbol) {
                continue;
            }
            // Preserve exact broker symbol casing (e.g. XAUUSDc).
            resolved_symbol = sym.to_string();

            let vol = p["volume"].as_f64().unwrap_or(0.0);
            let open_p = p["price_open"].as_f64().unwrap_or(0.0);
            let last_p = p["price_last"].as_f64().unwrap_or(open_p);
            let pos_profit = p["profit"].as_f64().unwrap_or(0.0);
            let action = p["action"].as_str().unwrap_or("").to_lowercase();
            let pip_sz = pip_size_for_symbol(sym, target_digits);

            sym_floating_raw += pos_profit;
            if last_p > 0.0 {
                last_price = last_p;
            }
            open_lots += vol;
            if action == "buy" {
                buy_lots += vol;
                buy_wprice += open_p * vol;
                if pip_sz > 0.0 {
                    weighted_pips += ((last_p - open_p) / pip_sz) * vol;
                }
            } else if action == "sell" {
                sell_lots += vol;
                sell_wprice += open_p * vol;
                if pip_sz > 0.0 {
                    weighted_pips += ((open_p - last_p) / pip_sz) * vol;
                }
            }
        }
    }

    let avg_buy = (buy_lots > 0.0).then(|| buy_wprice / buy_lots);
    let avg_sell = (sell_lots > 0.0).then(|| sell_wprice / sell_lots);
    let floating_pips = if open_lots > 0.0 {
        (weighted_pips / open_lots).round() as i32
    } else {
        0
    };

    let _ = equity; // Account-level equity ignored; scope strictly to EA symbol.
    let _ = profit;
    let symbol_equity = balance + sym_floating_raw;

    let mut snapshot = Mt5AccountSnapshot {
        connected,
        login,
        symbol: resolved_symbol,
        bid: last_price,
        ask: last_price,
        digits: target_digits,
        currency,
        is_cent: None,
        units_normalized: None, // MCP returns raw account currency (e.g. USC); normalize once below.
        equity: symbol_equity,
        balance,
        floating_usd: sym_floating_raw,
        floating_pips,
        open_lots,
        avg_buy,
        avg_sell,
        btc_open: false,
        xau_available_equity: 0.0,
        daily_pnl_cents: 0,
        daily_goal_cents,
        overlay_attached,
        last_sync_ms: 1000,
    };

    normalize_snapshot_to_usd(&mut snapshot);
    // Compute daily_pnl_cents strictly from the target symbol's USD floating PnL
    // (1 USD = 100 cents), never including BTC or any other symbol.
    snapshot.daily_pnl_cents = (snapshot.floating_usd * 100.0).round() as i32;
    (snapshot, ea_attached, overlay_attached)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_permits_only_8_core_read_only_tools() {
        assert_eq!(ALLOWED_TOOLS.len(), 8);
        assert!(is_tool_allowed("get_trading_account_info"));
        assert!(is_tool_allowed("get_trading_open_positions"));
        assert!(is_tool_allowed("list_open_charts"));
        assert!(is_tool_allowed("get_chart_history"));
        assert!(is_tool_allowed("economic_calendar_list_values"));
        assert!(is_tool_allowed("economic_calendar_get_event_by_id"));
        assert!(is_tool_allowed("get_news_list"));
        assert!(is_tool_allowed("get_terminal_info"));

        assert!(!is_tool_allowed("trade_send_market_order"));
        assert!(!is_tool_allowed("trade_close_single_position"));
        assert!(!is_tool_allowed("write_file"));
        assert!(!is_tool_allowed("delete_file"));
        assert!(!is_tool_allowed("tester_run_backtest"));
    }

    #[test]
    fn parses_news_headlines_and_trims_empty_subjects() {
        let raw = json!({
            "ok": true,
            "news": [
                { "id": "1", "datetime": "2026-12-27T10:15:00", "subject": "  Gold hits record high  ", "category": "FXStreet" },
                { "id": "2", "datetime": "2026-12-27T09:00:00", "subject": "   ", "category": "Empty" },
                { "id": "3", "datetime": "2026-12-26T22:00:00", "subject": "Fed signals steady rates", "category": "Reuters" }
            ]
        });

        let parsed = parse_news_headlines(&raw, 10);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].subject, "Gold hits record high");
        assert_eq!(parsed[1].id, "3");
    }

    #[test]
    fn filters_and_sorts_calendar_items_for_medium_and_high_only() {
        let items = vec![
            CalendarItem {
                id: "1".into(),
                event_id: "e1".into(),
                time: "2026-12-27T01:30:00".into(),
                name: "China Industrial Profit".into(),
                importance: "Low importance".into(),
                country_id: "156".into(),
                actual: Some(14.8),
                forecast: None,
                prev: Some(16.0),
            },
            CalendarItem {
                id: "4".into(),
                event_id: "e4".into(),
                time: "2026-12-28T13:00:00".into(),
                name: "US Minor Index".into(),
                importance: "Low importance".into(),
                country_id: "840".into(),
                actual: None,
                forecast: None,
                prev: None,
            },
            CalendarItem {
                id: "2".into(),
                event_id: "e2".into(),
                time: "2026-12-29T13:30:00".into(),
                name: "Goods Trade Balance".into(),
                importance: "Medium importance".into(),
                country_id: "840".into(),
                actual: None,
                forecast: Some(-90.0),
                prev: Some(-88.0),
            },
            CalendarItem {
                id: "3".into(),
                event_id: "e3".into(),
                time: "2026-12-31T13:30:00".into(),
                name: "Initial Jobless Claims".into(),
                importance: "High importance".into(),
                country_id: "840".into(),
                actual: None,
                forecast: Some(220.0),
                prev: Some(218.0),
            },
        ];

        let out = filter_and_sort_calendar_items(items, 60);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].id, "2");
        assert_eq!(out[1].id, "3");
    }

    #[test]
    fn builds_normalized_usd_snapshot_from_real_exness_cent_mcp_payload() {
        let acct = json!({
            "account": {
                "server": "Exness-MT5Real25",
                "login": "184185280",
                "currency": "USC",
                "balance": 8489.19,
                "equity": 12838.36,
                "profit": 4349.17
            },
            "terminal": {
                "connection": { "state": "synchronized" }
            }
        });

        let pos = json!({
            "positions": [
                { "symbol": "BTCUSDc", "action": "buy", "volume": 0.5, "price_open": 44785.99, "price_last": 48937.81, "profit": 2075.91 },
                { "symbol": "XAUUSDc", "action": "buy", "volume": 0.02, "price_open": 3653.173, "price_last": 3636.884, "profit": -32.50 },
                { "symbol": "XAUUSDc", "action": "buy", "volume": 0.03, "price_open": 3645.324, "price_last": 3636.884, "profit": -25.30 },
                { "symbol": "XAUUSDc", "action": "buy", "volume": 0.04, "price_open": 3633.319, "price_last": 3636.884, "profit": 14.20 }
            ]
        });

        let charts = json!({
            "charts": [
                {
                    "chart_id": "136185897373625",
                    "symbol": "BTCUSDc",
                    "period": "H1",
                    "digits": 2,
                    "expert": { "name": "TradeWire_EA" },
                    "indicators": [{ "short_name": "TradeWire_Overlay" }]
                },
                {
                    "chart_id": "136185920822944",
                    "symbol": "XAUUSDc",
                    "period": "H1",
                    "digits": 3,
                    "indicators": []
                }
            ]
        });

        let (snap, ea_attached, overlay_attached) =
            build_snapshot_from_mcp(&acct, &pos, &charts, "XAUUSD", 200);

        assert!(snap.connected);
        assert!(ea_attached);
        assert!(overlay_attached);
        assert!(!snap.btc_open);
        assert_eq!(snap.symbol, "XAUUSDc"); // preserves lowercase broker suffix
        assert_eq!(snap.digits, Some(3));
        assert_eq!(snap.is_cent, Some(true));
        assert_eq!(snap.units_normalized, Some(true));
        // Only XAUUSDc floating (-32.50 - 25.30 + 14.20 = -43.60 USC = -$0.436 USD => -44c)
        assert!((snap.balance - 84.8919).abs() < 1e-4);
        assert!((snap.floating_usd - (-0.436)).abs() < 1e-4);
        assert!((snap.equity - (84.8919 - 0.436)).abs() < 1e-4);
        assert_eq!(snap.daily_pnl_cents, -44);
        assert!(!symbol_matches("BTCUSDc", "XAUUSD"));
        assert!(symbol_matches("XAUUSDc", "XAUUSD"));
        assert!((snap.open_lots - 0.09).abs() < 1e-6);
        assert!(snap.avg_buy.unwrap() > 3641.0 && snap.avg_buy.unwrap() < 3642.0);
        // Exness Gold: $1.00 = 10 pips (pip_size = 0.10), avg_buy ~3641.73 -> last 3636.884 => ~-48 pips
        assert_eq!(snap.floating_pips, -48);
        assert!(symbol_matches("BTCUSDc", "BTCUSD"));
        assert_eq!(detect_ea_symbol(&charts), Some("BTCUSDc".to_string()));
    }

    #[test]
    fn hot_swap_to_btcusdc_filters_positions_equity_and_daily_pnl_to_btc() {
        let acct = json!({
            "account": { "login": "184185280", "currency": "USC", "balance": 8489.19, "equity": 12838.36, "profit": 4349.17 },
            "terminal": { "connection": { "state": "synchronized" } }
        });
        let pos = json!({
            "positions": [
                { "symbol": "BTCUSDc", "action": "buy", "volume": 0.5, "price_open": 44785.99, "price_last": 48937.81, "profit": 2075.91 },
                { "symbol": "BTCUSDc", "action": "buy", "volume": 0.3, "price_open": 41214.94, "price_last": 48937.81, "profit": 2316.86 },
                { "symbol": "XAUUSDc", "action": "buy", "volume": 0.02, "price_open": 3653.173, "price_last": 3636.884, "profit": -32.50 }
            ]
        });
        let charts = json!({
            "charts": [
                { "chart_id": "1", "symbol": "BTCUSDc", "period": "H1", "digits": 2, "expert": { "name": "TradeWire_EA" }, "indicators": [{ "short_name": "TradeWire_Overlay" }] },
                { "chart_id": "2", "symbol": "XAUUSDc", "period": "H1", "digits": 3, "indicators": [] }
            ]
        });

        let ea_sym = detect_ea_symbol(&charts).unwrap();
        let (snap, ea_attached, _) = build_snapshot_from_mcp(&acct, &pos, &charts, &ea_sym, 200);
        assert!(ea_attached);
        assert_eq!(snap.symbol, "BTCUSDc");
        assert_eq!(snap.digits, Some(2));
        assert!((snap.open_lots - 0.8).abs() < 1e-6);
        // BTC floating: 2075.91 + 2316.86 = 4392.77 USC = $43.9277 USD -> 4393c
        assert!((snap.floating_usd - 43.9277).abs() < 1e-4);
        assert_eq!(snap.daily_pnl_cents, 4393);
    }

    #[test]
    fn trade_allowlist_permits_only_4_explicit_trade_tools() {
        assert_eq!(TRADE_TOOLS.len(), 4);
        assert!(is_trade_tool_allowed("trade_send_market_order"));
        assert!(is_trade_tool_allowed("trade_send_pending_order"));
        assert!(is_trade_tool_allowed("trade_close_single_position"));
        assert!(is_trade_tool_allowed("trade_delete_order"));
        assert!(!is_trade_tool_allowed("write_file"));
        assert!(!is_trade_tool_allowed("tester_run_backtest"));
    }

    #[tokio::test]
    #[ignore = "Live MT5 Demo account E2E trade test (strictly guarded to account.type == demo)"]
    async fn live_demo_single_and_grid_trade_e2e() {
        let local_app_data = std::env::var("LOCALAPPDATA").expect("LOCALAPPDATA missing");
        let db_path = std::path::PathBuf::from(local_app_data)
            .join("com.tradewire.cockpit")
            .join("tradewire.db");
        let conn = rusqlite::Connection::open(&db_path).expect("open tradewire.db");
        let raw_json: String = conn
            .query_row(
                "SELECT value_json FROM app_settings WHERE key = 'default'",
                [],
                |r| r.get(0),
            )
            .expect("load app_settings");
        let cfg: serde_json::Value = serde_json::from_str(&raw_json).expect("parse settings");
        let url = cfg["mcp_terminal_url"]
            .as_str()
            .unwrap_or("http://127.0.0.1:22346/mcp");
        let token = cfg["mcp_auth_token"]
            .as_str()
            .expect("mcp_auth_token missing");

        let client = Mt5McpClient::new(url, token).expect("build MCP client");

        // HARD SAFETY GUARD: refuse to run unless MT5 is logged into a DEMO account.
        let acct = client.get_account_info().await.expect("get_account_info");
        let acc_type = acct["account"]["type"].as_str().unwrap_or("");
        let login = acct["account"]["login"].as_str().unwrap_or("");
        assert_eq!(
            acc_type.to_lowercase(),
            "demo",
            "REFUSING TO TRADE: account {} is '{}' (not demo)",
            login,
            acc_type
        );

        let charts = client.list_open_charts().await.expect("list_open_charts");
        let symbol = detect_ea_symbol(&charts).unwrap_or_else(|| "XAUUSDm".to_string());
        println!("DEMO_E2E: login={} symbol={}", login, symbol);

        // Clean any pre-existing test orders on symbol first.
        let _ = client.close_symbol_grid(&symbol).await;

        let bars = client
            .get_compact_candles(&symbol, "M1", 4, 5)
            .await
            .expect("get M1 candles");
        let ref_price = bars.last().expect("at least 1 M1 bar").4;
        let (snap0, _, _, _, _) = client
            .fetch_snapshot_with_orders(&symbol, 200)
            .await
            .expect("initial snapshot");

        // 1. Place single BUY LIMIT 0.01 lot WITH SL (100 pips) & TP (50 pips) — NO market order!
        let single = client
            .place_limit_order(
                &symbol,
                "buy",
                0.01,
                None,
                100,
                50,
                snap0.digits,
                ref_price,
                "TW_DEMO_LIM",
            )
            .await
            .expect("place_limit_order failed");
        println!("SINGLE_LIMIT_OPEN: {:?}", single);
        assert!(single.ok);

        let (_, _, _, pos1, ord1) = client
            .fetch_snapshot_with_orders(&symbol, 200)
            .await
            .expect("fetch after single limit");
        println!(
            "AFTER_SINGLE_LIMIT: pos={} ord={} ({:?})",
            pos1.len(),
            ord1.len(),
            ord1.iter()
                .map(|o| (&o.ticket, &o.order_type, o.price_open, o.sl, o.tp))
                .collect::<Vec<_>>()
        );
        assert_eq!(pos1.len(), 0, "Expected 0 market positions (limit-only architecture)");
        assert_eq!(ord1.len(), 1, "Expected 1 pending BUY LIMIT order");
        let o0 = &ord1[0];
        assert!(o0.price_open > 0.0 && o0.price_open < ref_price, "BUY LIMIT must be below live price");
        assert!(o0.sl.is_some_and(|s| s > 0.0 && s < o0.price_open), "BUY LIMIT must have SL < entry");
        assert!(o0.tp.is_some_and(|t| t > o0.price_open), "BUY LIMIT must have TP > entry");

        // 2. Delete single pending limit order
        let del_one = client
            .delete_pending_order(&symbol, &o0.ticket)
            .await
            .expect("delete_pending_order failed");
        println!("SINGLE_LIMIT_DELETE: {:?}", del_one);
        assert!(del_one.ok);

        let (_, _, _, _, ord2) = client
            .fetch_snapshot_with_orders(&symbol, 200)
            .await
            .expect("fetch after single delete");
        assert_eq!(ord2.len(), 0, "Expected 0 pending orders after delete");

        // 3. Place 3-level BUY LIMIT Grid (ALL 3 pending limit orders with SL 100 / TP 50 pips, 50 pips step)
        let grid = client
            .place_grid_orders(
                &symbol,
                "buy",
                0.01,
                1.3,
                3,
                50,
                100,
                50,
                snap0.digits,
                ref_price,
                None,
            )
            .await
            .expect("place_grid_orders failed");
        println!("GRID_LIMIT_OPEN: {:?}", grid);
        assert!(grid.ok);

        let (_, _, _, pos3, ord3) = client
            .fetch_snapshot_with_orders(&symbol, 200)
            .await
            .expect("fetch after grid open");
        println!(
            "AFTER_GRID_LIMIT_OPEN: positions={} pending_orders={} ({:?})",
            pos3.len(),
            ord3.len(),
            ord3.iter()
                .map(|o| (&o.ticket, &o.order_type, o.volume, o.price_open, o.sl, o.tp))
                .collect::<Vec<_>>()
        );
        assert_eq!(pos3.len(), 0, "Expected 0 market positions from limit-only grid");
        assert_eq!(ord3.len(), 3, "Expected 3 pending BUY LIMIT orders from 3-level grid");
        for o in &ord3 {
            assert!(o.price_open > 0.0, "Positive pending price");
            assert!(o.sl.is_some_and(|s| s > 0.0 && s < o.price_open), "Every limit order must have SL < entry");
            assert!(o.tp.is_some_and(|t| t > o.price_open), "Every limit order must have TP > entry");
        }

        // 4. Close entire grid (deletes all 3 pending limit orders)
        let close_grid = client
            .close_symbol_grid(&symbol)
            .await
            .expect("close_symbol_grid failed");
        println!("GRID_CLOSE: {:?}", close_grid);
        assert!(close_grid.ok);

        let (_, _, _, pos4, ord4) = client
            .fetch_snapshot_with_orders(&symbol, 200)
            .await
            .expect("fetch after grid close");
        println!(
            "AFTER_GRID_CLOSE: positions={} pending_orders={}",
            pos4.len(),
            ord4.len()
        );
        assert_eq!(pos4.len(), 0, "Expected 0 open positions after close_symbol_grid");
        assert_eq!(ord4.len(), 0, "Expected 0 pending orders after close_symbol_grid");
    }
}
