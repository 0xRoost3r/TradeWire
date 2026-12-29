use crate::composer::inputs::ComposerInputBundle;
use crate::state::{configured_gemini_model, Keyframe, NewsGuard, PriceZone, StrategyContract};
use chrono::Utc;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

const GEMINI_API_BASE: &str = "https://generativelanguage.googleapis.com";
const HTTP_TIMEOUT_SECS: u64 = 45;

#[derive(Debug, Deserialize)]
struct GeminiDraft {
    #[serde(default)]
    buy_zone: Option<PriceZone>,
    #[serde(default)]
    sell_zone: Option<PriceZone>,
    #[serde(default)]
    distance: Option<i32>,
    #[serde(default)]
    takeprofit: Option<i32>,
    #[serde(default)]
    sl_pips: Option<i32>,
    #[serde(default, alias = "order_mode")]
    mode_ea: Option<String>,
    #[serde(default, alias = "lot_base")]
    volume: Option<f64>,
    #[serde(default, alias = "lot_multiplier")]
    multiplier: Option<f64>,
    #[serde(default)]
    volume_cap_tier: Option<usize>,
    #[serde(default)]
    hold_grid: Option<bool>,
    #[serde(default)]
    analysis_vi: Option<String>,
    #[serde(default)]
    keyframes: Option<Vec<DraftKeyframe>>,
}

#[derive(Debug, Deserialize)]
struct DraftKeyframe {
    #[serde(default)]
    trigger_type: Option<String>,
    #[serde(default)]
    price: Option<f64>,
    #[serde(default)]
    time_utc: Option<String>,
    #[serde(alias = "dir")]
    action: String,
    #[serde(default, alias = "label")]
    note: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GeminiRequest<'a> {
    contents: Vec<GeminiContent<'a>>,
    generation_config: GeminiGenerationConfig<'a>,
}

#[derive(Serialize)]
struct GeminiContent<'a> {
    parts: Vec<GeminiPart<'a>>,
}

#[derive(Serialize)]
struct GeminiPart<'a> {
    text: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GeminiGenerationConfig<'a> {
    temperature: f32,
    response_mime_type: &'a str,
    thinking_config: GeminiThinkingConfig<'a>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GeminiThinkingConfig<'a> {
    thinking_level: &'a str,
}

pub struct ComposeResult {
    pub strategy: StrategyContract,
    pub used_fallback: bool,
    pub thinking: Option<String>,
}

/// Calls configured Gemini model (`TRADEWIRE_GEMINI_MODEL`, default `gemini-4-helium`)
/// at the default Google Generative Language endpoint.
pub async fn compose_with_gemini(
    inputs: &ComposerInputBundle,
    current: &StrategyContract,
    prefer_fallback: bool,
) -> ComposeResult {
    compose_with_gemini_at(GEMINI_API_BASE, inputs, current, prefer_fallback).await
}

/// Injectable-base-URL variant for unit & integration tests (e.g. local mock HTTP server).
pub async fn compose_with_gemini_at(
    base_url: &str,
    inputs: &ComposerInputBundle,
    current: &StrategyContract,
    prefer_fallback: bool,
) -> ComposeResult {
    let api_key = std::env::var("GEMINI_API_KEY").unwrap_or_default();
    compose_with_gemini_with_key(base_url, &api_key, inputs, current, prefer_fallback).await
}

/// Explicit API key variant to allow parallel tests without env-var races.
pub async fn compose_with_gemini_with_key(
    base_url: &str,
    api_key: &str,
    inputs: &ComposerInputBundle,
    current: &StrategyContract,
    prefer_fallback: bool,
) -> ComposeResult {
    let model = configured_gemini_model();
    compose_with_gemini_with_credentials(base_url, api_key, &model, inputs, current, prefer_fallback)
        .await
}

