use crate::composer::triggers::TriggerKind;
use crate::composer::{guardrails, inputs, llm};
use crate::db::sqlite;
use crate::mt5::bridge;
use crate::state::{AppState, CockpitState, NewsGuard, StrategyContract};
use chrono::Utc;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter, State, Window};

#[tauri::command]
pub fn get_cockpit_state(state: State<'_, AppState>) -> Result<CockpitState, String> {
    let guard = state.inner.lock().map_err(|e| e.to_string())?;
    Ok(guard.clone())
}

#[tauri::command]
pub async fn compose_strategy(
    reason: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<StrategyContract, String> {
    submit_compose(
        Some(&app),
        state.inner(),
        TriggerKind::Manual,
        &reason,
        None,
        true,
        None,
    )
    .await
}

#[tauri::command]
pub fn set_mode(
    mode: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<StrategyContract, String> {
    execute_set_mode(Some(&app), state.inner(), &mode)
}

#[tauri::command]
pub fn hold_grid(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<StrategyContract, String> {
    execute_hold_grid(Some(&app), state.inner(), TriggerKind::Manual, "Người dùng kích hoạt HOLD_GRID.")
}

#[tauri::command]
pub fn approve_proposal(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<StrategyContract, String> {
    execute_approve_proposal(Some(&app), state.inner())
}

#[tauri::command]
pub fn reject_proposal(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<CockpitState, String> {
    execute_reject_proposal(Some(&app), state.inner())
}

fn active_model_for_settings(settings: &crate::config::AppSettings) -> String {
    match settings.ai_provider.trim().to_lowercase().as_str() {
        "claude" => settings.claude_model.clone(),
        "openai" => settings.openai_model.clone(),
        "custom" | "aiprovider" => {
            if settings.custom_model.trim().is_empty() {
                "default".to_string()
            } else {
                settings.custom_model.clone()
            }
        }
        _ => settings.gemini_model.clone(),
    }
}

#[tauri::command]
pub fn set_ai_provider(provider: String, state: State<'_, AppState>) -> Result<(), String> {
    let normalized = match provider.trim().to_lowercase().as_str() {
        "claude" => "claude".to_string(),
        "openai" => "openai".to_string(),
        "custom" | "aiprovider" => "custom".to_string(),
        _ => "gemini".to_string(),
    };
    let updated_settings = {
        let mut cfg = state.settings.lock().map_err(|e| e.to_string())?;
        cfg.ai_provider = normalized.clone();
        cfg.clone()
    };
    let _ = sqlite::save_settings(&state.db_path, &updated_settings);

    let mut guard = state.inner.lock().map_err(|e| e.to_string())?;
    guard.ai_provider = normalized;
    guard.strategy.ai_model = active_model_for_settings(&updated_settings);
    Ok(())
}

#[tauri::command]
pub fn set_always_on_top(pinned: bool, window: Window) -> Result<(), String> {
    window.set_always_on_top(pinned).map_err(|e| e.to_string())
}

/// Core compose pipeline: inputs -> LLM (or fallback) -> guardrails -> persist + sync (or HITL proposal).
/// Protected by `compose_mutex`, `TriggerQueue`, and `mutation_epoch` so slow LLM HTTP calls
/// never overwrite concurrent `MANUAL` / `ALARM_0.51` mutations.
pub async fn run_compose(
    app: &AppHandle,
    state: &AppState,
    reason: &str,
) -> Result<StrategyContract, String> {
    let kind = match reason.to_uppercase().as_str() {
        "ALARM" => TriggerKind::Alarm,
        "PRE_NEWS" => TriggerKind::PreNews,
        "KEYFRAME" => TriggerKind::Keyframe,
        _ => TriggerKind::Manual,
    };
    let user_initiated = kind == TriggerKind::Manual;
    submit_compose(Some(app), state, kind, reason, None, user_initiated, None).await
}

pub async fn submit_compose(
    app: Option<&AppHandle>,
    state: &AppState,
    kind: TriggerKind,
    reason: &str,
    hit_action: Option<&str>,
    user_initiated: bool,
    llm_base_url_override: Option<&str>,
) -> Result<StrategyContract, String> {
    // Enqueue trigger and inspect queue priority.
    let my_seq = {
        let mut q = state.trigger_queue.lock().map_err(|e| e.to_string())?;
        let seq = q.push(kind, reason);
        if q.has_higher_priority_than(kind) {
            let _ = q.take_seq(seq);
            return Err(format!(
                "Trigger {} bị bỏ qua do có trigger ưu tiên cao hơn trong hàng đợi.",
                kind.as_str()
            ));
        }
        seq
    };

    // Immediate deterministic handling for ALARM_0.51 (never waits on compose_mutex or LLM).
    if kind == TriggerKind::Alarm {
        if let Ok(mut q) = state.trigger_queue.lock() {
            let _ = q.take_seq(my_seq);
        }
        return execute_hold_grid(app, state, TriggerKind::Alarm, reason);
    }

    // In MANUAL mode, automatic KEYFRAME and PRE_NEWS LLM calls are suppressed.
    // However, PRE_NEWS safety floor (distance >= 120) still enforces immediately if active.
    let current_mode = {
        let guard = state.inner.lock().map_err(|e| e.to_string())?;
        guard.strategy.mode.clone()
    };

    if current_mode == "MANUAL" && !user_initiated {
        if kind == TriggerKind::PreNews {
            enforce_pre_news_floor_immediately(app, state)?;
        }
        if let Ok(mut q) = state.trigger_queue.lock() {
            let _ = q.take_seq(my_seq);
        }
        let guard = state.inner.lock().map_err(|e| e.to_string())?;
        return Ok(guard.strategy.clone());
    }

    // Serialize async compose pipelines.
    let _compose_lock = state.compose_mutex.lock().await;

    // Drain any superseded lower-priority triggers if we are MANUAL, and verify our seq wasn't cleared.
    {
        let mut q = state.trigger_queue.lock().map_err(|e| e.to_string())?;
        if kind == TriggerKind::Manual {
            q.clear_lower_priority_than(TriggerKind::Manual);
        }
        let still_active = q.take_seq(my_seq);
        if !still_active || q.has_higher_priority_than(kind) {
            let guard = state.inner.lock().map_err(|e| e.to_string())?;
            return Ok(guard.strategy.clone());
        }
    }

    // In HITL mode, if PRE_NEWS triggers and pre_news_active is true, apply immediate safety floor
    // on the active strategy BEFORE taking `epoch_before` so our own safety clamp does not cancel
    // our pending proposal generation.
    if kind == TriggerKind::PreNews {
        let _ = enforce_pre_news_floor_immediately(app, state);
    }

    let bridge_dir: Option<PathBuf> = state
        .mt5_files_dir
        .lock()
        .ok()
        .and_then(|g| g.clone());

    let epoch_before = state.mutation_epoch.load(Ordering::SeqCst);
    let (mut bundle, current, prefer_fallback, equity, open_lots, mode_snapshot, live_bid, mcp_cfg) = {
        let mut guard = state.inner.lock().map_err(|e| e.to_string())?;
        guard.ai_status = "composing".to_string();
        let bundle = inputs::collect_inputs_with_dir(&guard, bridge_dir.as_deref());
        let mcp_cfg = state.settings.lock().ok().and_then(|cfg| {
            if !cfg.mcp_enabled {
                return None;
            }
            let tok = cfg
                .mcp_auth_token
                .clone()
                .or_else(|| std::env::var("MT5_MCP_TOKEN").ok())
                .unwrap_or_default();
            if tok.trim().is_empty() {
                None
            } else {
                Some((cfg.mcp_terminal_url.clone(), tok))
            }
        });
        (
            bundle,
            guard.strategy.clone(),
            guard.ai_provider == "fallback",
            guard.account.equity,
            guard.account.open_lots,
            guard.strategy.mode.clone(),
            guard.account.bid,
            mcp_cfg,
        )
    };

    // Enrich Composer input bundle with live EA chart symbol + M5/H1 candles straight from MT5 MCP when enabled.
    let mut live_bid = live_bid;
    if let Some((ref url, ref tok)) = mcp_cfg {
        if let Ok(client) = crate::mt5::mcp_client::Mt5McpClient::new(url, tok) {
            if let Ok(charts) = client.list_open_charts().await {
                if let Some(ea_sym) = crate::mt5::mcp_client::detect_ea_symbol(&charts) {
                    if ea_sym != bundle.symbol {
                        // Drop stale candles from a previous symbol before fetching live ones.
                        bundle.m5_candles.clear();
                        bundle.h1_candles.clear();
                    }
                    bundle.symbol = ea_sym;
                }
            }
            if let Ok(m5) = client.get_compact_candles(&bundle.symbol, "M5", 24, 48).await {
                if !m5.is_empty() {
                    if let Some(last) = m5.last() {
                        if last.4 > 0.0 {
                            live_bid = last.4;
                            bundle.bid = last.4;
                            bundle.ask = last.4;
                        }
                    }
                    bundle.m5_candles = m5;
                }
            }
            if let Ok(h1) = client.get_compact_candles(&bundle.symbol, "H1", 240, 48).await {
                if !h1.is_empty() {
                    bundle.h1_candles = h1.clone();
                    if let Ok(mut g) = state.inner.lock() {
                        g.h1_candles = h1;
                    }
                }
            }
            if let Ok(headlines) = client.get_news_subjects(336, 30).await {
                if !headlines.is_empty() {
                    bundle.news_headlines = headlines.clone();
                    if let Ok(mut g) = state.inner.lock() {
                        g.news_headlines = headlines;
                    }
                }
            }
            if let Ok(cal) = client.get_current_week_calendar(60).await {
                if !cal.is_empty() {
                    bundle.economic_calendar = cal.clone();
                    if let Ok(mut g) = state.inner.lock() {
                        g.economic_calendar = cal;
                    }
                }
            }
        }
    }

    if let Some(a) = app {
        if let Ok(g) = state.inner.lock() {
            let _ = a.emit("tradewire://state", g.clone());
        }
    }

    // Execute LLM (or deterministic HOLD candidate when hit_action == "HOLD").
    let (mut next, used_fallback, ai_thinking) =
        if hit_action.is_some_and(|a| a.eq_ignore_ascii_case("HOLD")) {
            let mut hold_strat = current.clone();
            hold_strat.rev += 1;
            hold_strat.hold_grid = true;
            hold_strat.analysis_vi =
                "Chạm keyframe HOLD — kích hoạt HOLD_GRID (xóa zone, distance = 2000, TP = 20 pips)."
                    .to_string();
            hold_strat.updated_at = Utc::now().to_rfc3339();
            (hold_strat, false, None)
        } else {
        let cfg_snapshot = state
            .settings
            .lock()
            .map(|cfg| cfg.clone())
            .unwrap_or_default();
        let active_provider = state
            .inner
            .lock()
            .map(|g| g.ai_provider.clone())
            .unwrap_or_else(|_| cfg_snapshot.ai_provider.clone());

        let result = match llm_base_url_override {
            Some(url) => {
                let (runtime_key, runtime_model) =
                    crate::config::resolve_runtime_llm_credentials(&cfg_snapshot);
                llm::compose_with_gemini_with_credentials(
                    url,
                    &runtime_key,
                    &runtime_model,
                    &bundle,
                    &current,
                    prefer_fallback,
                )
                .await
            }
            None => {
                if let Ok(mut g) = state.inner.lock() {
                    g.ai_thinking = None;
                }
                if let Some(a) = app {
                    let _ = a.emit("tradewire://ai_thinking", "");
                }
                llm::compose_with_provider_with_app(
                    &active_provider,
                    &cfg_snapshot,
                    &bundle,
                    &current,
                    app,
                )
                .await
            }
        };
        (result.strategy, result.used_fallback, result.thinking)
    };

    next.symbol = bundle.symbol.clone();
    guardrails::enforce_guardrails_with_context(&mut next, equity, open_lots, hit_action);
    // Re-anchor keyframes to live market price (never historical avg_buy/avg_sell) if any are missing.
    guardrails::ensure_min_keyframes_for_price(&mut next, Some(live_bid));

    // Epoch & priority guard before committing: discard stale result if concurrent mutation occurred.
    let epoch_after = state.mutation_epoch.load(Ordering::SeqCst);
    let superseded_in_queue = state
        .trigger_queue
        .lock()
        .map(|q| q.has_higher_priority_than(kind))
        .unwrap_or(false);

    if epoch_after != epoch_before || superseded_in_queue {
        let current_strategy = {
            let mut guard = state.inner.lock().map_err(|e| e.to_string())?;
            guard.ai_status = "ready".to_string();
            guard.strategy.clone()
        };
        let _ = sqlite::log_event(
            &state.db_path,
            "INFO",
            "EPOCH_GUARD",
            &format!(
                "Hủy kết quả compose {} (epoch {} -> {}) do đã có lệnh ưu tiên hơn.",
                kind.as_str(),
                epoch_before,
                epoch_after
            ),
            None,
        );
        if let Some(a) = app {
            if let Ok(g) = state.inner.lock() {
                let _ = a.emit("tradewire://state", g.clone());
            }
        }
        return Ok(current_strategy);
    }

    // HITL automatic triggers store `pending_proposal` instead of writing immediately.
    if mode_snapshot == "HITL" && !user_initiated {
        let snapshot_to_emit = {
            let mut guard = state.inner.lock().map_err(|e| e.to_string())?;
            guard.pending_proposal = Some(next.clone());
            guard.ai_thinking = ai_thinking.clone();
            guard.ai_status = if used_fallback {
                "fallback".to_string()
            } else {
                "ready".to_string()
            };
            guard.clone()
        };
        let _ = sqlite::log_event(
            &state.db_path,
            if used_fallback { "WARN" } else { "INFO" },
            kind.as_str(),
            &format!(
                "HITL đề xuất Rev #{} chờ duyệt: {}",
                next.rev, next.analysis_vi
            ),
            None,
        );
        if let Some(a) = app {
            let _ = a.emit("tradewire://state", snapshot_to_emit);
        }
        return Ok(next);
    }

    // AUTO_PILOT or explicit user-initiated Compose: bump epoch, clear pending_proposal, persist & sync.
    state.mutation_epoch.fetch_add(1, Ordering::SeqCst);
    {
        if let Ok(mut guard) = state.inner.lock() {
            guard.pending_proposal = None;
            guard.ai_thinking = ai_thinking;
        }
    }
    persist_and_sync(app, state, &next, kind.as_str(), used_fallback)?;

    // In AUTO_PILOT mode, automatically place the composed grid via MT5 MCP when no grid is open yet.
    if mode_snapshot == "AUTO_PILOT"
        && !next.hold_grid
        && open_lots < guardrails::ALARM_OPEN_LOTS
        && llm_base_url_override.is_none()
    {
        if let Some((ref mcp_url, ref mcp_tok)) = mcp_cfg {
            auto_execute_composed_grid(app, state, mcp_url, mcp_tok, &next, live_bid).await;
        }
    }

    Ok(next)
}

pub fn decide_auto_trade_side(strategy: &StrategyContract, bid: f64) -> Option<&'static str> {
    if strategy.hold_grid {
        return None;
    }
    match (&strategy.buy_zone, &strategy.sell_zone) {
        (Some(_), None) => Some("buy"),
        (None, Some(_)) => Some("sell"),
        (Some(bz), Some(sz)) => {
            if bid <= 0.0 {
                return Some("buy");
            }
            let b_mid = (bz.low + bz.high) / 2.0;
            let s_mid = (sz.low + sz.high) / 2.0;
            if (bid - b_mid).abs() <= (bid - s_mid).abs() {
                Some("buy")
            } else {
                Some("sell")
            }
        }
        (None, None) => None,
    }
}

async fn auto_execute_composed_grid(
    app: Option<&AppHandle>,
    state: &AppState,
    mcp_url: &str,
    mcp_token: &str,
    strategy: &StrategyContract,
    live_bid: f64,
) {
    let Some(side) = decide_auto_trade_side(strategy, live_bid) else {
        return;
    };
    let Ok(client) = crate::mt5::mcp_client::Mt5McpClient::new(mcp_url, mcp_token) else {
        return;
    };
    let daily_goal_cents = state
        .settings
        .lock()
        .map(|s| s.daily_goal_cents)
        .unwrap_or(200);

    let (snap, existing_pos, existing_ord) = match client
        .fetch_snapshot_with_orders(&strategy.symbol, daily_goal_cents)
        .await
    {
        Ok((snap, _, _, pos, ord)) => (snap, pos, ord),
        Err(_) => return,
    };

    if !existing_pos.is_empty() || !existing_ord.is_empty() {
        let _ = sqlite::log_event(
            &state.db_path,
            "INFO",
            "AUTO_TRADE",
            &format!(
                "AUTO_PILOT bỏ qua đặt lưới mới trên {} vì đã có {} lệnh mở / {} lệnh chờ.",
                strategy.symbol,
                existing_pos.len(),
                existing_ord.len()
            ),
            None,
        );
        return;
    }

    let mut ref_price = if snap.bid > 0.0 {
        snap.bid
    } else if live_bid > 0.0 {
        live_bid
    } else {
        0.0
    };
    if ref_price <= 0.0 {
        if let Ok(bars) = client.get_compact_candles(&strategy.symbol, "M1", 4, 5).await {
            if let Some(last) = bars.last() {
                ref_price = last.4;
            }
        }
    }
    if ref_price <= 0.0 {
        return;
    }

    let sl_pips = strategy
        .sl_pips
        .unwrap_or_else(|| (strategy.takeprofit * 2).clamp(60, 300));
    let anchor_price = if side == "buy" {
        strategy.buy_zone.as_ref().map(|z| z.high)
    } else {
        strategy.sell_zone.as_ref().map(|z| z.low)
    };

    match client
        .place_grid_orders(
            &strategy.symbol,
            side,
            strategy.volume,
            strategy.multiplier,
            3,
            strategy.distance,
            sl_pips,
            strategy.takeprofit,
            snap.digits,
            ref_price,
            anchor_price,
        )
        .await
    {
        Ok(res) => {
            let _ = sqlite::log_event(
                &state.db_path,
                "INFO",
                "AUTO_TRADE",
                &format!("AUTO_PILOT Compose Rev #{}: {}", strategy.rev, res.message),
                None,
            );
            if let Some(a) = app {
                refresh_state_after_trade(a, state, &client, &strategy.symbol, daily_goal_cents)
                    .await;
            }
        }
        Err(e) => {
            let _ = sqlite::log_event(
                &state.db_path,
                "WARN",
                "AUTO_TRADE",
                &format!(
                    "AUTO_PILOT đặt lưới thất bại trên {}: {}",
                    strategy.symbol, e
                ),
                None,
            );
        }
    }
}

fn enforce_pre_news_floor_immediately(
    app: Option<&AppHandle>,
    state: &AppState,
) -> Result<(), String> {
    let maybe_next = {
        let mut guard = state.inner.lock().map_err(|e| e.to_string())?;
        let now_utc = Utc::now().timestamp();
        let active = guard
            .next_news
            .as_ref()
            .is_some_and(|n| inputs::is_pre_news_window(n.event_time_utc, now_utc));

        if let Some(ev) = guard.next_news.clone() {
            guard.strategy.news_guard = Some(NewsGuard {
                title: ev.title,
                impact: ev.impact,
                event_time_utc: ev.event_time_utc,
                pre_news_active: active,
                min_distance: 120,
            });
        }

        if active && guard.strategy.distance < guardrails::PRE_NEWS_MIN_DISTANCE {
            let mut s = guard.strategy.clone();
            s.rev += 1;
            s.updated_at = Utc::now().to_rfc3339();
            let equity = guard.account.equity;
            let open_lots = guard.account.open_lots;
            guardrails::enforce_guardrails_with_context(&mut s, equity, open_lots, None);
            Some(s)
        } else {
            None
        }
    };

    if let Some(next) = maybe_next {
        state.mutation_epoch.fetch_add(1, Ordering::SeqCst);
        persist_and_sync(app, state, &next, TriggerKind::PreNews.as_str(), false)?;
    }
    Ok(())
}

pub fn execute_set_mode(
    app: Option<&AppHandle>,
    state: &AppState,
    mode: &str,
) -> Result<StrategyContract, String> {
    let normalized_mode = match mode.trim().to_uppercase().as_str() {
        "HITL" => "HITL".to_string(),
        "MANUAL" => "MANUAL".to_string(),
        _ => "AUTO_PILOT".to_string(),
    };

    state.mutation_epoch.fetch_add(1, Ordering::SeqCst);
    if let Ok(mut q) = state.trigger_queue.lock() {
        q.clear_lower_priority_than(TriggerKind::Manual);
    }

    let (mut next, equity, open_lots) = {
        let mut guard = state.inner.lock().map_err(|e| e.to_string())?;
        guard.pending_proposal = None;
        guard.strategy.mode = normalized_mode.clone();
        guard.strategy.rev += 1;
        guard.strategy.updated_at = Utc::now().to_rfc3339();
        guard.strategy.analysis_vi = if normalized_mode == "MANUAL" {
            "Đã chuyển sang chế độ MANUAL. Tạm dừng AI tự động, giữ nguyên vùng vẽ hiện tại trên MT5."
                .to_string()
        } else if normalized_mode == "HITL" {
            "Đã chuyển sang chế độ HITL (AI đề xuất, bạn duyệt).".to_string()
        } else {
            "Đã chuyển sang chế độ AUTO_PILOT.".to_string()
        };
        (
            guard.strategy.clone(),
            guard.account.equity,
            guard.account.open_lots,
        )
    };

    guardrails::enforce_guardrails_with_context(&mut next, equity, open_lots, None);
    persist_and_sync(app, state, &next, TriggerKind::Manual.as_str(), false)?;
    Ok(next)
}

pub fn run_hold_grid(
    app: &AppHandle,
    state: &AppState,
    trigger: &str,
) -> Result<StrategyContract, String> {
    let kind = match trigger.to_uppercase().as_str() {
        "ALARM" => TriggerKind::Alarm,
        "PRE_NEWS" => TriggerKind::PreNews,
        "KEYFRAME" => TriggerKind::Keyframe,
        _ => TriggerKind::Manual,
    };
    execute_hold_grid(Some(app), state, kind, "Kích hoạt HOLD_GRID bảo vệ vốn.")
}

pub fn execute_hold_grid(
    app: Option<&AppHandle>,
    state: &AppState,
    kind: TriggerKind,
    reason_vi: &str,
) -> Result<StrategyContract, String> {
    state.mutation_epoch.fetch_add(1, Ordering::SeqCst);
    if let Ok(mut q) = state.trigger_queue.lock() {
        q.clear_lower_priority_than(kind);
    }

    let (mut next, equity, open_lots) = {
        let mut guard = state.inner.lock().map_err(|e| e.to_string())?;
        guard.pending_proposal = None;
        (
            guard.strategy.clone(),
            guard.account.equity,
            guard.account.open_lots,
        )
    };

    next.rev += 1;
    next.hold_grid = true;
    next.analysis_vi = if kind == TriggerKind::Alarm {
        format!(
            "ALARM_0.51 ({}): xóa cả 2 zone trên MT5, nới distance = 2000, khóa TP = 20 pips.",
            reason_vi
        )
    } else {
        "Đã kích hoạt HOLD_GRID khẩn cấp: xóa cả 2 zone trên MT5, nới distance = 2000, khóa TP = 20 pips để bảo vệ vốn.".to_string()
    };
    next.updated_at = Utc::now().to_rfc3339();
    guardrails::enforce_guardrails_with_context(&mut next, equity, open_lots, None);

    persist_and_sync(app, state, &next, kind.as_str(), false)?;
    Ok(next)
}

pub fn execute_approve_proposal(
    app: Option<&AppHandle>,
    state: &AppState,
) -> Result<StrategyContract, String> {
    let (mut proposal, current_rev, equity, open_lots, avg_buy, avg_sell) = {
        let mut guard = state.inner.lock().map_err(|e| e.to_string())?;
        let Some(p) = guard.pending_proposal.take() else {
            return Err("Không có đề xuất HITL nào đang chờ duyệt.".to_string());
        };
        (
            p,
            guard.strategy.rev,
            guard.account.equity,
            guard.account.open_lots,
            guard.account.avg_buy,
            guard.account.avg_sell,
        )
    };

    state.mutation_epoch.fetch_add(1, Ordering::SeqCst);
    proposal.rev = proposal.rev.max(current_rev + 1);
    proposal.avg_buy = avg_buy;
    proposal.avg_sell = avg_sell;
    proposal.updated_at = Utc::now().to_rfc3339();
    guardrails::enforce_guardrails_with_context(&mut proposal, equity, open_lots, None);

    persist_and_sync(app, state, &proposal, "COMPOSE", false)?;
    Ok(proposal)
}

pub fn execute_reject_proposal(
    app: Option<&AppHandle>,
    state: &AppState,
) -> Result<CockpitState, String> {
    let snapshot = {
        let mut guard = state.inner.lock().map_err(|e| e.to_string())?;
        guard.pending_proposal = None;
        guard.ai_status = "ready".to_string();
        guard.clone()
    };

    let _ = sqlite::log_event(
        &state.db_path,
        "INFO",
        "SYSTEM",
        "Người dùng đã bỏ qua đề xuất HITL.",
        None,
    );

    if let Some(a) = app {
        let _ = a.emit("tradewire://state", snapshot.clone());
    }
    Ok(snapshot)
}

pub fn persist_and_sync(
    app: Option<&AppHandle>,
    state: &AppState,
    strategy: &StrategyContract,
    trigger_kind: &str,
    used_fallback: bool,
) -> Result<(), String> {
    let snapshot_to_emit = {
        let mut guard = state.inner.lock().map_err(|e| e.to_string())?;
        guard.strategy = strategy.clone();
        guard.ai_status = if used_fallback {
            "fallback".to_string()
        } else {
            "ready".to_string()
        };
        guard.clone()
    };

    let _ = sqlite::save_strategy(&state.db_path, strategy, trigger_kind);
    let _ = sqlite::log_event(
        &state.db_path,
        if used_fallback { "WARN" } else { "INFO" },
        trigger_kind,
        &format!("Rev #{}: {}", strategy.rev, strategy.analysis_vi),
        None,
    );
    for kf in &strategy.keyframes {
        let _ = sqlite::upsert_keyframe(&state.db_path, &strategy.login, kf);
    }

    if let Ok(dir_opt) = state.mt5_files_dir.lock() {
        if let Some(dir) = dir_opt.as_ref() {
            let _ = bridge::write_strategy_atomic(dir, strategy);
        }
    }

    if let Some(a) = app {
        let _ = a.emit("tradewire://state", snapshot_to_emit);
    }
    Ok(())
}

#[tauri::command]
pub fn get_settings_autofill(
    state: State<'_, AppState>,
) -> Result<crate::config::SettingsAutoFill, String> {
    let saved = sqlite::load_settings(&state.db_path).ok().flatten();
    let current = state.inner.lock().map_err(|e| e.to_string())?.clone();
    let env_key = std::env::var("GEMINI_API_KEY").ok();
    let env_model = std::env::var("TRADEWIRE_GEMINI_MODEL").ok();

    let detected_instances: Vec<crate::config::DetectedMt5Dto> =
        crate::mt5::detector::detect_mt5_instances()
            .iter()
            .map(crate::config::DetectedMt5Dto::from)
            .collect();

    let active_data_folder = state
        .mt5_files_dir
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .and_then(|p| p.parent().and_then(|f| f.parent()).and_then(|m| m.parent()).map(|d| d.to_string_lossy().to_string()));

    Ok(crate::config::resolve_autofill_with_env(
        saved.as_ref(),
        &current,
        env_key.as_deref(),
        env_model.as_deref(),
        detected_instances,
        active_data_folder,
    ))
}

#[tauri::command]
pub fn scan_mt5_instances() -> Result<Vec<crate::config::DetectedMt5Dto>, String> {
    Ok(crate::mt5::detector::detect_mt5_instances()
        .iter()
        .map(crate::config::DetectedMt5Dto::from)
        .collect())
}

#[tauri::command]
pub fn save_settings(
    mut settings: crate::config::AppSettings,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<crate::config::SettingsAutoFill, String> {
    settings.sanitize();
    sqlite::save_settings(&state.db_path, &settings).map_err(|e| e.to_string())?;

    if let Ok(mut cfg) = state.settings.lock() {
        *cfg = settings.clone();
    }

    // Apply live safe properties to current AppState & Cockpit.
    let updated_snapshot = {
        let mut guard = state.inner.lock().map_err(|e| e.to_string())?;
        guard.ai_provider = settings.ai_provider.clone();
        guard.strategy.symbol = settings.symbol.clone();
        guard.strategy.mode_ea = settings.mode_ea.clone();
        guard.strategy.volume = settings.volume;
        guard.strategy.multiplier = settings.multiplier;
        guard.strategy.stoploss = settings.stoploss_cents;
        guard.strategy.btc_reserve_lock = settings.btc_reserve_lock;
        guard.strategy.ai_model = active_model_for_settings(&settings);
        guard.account.daily_goal_cents = settings.daily_goal_cents;
        guard.clone()
    };

    // If user linked a valid manual/instance folder, immediately inject resources and update pointer.
    let instances = crate::mt5::detector::detect_mt5_instances();
    if let Some(target_folder) = crate::config::select_target_data_folder(&settings, &instances) {
        if target_folder.is_dir() {
            let res_dir = crate::resolve_resources_dir(&app);
            let _ = crate::mt5::injector::inject_resources(&res_dir, &target_folder);
            let new_bridge = bridge::bridge_dir(&target_folder);
            let _ = std::fs::create_dir_all(&new_bridge);
            if let Ok(mut dir_guard) = state.mt5_files_dir.lock() {
                *dir_guard = Some(new_bridge);
            }
        }
    }

    // Redact API key & MCP token from logs.
    let key_note = if settings.gemini_api_key.is_some() {
        "API key: [REDACTED]"
    } else {
        "API key: chưa đặt"
    };
    let mcp_note = if settings.mcp_enabled && settings.mcp_auth_token.is_some() {
        "MCP: enabled [TOKEN REDACTED]"
    } else if settings.mcp_enabled {
        "MCP: enabled (no token)"
    } else {
        "MCP: off"
    };
    let _ = sqlite::log_event(
        &state.db_path,
        "INFO",
        "SETTINGS",
        &format!(
            "Đã lưu cấu hình: mode={}, model={}, symbol={}, vol={}, mult={}, sl={}c, link={}, {}, {}",
            settings.ai_provider,
            active_model_for_settings(&settings),
            settings.symbol,
            settings.volume,
            settings.multiplier,
            settings.stoploss_cents,
            settings.mt5_link_mode,
            key_note,
            mcp_note
        ),
        None,
    );

    let _ = app.emit("tradewire://state", updated_snapshot);

    let env_key = std::env::var("GEMINI_API_KEY").ok();
    let env_model = std::env::var("TRADEWIRE_GEMINI_MODEL").ok();
    let current = state.inner.lock().map_err(|e| e.to_string())?.clone();
    let active_data_folder = state
        .mt5_files_dir
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .and_then(|p| p.parent().and_then(|f| f.parent()).and_then(|m| m.parent()).map(|d| d.to_string_lossy().to_string()));

    Ok(crate::config::resolve_autofill_with_env(
        Some(&settings),
        &current,
        env_key.as_deref(),
        env_model.as_deref(),
        instances.iter().map(crate::config::DetectedMt5Dto::from).collect(),
        active_data_folder,
    ))
}

#[tauri::command]
pub async fn test_llm_key(
    api_key: String,
    model: String,
    provider: Option<String>,
    base_url: Option<String>,
) -> Result<crate::config::LlmTestResult, String> {
    let prov = provider.as_deref().unwrap_or("gemini");
    Ok(llm::test_provider_connection(prov, base_url.as_deref(), &api_key, &model).await)
}

#[tauri::command]
pub async fn test_mcp_connection(
    url: String,
    token: String,
    target_symbol: Option<String>,
) -> Result<crate::mt5::mcp_client::McpTestResult, String> {
    let client = crate::mt5::mcp_client::Mt5McpClient::new(url, token)
        .map_err(|e| e.to_string())?;
    let sym = target_symbol
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("XAUUSD");
    Ok(client.test_connection(sym).await)
}

#[tauri::command]
pub fn inject_mt5_now(
    data_folder: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let target = PathBuf::from(data_folder.trim());
    if !target.is_dir() {
        return Err("Thư mục MT5 Data Folder không tồn tại.".to_string());
    }
    let res_dir = crate::resolve_resources_dir(&app);
    let report =
        crate::mt5::injector::inject_resources(&res_dir, &target).map_err(|e| e.to_string())?;
    let bdir = bridge::bridge_dir(&target);
    let _ = std::fs::create_dir_all(&bdir);
    if let Ok(mut g) = state.mt5_files_dir.lock() {
        *g = Some(bdir);
    }
    Ok(format!(
        "Đã inject {} file (bỏ qua {}).",
        report.copied_files.len(),
        report.skipped_files.len()
    ))
}

#[tauri::command]
pub fn add_keyframe(
    trigger_type: String,
    price: Option<f64>,
    time_utc: Option<String>,
    action: String,
    note: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<StrategyContract, String> {
    let norm_trigger = if trigger_type == "time_reached" {
        "time_reached".to_string()
    } else {
        "price_cross".to_string()
    };
    let norm_action = match action.trim().to_uppercase().as_str() {
        "BUY" => "BUY",
        "HOLD" => "HOLD",
        "COMPOSE" => "COMPOSE",
        _ => "SELL",
    }
    .to_string();

    if norm_trigger == "price_cross" && !price.is_some_and(|p| p.is_finite() && p > 0.0) {
        return Err("Giá keyframe phải là số dương.".to_string());
    }
    if norm_trigger == "time_reached"
        && time_utc.as_deref().is_none_or(|t| t.trim().is_empty())
    {
        return Err("Thời gian UTC keyframe không được để trống.".to_string());
    }

    state.mutation_epoch.fetch_add(1, Ordering::SeqCst);
    let next = {
        let mut guard = state.inner.lock().map_err(|e| e.to_string())?;
        let rev = guard.strategy.rev + 1;
        let kf = crate::state::Keyframe {
            id: format!("kf-user-{}-{}", rev, Utc::now().timestamp_millis() % 100_000),
            trigger_type: norm_trigger,
            price: if price.is_some_and(|p| p > 0.0) { price } else { None },
            time_utc: time_utc.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()),
            action: norm_action.clone(),
            note: note.trim().to_string(),
            status: "PENDING".to_string(),
        };
        guard.strategy.rev = rev;
        guard.strategy.keyframes.push(kf);
        guard.strategy.updated_at = Utc::now().to_rfc3339();
        guard.strategy.clone()
    };

    persist_and_sync(Some(&app), state.inner(), &next, "KEYFRAME", false)?;
    Ok(next)
}

#[tauri::command]
pub fn delete_keyframe(
    id: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<StrategyContract, String> {
    state.mutation_epoch.fetch_add(1, Ordering::SeqCst);
    let next = {
        let mut guard = state.inner.lock().map_err(|e| e.to_string())?;
        let before = guard.strategy.keyframes.len();
        guard.strategy.keyframes.retain(|k| k.id != id);
        if guard.strategy.keyframes.len() == before {
            return Ok(guard.strategy.clone());
        }
        guard.strategy.rev += 1;
        guard.strategy.updated_at = Utc::now().to_rfc3339();
        guard.strategy.clone()
    };

    persist_and_sync(Some(&app), state.inner(), &next, "KEYFRAME", false)?;
    Ok(next)
}

fn build_mcp_client_from_state(
    state: &AppState,
) -> Result<(crate::mt5::mcp_client::Mt5McpClient, String, Option<i32>, f64, i32), String> {
    let cfg = state
        .settings
        .lock()
        .map(|g| g.clone())
        .map_err(|e| e.to_string())?;
    let token = cfg
        .mcp_auth_token
        .clone()
        .or_else(|| std::env::var("MT5_MCP_TOKEN").ok())
        .unwrap_or_default();
    if token.trim().is_empty() {
        return Err("Chưa cấu hình MT5 MCP token trong Settings.".to_string());
    }
    let client = crate::mt5::mcp_client::Mt5McpClient::new(&cfg.mcp_terminal_url, &token)
        .map_err(|e| e.to_string())?;
    let (symbol, digits, bid) = state
        .inner
        .lock()
        .map(|g| {
            let sym = if !g.account.symbol.trim().is_empty() {
                g.account.symbol.clone()
            } else {
                g.strategy.symbol.clone()
            };
            let fallback_bid = if g.account.bid > 0.0 {
                g.account.bid
            } else {
                g.h1_candles.last().map(|c| c.4).unwrap_or(0.0)
            };
            (sym, g.account.digits, fallback_bid)
        })
        .map_err(|e| e.to_string())?;
    Ok((client, symbol, digits, bid, cfg.daily_goal_cents))
}

async fn refresh_state_after_trade(
    app: &AppHandle,
    state: &AppState,
    client: &crate::mt5::mcp_client::Mt5McpClient,
    fallback_symbol: &str,
    daily_goal_cents: i32,
) {
    if let Ok((mut snap, ea_attached, overlay_attached, positions, orders)) = client
        .fetch_snapshot_with_orders(fallback_symbol, daily_goal_cents)
        .await
    {
        let payload = state.inner.lock().ok().map(|mut s| {
            if snap.bid <= 0.0 {
                if let Some(last_close) = s.h1_candles.last().map(|c| c.4) {
                    snap.bid = last_close;
                    snap.ask = last_close;
                }
            }
            s.account = snap;
            s.mt5_detected = true;
            s.ea_attached = ea_attached;
            s.account.overlay_attached = overlay_attached;
            s.open_positions = positions;
            s.pending_orders = orders;
            s.clone()
        });
        if let Some(p) = payload {
            let _ = app.emit("tradewire://state", p);
        }
    }
}

#[tauri::command]
pub async fn place_single_order(
    side: String,
    volume: f64,
    price: Option<f64>,
    sl_pips: Option<i32>,
    tp_pips: Option<i32>,
    comment: Option<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<crate::mt5::mcp_client::TradeActionResult, String> {
    let (client, symbol, digits, mut ref_price, daily_goal_cents) =
        build_mcp_client_from_state(state.inner())?;
    if ref_price <= 0.0 {
        if let Ok(bars) = client.get_compact_candles(&symbol, "M1", 4, 5).await {
            if let Some(last) = bars.last() {
                ref_price = last.4;
            }
        }
    }
    let note = comment.unwrap_or_else(|| "TW_LIM_SINGLE".to_string());
    let res = client
        .place_limit_order(
            &symbol,
            &side,
            volume,
            price,
            sl_pips.unwrap_or(100),
            tp_pips.unwrap_or(50),
            digits,
            ref_price,
            &note,
        )
        .await
        .map_err(|e| e.to_string())?;
    let _ = sqlite::log_event(&state.db_path, "INFO", "TRADE", &res.message, None);
    refresh_state_after_trade(&app, state.inner(), &client, &symbol, daily_goal_cents).await;
    Ok(res)
}

#[tauri::command]
pub async fn place_grid_orders(
    side: String,
    volume: f64,
    multiplier: f64,
    levels: usize,
    distance_pips: i32,
    sl_pips: Option<i32>,
    tp_pips: Option<i32>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<crate::mt5::mcp_client::TradeActionResult, String> {
    let (client, symbol, digits, mut ref_price, daily_goal_cents) =
        build_mcp_client_from_state(state.inner())?;
    if ref_price <= 0.0 {
        if let Ok(bars) = client.get_compact_candles(&symbol, "M1", 4, 5).await {
            if let Some(last) = bars.last() {
                ref_price = last.4;
            }
        }
    }
    let res = client
        .place_grid_orders(
            &symbol,
            &side,
            volume,
            multiplier,
            levels,
            distance_pips,
            sl_pips.unwrap_or(100),
            tp_pips.unwrap_or(50),
            digits,
            ref_price,
            None,
        )
        .await
        .map_err(|e| e.to_string())?;
    let _ = sqlite::log_event(&state.db_path, "INFO", "TRADE", &res.message, None);
    refresh_state_after_trade(&app, state.inner(), &client, &symbol, daily_goal_cents).await;
    Ok(res)
}

#[tauri::command]
pub async fn close_single_position(
    ticket: String,
    symbol: Option<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<crate::mt5::mcp_client::TradeActionResult, String> {
    let (client, active_symbol, _digits, _bid, daily_goal_cents) =
        build_mcp_client_from_state(state.inner())?;
    let sym = symbol
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(active_symbol);
    let res = client
        .close_single_position(&sym, &ticket)
        .await
        .map_err(|e| e.to_string())?;
    let _ = sqlite::log_event(&state.db_path, "INFO", "TRADE", &res.message, None);
    refresh_state_after_trade(&app, state.inner(), &client, &sym, daily_goal_cents).await;
    Ok(res)
}

#[tauri::command]
pub async fn delete_pending_order(
    ticket: String,
    symbol: Option<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<crate::mt5::mcp_client::TradeActionResult, String> {
    let (client, active_symbol, _digits, _bid, daily_goal_cents) =
        build_mcp_client_from_state(state.inner())?;
    let sym = symbol
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(active_symbol);
    let res = client
        .delete_pending_order(&sym, &ticket)
        .await
        .map_err(|e| e.to_string())?;
    let _ = sqlite::log_event(&state.db_path, "INFO", "TRADE", &res.message, None);
    refresh_state_after_trade(&app, state.inner(), &client, &sym, daily_goal_cents).await;
    Ok(res)
}

#[tauri::command]
pub async fn close_symbol_grid(
    symbol: Option<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<crate::mt5::mcp_client::TradeActionResult, String> {
    let (client, active_symbol, _digits, _bid, daily_goal_cents) =
        build_mcp_client_from_state(state.inner())?;
    let sym = symbol
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(active_symbol);
    let res = client
        .close_symbol_grid(&sym)
        .await
        .map_err(|e| e.to_string())?;
    let _ = sqlite::log_event(&state.db_path, "INFO", "TRADE", &res.message, None);
    refresh_state_after_trade(&app, state.inner(), &client, &sym, daily_goal_cents).await;
    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::PriceZone;

    #[test]
    fn decide_auto_trade_side_respects_hold_grid_and_nearest_zone() {
        let mut s = CockpitState::default().strategy;
        s.hold_grid = true;
        s.buy_zone = Some(PriceZone { low: 3590.0, high: 3592.0 });
        assert_eq!(decide_auto_trade_side(&s, 3591.0), None);

        s.hold_grid = false;
        s.sell_zone = None;
        assert_eq!(decide_auto_trade_side(&s, 3591.0), Some("buy"));

        s.buy_zone = None;
        s.sell_zone = Some(PriceZone { low: 3600.0, high: 3604.0 });
        assert_eq!(decide_auto_trade_side(&s, 3602.0), Some("sell"));

        s.buy_zone = Some(PriceZone { low: 3588.0, high: 3590.0 });
        assert_eq!(decide_auto_trade_side(&s, 3591.0), Some("buy"));
        assert_eq!(decide_auto_trade_side(&s, 3601.0), Some("sell"));

        s.buy_zone = None;
        s.sell_zone = None;
        assert_eq!(decide_auto_trade_side(&s, 3595.0), None);
    }
}