/// Full runtime-credential variant supporting saved Settings API key and model.
pub async fn compose_with_gemini_with_credentials(
    base_url: &str,
    api_key: &str,
    model_override: &str,
    inputs: &ComposerInputBundle,
    current: &StrategyContract,
    prefer_fallback: bool,
) -> ComposeResult {
    let start = Instant::now();
    let model = if model_override.trim().is_empty() {
        configured_gemini_model()
    } else {
        model_override.trim().to_string()
    };

    if prefer_fallback || api_key.trim().is_empty() {
        return conservative_fallback(
            inputs,
            current,
            start.elapsed().as_millis() as u64,
            if prefer_fallback {
                "Đang chạy chế độ Conservative Fallback theo lựa chọn người dùng."
            } else {
                "Chưa cấu hình GEMINI_API_KEY — kích hoạt fallback bảo thủ để giữ an toàn lưới."
            },
        );
    }

    let prompt = format!(
        "You are TradeWire Composer for {} DCA/Grid EA. \
         IMPORTANT: ALL zones and keyframe prices MUST be for symbol {} around its CURRENT live price ({:.2}) — NEVER use prices from another symbol (e.g. XAUUSD vs BTCUSD) or historical avg_buy/avg_sell. \
         Return ONLY valid JSON with keys: \
         buy_zone ({{low,high}}|null), sell_zone ({{low,high}}|null), mode_ea (\"am\"|\"duong\"), \
         volume (0.01..0.10), multiplier (1.0..2.0), distance (20..2000), takeprofit (20..200), \
         hold_grid (bool), analysis_vi (concise Vietnamese summary mentioning {}), \
         keyframes (REQUIRED array with AT LEAST 2 price_cross items: 1 Resistance/ceiling above {:.2} and 1 Support/floor below {:.2}; shape {{trigger_type: \"price_cross\"|\"time_reached\", price: number|null, time_utc: string|null, action: \"BUY\"|\"SELL\"|\"HOLD\"|\"COMPOSE\", note: string}}). \
         Input: {}",
        inputs.symbol,
        inputs.symbol,
        inputs.bid,
        inputs.symbol,
        inputs.bid,
        inputs.bid,
        serde_json::to_string(inputs).unwrap_or_default()
    );

    let trimmed_base = base_url.trim_end_matches('/');
    let url = format!(
        "{}/v1beta/models/{}:generateContent?key={}",
        trimmed_base, model, api_key
    );

    let body = GeminiRequest {
        contents: vec![GeminiContent {
            parts: vec![GeminiPart { text: &prompt }],
        }],
        generation_config: GeminiGenerationConfig {
            temperature: 0.25,
            response_mime_type: "application/json",
            thinking_config: GeminiThinkingConfig {
                thinking_level: "LOW",
            },
        },
    };

    let client = match Client::builder()
        .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
        .build()
    {
        Ok(c) => c,
        Err(_) => {
            return conservative_fallback(
                inputs,
                current,
                start.elapsed().as_millis() as u64,
                "Không khởi tạo được HTTP client — tự động chuyển fallback bảo thủ.",
            );
        }
    };

    let resp = client.post(url).json(&body).send().await;

    match resp {
        Ok(r) if r.status().is_success() => {
            let latency_ms = start.elapsed().as_millis() as u64;
            if let Ok(json) = r.json::<serde_json::Value>().await {
                let text = json["candidates"][0]["content"]["parts"][0]["text"]
                    .as_str()
                    .unwrap_or("")
                    .trim()
                    .trim_start_matches("```json")
                    .trim_start_matches("```")
                    .trim_end_matches("```")
                    .trim();

                if let Ok(draft) = serde_json::from_str::<GeminiDraft>(text) {
                    let mut next = current.clone();
                    next.rev += 1;
                    next.hold_grid = draft.hold_grid.unwrap_or(false);
                    next.buy_zone = draft.buy_zone;
                    next.sell_zone = draft.sell_zone;
                    if let Some(m_ea) = draft.mode_ea {
                        next.mode_ea = m_ea;
                    }
                    if let Some(vol) = draft.volume {
                        next.volume = vol;
                    }
                    if let Some(mult) = draft.multiplier {
                        next.multiplier = mult;
                    }
                    if let Some(tier) = draft.volume_cap_tier {
                        next.volume_cap_tier = tier;
                    }
                    if let Some(d) = draft.distance {
                        next.distance = d;
                    }
                    if let Some(tp) = draft.takeprofit {
                        next.takeprofit = tp;
                    }
                    if let Some(note) = draft.analysis_vi {
                        next.analysis_vi = note;
                    }
                    next.avg_buy = inputs.avg_buy;
                    next.avg_sell = inputs.avg_sell;
                    sync_news_guard(inputs, &mut next);

                    // Each trigger redraws a fresh keyframes queue.
                    if let Some(kfs) = draft.keyframes {
                        let rev = next.rev;
                        next.keyframes = kfs
                            .into_iter()
                            .enumerate()
                            .map(|(i, k)| {
                                let trigger_type = match k.trigger_type.as_deref() {
                                    Some("time_reached") => "time_reached".to_string(),
                                    Some("price_cross") => "price_cross".to_string(),
                                    _ if k.price.is_none() && k.time_utc.is_some() => {
                                        "time_reached".to_string()
                                    }
                                    _ => "price_cross".to_string(),
                                };
                                Keyframe {
                                    id: format!("kf-{}-{}", rev, i),
                                    trigger_type,
                                    price: k.price,
                                    time_utc: k.time_utc,
                                    action: k.action.trim().to_uppercase(),
                                    note: k.note.unwrap_or_default(),
                                    status: "PENDING".to_string(),
                                }
                            })
                            .collect();
                    }
                    next.ai_model = model.clone();
                    next.model_used = model;
                    next.latency_ms = latency_ms;
                    next.updated_at = Utc::now().to_rfc3339();
                    return ComposeResult {
                        strategy: next,
                        used_fallback: false,
                        thinking: None,
                    };
                }
            }
            conservative_fallback(
                inputs,
                current,
                latency_ms,
                "Phản hồi Gemini không hợp lệ — giữ thông số bảo thủ hiện tại.",
            )
        }
        Ok(r) => {
            let code = r.status().as_u16();
            conservative_fallback(
                inputs,
                current,
                start.elapsed().as_millis() as u64,
                &format!(
                    "Gemini trả mã {} — tự động chuyển fallback bảo thủ (distance ≥ 120).",
                    code
                ),
            )
        }
        Err(_) => conservative_fallback(
            inputs,
            current,
            start.elapsed().as_millis() as u64,
            "Lỗi kết nối tới Gemini API — tự động chuyển fallback bảo thủ.",
        ),
    }
}

fn sync_news_guard(inputs: &ComposerInputBundle, strategy: &mut StrategyContract) {
    if let Some(ev) = &inputs.next_usd_high_news {
        strategy.news_guard = Some(NewsGuard {
            title: ev.title.clone(),
            impact: ev.impact.clone(),
            event_time_utc: ev.event_time_utc,
            pre_news_active: inputs.pre_news_active,
            min_distance: 120,
        });
    } else if let Some(ng) = strategy.news_guard.as_mut() {
        ng.pre_news_active = inputs.pre_news_active;
    }
}

pub fn conservative_fallback(
    inputs: &ComposerInputBundle,
    current: &StrategyContract,
    latency_ms: u64,
    reason_vi: &str,
) -> ComposeResult {
    let mut next = current.clone();
    next.rev += 1;
    next.hold_grid = false;
    next.distance = next.distance.max(120);
    next.takeprofit = 25;
    next.avg_buy = inputs.avg_buy;
    next.avg_sell = inputs.avg_sell;
    sync_news_guard(inputs, &mut next);
    // Fallback never opens new zones; drop consumed keyframes, keep pending ones.
    next.keyframes.retain(|k| k.status == "PENDING");
    next.model_used = "fallback-conservative".to_string();
    next.latency_ms = latency_ms;
    next.analysis_vi = reason_vi.to_string();
    next.updated_at = Utc::now().to_rfc3339();
    ComposeResult {
        strategy: next,
        used_fallback: true,
        thinking: None,
    }
}

fn build_composer_prompt(inputs: &ComposerInputBundle) -> String {
    format!(
        "You are TradeWire Composer for {} Pending-Limit Grid EA. \
         EXECUTION ARCHITECTURE: TradeWire places ONLY PENDING LIMIT ORDERS (buy_limit strictly BELOW live price {:.3}; sell_limit strictly ABOVE live price {:.3}) — NEVER market orders! EVERY limit order MUST have both Stop Loss (sl_pips) and Take Profit (takeprofit). \
         IMPORTANT: ALL zones and keyframe prices MUST be for symbol {} around its CURRENT live price ({:.3}) — NEVER use prices from another symbol (e.g. XAUUSD vs BTCUSD) or historical avg_buy/avg_sell. \
         CRITICAL SEMANTICS: \
         - buy_zone: {{low, high}} strictly BELOW {:.3} for placing buy_limit orders (or null if not buying). \
         - sell_zone: {{low, high}} strictly ABOVE {:.3} for placing sell_limit orders (or null if not selling). \
         - takeprofit: Take Profit in pips (20..200) attached to EVERY limit order. \
         - sl_pips: Stop Loss in pips (30..500, typically >= takeprofit * 1.5) attached to EVERY limit order. \
         - hold_grid: MUST be false for normal limit trading when buy_zone or sell_zone is active! Set hold_grid=true ONLY for EMERGENCY FREEZE/STOP (setting hold_grid=true deletes BOTH zones to null, forces distance=2000, takeprofit=20). \
         - mode_ea: \"am\" = DCA limit grid against pullback; \"duong\" = trend-following limit grid. \
         Return ONLY valid JSON with keys: \
         buy_zone ({{low,high}}|null), sell_zone ({{low,high}}|null), mode_ea (\"am\"|\"duong\"), \
         volume (0.01..0.10), multiplier (1.0..2.0), distance (20..2000), takeprofit (20..200), sl_pips (30..500), \
         hold_grid (bool, usually false), analysis_vi (concise Vietnamese summary mentioning {} limit entry, SL, TP), \
         keyframes (REQUIRED array with AT LEAST 2 price_cross items: 1 Resistance/ceiling above {:.3} and 1 Support/floor below {:.3}; shape {{trigger_type: \"price_cross\"|\"time_reached\", price: number|null, time_utc: string|null, action: \"BUY\"|\"SELL\"|\"HOLD\"|\"COMPOSE\", note: string}}). \
         Input: {}",
        inputs.symbol,
        inputs.bid,
        inputs.bid,
        inputs.symbol,
        inputs.bid,
        inputs.bid,
        inputs.bid,
        inputs.symbol,
        inputs.bid,
        inputs.bid,
        serde_json::to_string(inputs).unwrap_or_default()
    )
}

fn apply_draft_text(
    text: &str,
    model: String,
    latency_ms: u64,
    inputs: &ComposerInputBundle,
    current: &StrategyContract,
) -> Option<ComposeResult> {
    let cleaned = text
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();

    let draft = serde_json::from_str::<GeminiDraft>(cleaned).ok()?;
    let mut next = current.clone();
    next.rev += 1;
    next.hold_grid = draft.hold_grid.unwrap_or(false);
    next.buy_zone = draft.buy_zone;
    next.sell_zone = draft.sell_zone;
    if let Some(m_ea) = draft.mode_ea {
        next.mode_ea = m_ea;
    }
    if let Some(vol) = draft.volume {
        next.volume = vol;
    }
    if let Some(mult) = draft.multiplier {
        next.multiplier = mult;
    }
    if let Some(tier) = draft.volume_cap_tier {
        next.volume_cap_tier = tier;
    }
    if let Some(d) = draft.distance {
        next.distance = d;
    }
    if let Some(tp) = draft.takeprofit {
        next.takeprofit = tp;
    }
    if let Some(sl_p) = draft.sl_pips {
        next.sl_pips = Some(sl_p.clamp(30, 500));
    }
    if let Some(note) = draft.analysis_vi {
        next.analysis_vi = note;
    }
    next.avg_buy = inputs.avg_buy;
    next.avg_sell = inputs.avg_sell;
    sync_news_guard(inputs, &mut next);

    if let Some(kfs) = draft.keyframes {
        let rev = next.rev;
        next.keyframes = kfs
            .into_iter()
            .enumerate()
            .map(|(i, k)| {
                let trigger_type = match k.trigger_type.as_deref() {
                    Some("time_reached") => "time_reached".to_string(),
                    Some("price_cross") => "price_cross".to_string(),
                    _ if k.price.is_none() && k.time_utc.is_some() => "time_reached".to_string(),
                    _ => "price_cross".to_string(),
                };
                Keyframe {
                    id: format!("kf-{}-{}", rev, i),
                    trigger_type,
                    price: k.price,
                    time_utc: k.time_utc,
                    action: k.action.trim().to_uppercase(),
                    note: k.note.unwrap_or_default(),
                    status: "PENDING".to_string(),
                }
            })
            .collect();
    }
    next.ai_model = model.clone();
    next.model_used = model;
    next.latency_ms = latency_ms;
    next.updated_at = Utc::now().to_rfc3339();
    Some(ComposeResult {
        strategy: next,
        used_fallback: false,
        thinking: None,
    })
}

/// Unified 4-provider router: `claude` | `openai` | `gemini` | `custom` (AIProvider).
pub async fn compose_with_provider(
    provider: &str,
    settings: &crate::config::AppSettings,
    inputs: &ComposerInputBundle,
    current: &StrategyContract,
) -> ComposeResult {
    compose_with_provider_with_app(provider, settings, inputs, current, None).await
}

pub async fn compose_with_provider_with_app(
    provider: &str,
    settings: &crate::config::AppSettings,
    inputs: &ComposerInputBundle,
    current: &StrategyContract,
    app: Option<&tauri::AppHandle>,
) -> ComposeResult {
    match provider.trim().to_lowercase().as_str() {
        "claude" => {
            let key = settings
                .claude_api_key
                .clone()
                .or_else(|| std::env::var("ANTHROPIC_API_KEY").ok())
                .unwrap_or_default();
            compose_with_claude(&key, &settings.claude_model, inputs, current).await
        }
        "openai" => {
            let key = settings
                .openai_api_key
                .clone()
                .or_else(|| std::env::var("OPENAI_API_KEY").ok())
                .unwrap_or_default();
            compose_with_openai_compatible(
                "https://api.openai.com/v1",
                &key,
                &settings.openai_model,
                true,
                "OpenAI",
                inputs,
                current,
                app,
            )
            .await
        }
        "custom" | "aiprovider" => {
            let key = settings
                .custom_api_key
                .clone()
                .or_else(|| std::env::var("CUSTOM_AI_API_KEY").ok())
                .unwrap_or_default();
            let model = if settings.custom_model.trim().is_empty() {
                "default".to_string()
            } else {
                settings.custom_model.clone()
            };
            compose_with_openai_compatible(
                &settings.custom_base_url,
                &key,
                &model,
                false,
                "AIProvider",
                inputs,
                current,
                app,
            )
            .await
        }
        _ => {
            let (key, model) = crate::config::resolve_runtime_llm_credentials(settings);
            compose_with_gemini_with_credentials(
                GEMINI_API_BASE,
                &key,
                &model,
                inputs,
                current,
                false,
            )
            .await
        }
    }
}

async fn compose_with_claude(
    api_key: &str,
    model: &str,
    inputs: &ComposerInputBundle,
    current: &StrategyContract,
) -> ComposeResult {
    let start = Instant::now();
    if api_key.trim().is_empty() {
        return conservative_fallback(
            inputs,
            current,
            0,
            "Chưa cấu hình Claude API Key — kích hoạt fallback bảo thủ.",
        );
    }
    let prompt = build_composer_prompt(inputs);
    let body = serde_json::json!({
        "model": model,
        "max_tokens": 1024,
        "temperature": 0.25,
        "messages": [{ "role": "user", "content": prompt }]
    });
    let Ok(client) = Client::builder()
        .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
        .build()
    else {
        return conservative_fallback(inputs, current, 0, "Không khởi tạo được HTTP client.");
    };

    match client
        .post("https://api.anthropic.com/v1/messages")
        .header("x-api-key", api_key.trim())
        .header("anthropic-version", "2023-06-01")
        .json(&body)
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => {
            let ms = start.elapsed().as_millis() as u64;
            if let Ok(json) = r.json::<serde_json::Value>().await {
                if let Some(txt) = json["content"][0]["text"].as_str() {
                    if let Some(res) = apply_draft_text(txt, model.to_string(), ms, inputs, current)
                    {
                        return res;
                    }
                }
            }
            conservative_fallback(inputs, current, ms, "Phản hồi Claude không hợp lệ — giữ thông số bảo thủ.")
        }
        Ok(r) => conservative_fallback(
            inputs,
            current,
            start.elapsed().as_millis() as u64,
            &format!("Claude trả mã {} — tự động chuyển fallback bảo thủ.", r.status().as_u16()),
        ),
        Err(_) => conservative_fallback(
            inputs,
            current,
            start.elapsed().as_millis() as u64,
            "Lỗi kết nối Claude API — tự động chuyển fallback bảo thủ.",
        ),
    }
}

async fn compose_with_openai_compatible(
    base_url: &str,
    api_key: &str,
    model: &str,
    require_key: bool,
    label: &str,
    inputs: &ComposerInputBundle,
    current: &StrategyContract,
    app: Option<&tauri::AppHandle>,
) -> ComposeResult {
    use tauri::Emitter;

    let start = Instant::now();
    if require_key && api_key.trim().is_empty() {
        return conservative_fallback(
            inputs,
            current,
            0,
            &format!("Chưa cấu hình {} API Key — kích hoạt fallback bảo thủ.", label),
        );
    }
    let trimmed = base_url.trim().trim_end_matches('/');
    let url = if trimmed.ends_with("/chat/completions") {
        trimmed.to_string()
    } else {
        format!("{}/chat/completions", trimmed)
    };
    let prompt = build_composer_prompt(inputs);
    let body = serde_json::json!({
        "model": model,
        "temperature": 0.25,
        "stream": true,
        "response_format": { "type": "json_object" },
        "messages": [{ "role": "user", "content": prompt }]
    });
    let Ok(client) = Client::builder()
        .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
        .build()
    else {
        return conservative_fallback(inputs, current, 0, "Không khởi tạo được HTTP client.");
    };

    let mut req = client.post(url).json(&body);
    if !api_key.trim().is_empty() {
        req = req.header("Authorization", format!("Bearer {}", api_key.trim()));
    }

    match req.send().await {
        Ok(mut r) if r.status().is_success() => {
            let content_type = r
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_lowercase();

            if content_type.contains("text/event-stream") {
                let mut line_buf = String::new();
                let mut content_buf = String::new();
                let mut thinking_buf = String::new();
                let mut last_emit = Instant::now() - Duration::from_secs(1);

                while let Ok(Some(chunk)) = r.chunk().await {
                    line_buf.push_str(&String::from_utf8_lossy(&chunk));
                    while let Some(pos) = line_buf.find('\n') {
                        let line = line_buf[..pos].trim().to_string();
                        line_buf.drain(..=pos);
                        if !line.starts_with("data:") {
                            continue;
                        }
                        let data = line.trim_start_matches("data:").trim();
                        if data.is_empty() || data == "[DONE]" {
                            continue;
                        }
                        if let Ok(evt) = serde_json::from_str::<serde_json::Value>(data) {
                            let delta = &evt["choices"][0]["delta"];
                            if let Some(rc) = delta["reasoning_content"]
                                .as_str()
                                .or_else(|| delta["reasoning"].as_str())
                            {
                                if !rc.is_empty() {
                                    thinking_buf.push_str(rc);
                                    if let Some(a) = app {
                                        if last_emit.elapsed() >= Duration::from_millis(120) {
                                            last_emit = Instant::now();
                                            let _ = a.emit(
                                                "tradewire://ai_thinking",
                                                thinking_buf.clone(),
                                            );
                                        }
                                    }
                                }
                            }
                            if let Some(c) = delta["content"].as_str() {
                                content_buf.push_str(c);
                            }
                        }
                    }
                }
                if let Some(a) = app {
                    if !thinking_buf.is_empty() {
                        let _ = a.emit("tradewire://ai_thinking", thinking_buf.clone());
                    }
                }
                let ms = start.elapsed().as_millis() as u64;
                let final_thinking = if thinking_buf.trim().is_empty() {
                    None
                } else {
                    Some(thinking_buf.trim().to_string())
                };
                if let Some(mut res) =
                    apply_draft_text(&content_buf, model.to_string(), ms, inputs, current)
                {
                    res.thinking = final_thinking;
                    return res;
                }
                return conservative_fallback(
                    inputs,
                    current,
                    ms,
                    &format!("Phản hồi stream {} không hợp lệ — giữ thông số bảo thủ.", label),
                );
            }

            let ms = start.elapsed().as_millis() as u64;
            if let Ok(json) = r.json::<serde_json::Value>().await {
                let thinking = json["choices"][0]["message"]["reasoning_content"]
                    .as_str()
                    .or_else(|| json["choices"][0]["message"]["reasoning"].as_str())
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty());
                if let Some(ref t) = thinking {
                    if let Some(a) = app {
                        let _ = a.emit("tradewire://ai_thinking", t.clone());
                    }
                }
                if let Some(txt) = json["choices"][0]["message"]["content"].as_str() {
                    if let Some(mut res) =
                        apply_draft_text(txt, model.to_string(), ms, inputs, current)
                    {
                        res.thinking = thinking;
                        return res;
                    }
                }
            }
            conservative_fallback(
                inputs,
                current,
                ms,
                &format!("Phản hồi {} không hợp lệ — giữ thông số bảo thủ.", label),
            )
        }
        Ok(r) => {
            let status = r.status().as_u16();
            let ms = start.elapsed().as_millis() as u64;
            let body_hint = r.text().await.unwrap_or_default();
            let short = body_hint.chars().take(120).collect::<String>();
            let msg = if short.trim().is_empty() {
                format!("{} trả mã HTTP {} — tự động chuyển fallback bảo thủ.", label, status)
            } else {
                format!(
                    "{} trả mã HTTP {} ({}) — tự động chuyển fallback bảo thủ.",
                    label,
                    status,
                    short.trim()
                )
            };
            conservative_fallback(inputs, current, ms, &msg)
        }
        Err(e) => {
            let ms = start.elapsed().as_millis() as u64;
            let msg = if e.is_timeout() {
                format!(
                    "{} timeout sau {}s — tự động chuyển fallback bảo thủ.",
                    label, HTTP_TIMEOUT_SECS
                )
            } else {
                format!(
                    "Lỗi kết nối {} ({}) — tự động chuyển fallback bảo thủ.",
                    label, e
                )
            };
            conservative_fallback(inputs, current, ms, &msg)
        }
    }
}

/// Sends a minimal ping request to verify an LLM API key and model without mutating state.
pub async fn test_provider_connection(
    provider: &str,
    base_url: Option<&str>,
    api_key: &str,
    model_override: &str,
) -> crate::config::LlmTestResult {
    match provider.trim().to_lowercase().as_str() {
        "claude" => {
            let start = Instant::now();
            if api_key.trim().is_empty() {
                return crate::config::LlmTestResult {
                    ok: false,
                    latency_ms: 0,
                    status_code: None,
                    message: "Chưa nhập Claude API Key.".to_string(),
                };
            }
            let model = if model_override.trim().is_empty() {
                "claude-sonnet-4-5"
            } else {
                model_override.trim()
            };
            let client = match Client::builder().timeout(Duration::from_secs(8)).build() {
                Ok(c) => c,
                Err(_) => {
                    return crate::config::LlmTestResult {
                        ok: false,
                        latency_ms: 0,
                        status_code: None,
                        message: "Không khởi tạo được HTTP client.".to_string(),
                    };
                }
            };
            let body = serde_json::json!({
                "model": model,
                "max_tokens": 16,
                "messages": [{ "role": "user", "content": "Reply OK" }]
            });
            match client
                .post("https://api.anthropic.com/v1/messages")
                .header("x-api-key", api_key.trim())
                .header("anthropic-version", "2023-06-01")
                .json(&body)
                .send()
                .await
            {
                Ok(r) if r.status().is_success() => crate::config::LlmTestResult {
                    ok: true,
                    latency_ms: start.elapsed().as_millis() as u64,
                    status_code: Some(r.status().as_u16()),
                    message: format!("Kết nối Claude ({}) thành công.", model),
                },
                Ok(r) => crate::config::LlmTestResult {
                    ok: false,
                    latency_ms: start.elapsed().as_millis() as u64,
                    status_code: Some(r.status().as_u16()),
                    message: format!("Claude trả mã lỗi HTTP {}.", r.status().as_u16()),
                },
                Err(_) => crate::config::LlmTestResult {
                    ok: false,
                    latency_ms: start.elapsed().as_millis() as u64,
                    status_code: None,
                    message: "Không thể kết nối tới Claude API.".to_string(),
                },
            }
        }
        "openai" | "custom" | "aiprovider" => {
            let start = Instant::now();
            let is_custom = provider.trim().eq_ignore_ascii_case("custom")
                || provider.trim().eq_ignore_ascii_case("aiprovider");
            if !is_custom && api_key.trim().is_empty() {
                return crate::config::LlmTestResult {
                    ok: false,
                    latency_ms: 0,
                    status_code: None,
                    message: "Chưa nhập OpenAI API Key.".to_string(),
                };
            }
            let base = if is_custom {
                base_url
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("http://127.0.0.1:11434/v1")
            } else {
                "https://api.openai.com/v1"
            };
            let trimmed = base.trim_end_matches('/');
            let url = if trimmed.ends_with("/chat/completions") {
                trimmed.to_string()
            } else {
                format!("{}/chat/completions", trimmed)
            };
            let model = if model_override.trim().is_empty() {
                "gpt-4.1-mini"
            } else {
                model_override.trim()
            };
            let client = match Client::builder().timeout(Duration::from_secs(8)).build() {
                Ok(c) => c,
                Err(_) => {
                    return crate::config::LlmTestResult {
                        ok: false,
                        latency_ms: 0,
                        status_code: None,
                        message: "Không khởi tạo được HTTP client.".to_string(),
                    };
                }
            };
            let body = serde_json::json!({
                "model": model,
                "max_tokens": 64,
                "messages": [{ "role": "user", "content": "Reply OK" }]
            });
            let mut req = client.post(url).json(&body);
            if !api_key.trim().is_empty() {
                req = req.header("Authorization", format!("Bearer {}", api_key.trim()));
            }
            match req.send().await {
                Ok(r) if r.status().is_success() => crate::config::LlmTestResult {
                    ok: true,
                    latency_ms: start.elapsed().as_millis() as u64,
                    status_code: Some(r.status().as_u16()),
                    message: format!("Kết nối {} ({}) thành công.", if is_custom { "AIProvider" } else { "OpenAI" }, model),
                },
                Ok(r) => crate::config::LlmTestResult {
                    ok: false,
                    latency_ms: start.elapsed().as_millis() as u64,
                    status_code: Some(r.status().as_u16()),
                    message: format!("API trả mã lỗi HTTP {}.", r.status().as_u16()),
                },
                Err(e) => crate::config::LlmTestResult {
                    ok: false,
                    latency_ms: start.elapsed().as_millis() as u64,
                    status_code: None,
                    message: if e.is_timeout() {
                        format!("Timeout khi kết nối tới {} (8s).", base)
                    } else {
                        format!("Không thể kết nối tới {} ({}).", base, e)
                    },
                },
            }
        }
        _ => test_gemini_connection(api_key, model_override).await,
    }
}

pub async fn test_gemini_connection(
    api_key: &str,
    model_override: &str,
) -> crate::config::LlmTestResult {
    let start = Instant::now();
    let key = api_key.trim();
    if key.is_empty() {
        return crate::config::LlmTestResult {
            ok: false,
            latency_ms: 0,
            status_code: None,
            message: "Chưa nhập GEMINI_API_KEY.".to_string(),
        };
    }

    let model = if model_override.trim().is_empty() {
        configured_gemini_model()
    } else {
        model_override.trim().to_string()
    };

    let url = format!(
        "{}/v1beta/models/{}:generateContent?key={}",
        GEMINI_API_BASE, model, key
    );

    let body = GeminiRequest {
        contents: vec![GeminiContent {
            parts: vec![GeminiPart {
                text: "Return JSON: {\"ok\":true}",
            }],
        }],
        generation_config: GeminiGenerationConfig {
            temperature: 0.0,
            response_mime_type: "application/json",
            thinking_config: GeminiThinkingConfig {
                thinking_level: "LOW",
            },
        },
    };

    let client = match Client::builder().timeout(Duration::from_secs(8)).build() {
        Ok(c) => c,
        Err(_) => {
            return crate::config::LlmTestResult {
                ok: false,
                latency_ms: start.elapsed().as_millis() as u64,
                status_code: None,
                message: "Không khởi tạo được HTTP client.".to_string(),
            };
        }
    };

    match client.post(url).json(&body).send().await {
        Ok(r) if r.status().is_success() => crate::config::LlmTestResult {
            ok: true,
            latency_ms: start.elapsed().as_millis() as u64,
            status_code: Some(r.status().as_u16()),
            message: format!("Kết nối {} thành công.", model),
        },
        Ok(r) => {
            let code = r.status().as_u16();
            crate::config::LlmTestResult {
                ok: false,
                latency_ms: start.elapsed().as_millis() as u64,
                status_code: Some(code),
                message: format!("API trả mã lỗi HTTP {}.", code),
            }
        }
        Err(e) => crate::config::LlmTestResult {
            ok: false,
            latency_ms: start.elapsed().as_millis() as u64,
            status_code: None,
            message: if e.is_timeout() {
                "Quá thời gian chờ (timeout 8s).".to_string()
            } else {
                "Không thể kết nối tới Gemini API.".to_string()
            },
        },
    }
}
