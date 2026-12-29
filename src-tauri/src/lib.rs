pub mod commands;
pub mod composer;
pub mod config;
pub mod db;
pub mod input;
pub mod mt5;
pub mod output;
pub mod processing;
pub mod state;

use chrono::{DateTime, Utc};
use composer::guardrails;
use composer::inputs;
use composer::triggers::TriggerKind;
use mt5::bridge::{self, BridgeEvent, BridgeWatcherHandle};
use state::{AppState, NewsGuard, StrategyContract};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

pub fn resolve_db_path(app: &AppHandle) -> PathBuf {
    // In local development (repo root or src-tauri CWD), keep using data/tradewire.db.
    if cfg!(debug_assertions)
        && (Path::new("Cargo.toml").is_file()
            || Path::new("src-tauri/Cargo.toml").is_file()
            || Path::new("data").is_dir())
    {
        return PathBuf::from("data").join("tradewire.db");
    }

    if let Ok(local_dir) = app.path().app_local_data_dir() {
        return local_dir.join("tradewire.db");
    }

    PathBuf::from("data").join("tradewire.db")
}

pub fn resolve_resources_dir(app: &AppHandle) -> PathBuf {
    if let Ok(res_dir) = app.path().resource_dir() {
        let nested = res_dir.join("resources");
        if nested.join("TradeWire.tpl").is_file() || nested.join("TradeWire_EA.ex5").is_file() {
            return nested;
        }
        if res_dir.join("TradeWire.tpl").is_file() || res_dir.join("TradeWire_EA.ex5").is_file() {
            return res_dir;
        }
    }

    for candidate in ["resources", "src-tauri/resources"] {
        let p = PathBuf::from(candidate);
        if p.join("TradeWire.tpl").is_file() || p.join("TradeWire_EA.ex5").is_file() {
            return p;
        }
    }

    PathBuf::from("resources")
}

/// Hydrates `state.inner.strategy` for `login` using `max(sqlite_rev, disk_rev, 105)`
/// BEFORE any `strategy_<login>.json` write so restarts never regress `rev`.
/// Returns `true` if `strategy_<login>.json` was missing or behind the hydrated revision.
pub fn hydrate_strategy_for_login(
    state: &AppState,
    files_dir: Option<&Path>,
    login: &str,
) -> bool {
    let sqlite_latest = db::sqlite::load_latest_strategy(&state.db_path, login)
        .ok()
        .flatten();
    let sqlite_max_rev = db::sqlite::load_max_rev(&state.db_path, login).unwrap_or(0);
    let disk_latest = files_dir.and_then(|dir| bridge::read_strategy_file(dir, login).ok().flatten());

    let disk_rev = disk_latest.as_ref().map(|s| s.rev).unwrap_or(0);
    let sqlite_rev = sqlite_latest
        .as_ref()
        .map(|s| s.rev.max(sqlite_max_rev))
        .unwrap_or(sqlite_max_rev);

    let mut guard = match state.inner.lock() {
        Ok(g) => g,
        Err(_) => return false,
    };

    let mem_rev = if guard.strategy.login == login {
        guard.strategy.rev
    } else {
        0
    };

    let target_rev = sqlite_rev.max(disk_rev).max(mem_rev).max(105);

    let mut chosen: StrategyContract = match (sqlite_latest, disk_latest) {
        (Some(sq), Some(dk)) => {
            if dk.rev > sq.rev {
                dk
            } else {
                sq
            }
        }
        (Some(sq), None) => sq,
        (None, Some(dk)) => dk,
        (None, None) => guard.strategy.clone(),
    };

    chosen.login = login.to_string();
    chosen.rev = target_rev;
    chosen.avg_buy = guard.account.avg_buy;
    chosen.avg_sell = guard.account.avg_sell;
    guardrails::enforce_guardrails_with_context(
        &mut chosen,
        guard.account.equity,
        guard.account.open_lots,
        None,
    );

    guard.strategy = chosen;
    disk_rev < target_rev
}

/// Evaluates `price_cross` keyframes when price crosses from `prev_bid` to `bid`.
/// Marks hit keyframes as `HIT`, persists to SQLite, and returns the first triggered action.
pub fn evaluate_price_cross_keyframes(
    db_path: &Path,
    state: &mut state::CockpitState,
    prev_bid: f64,
    bid: f64,
) -> Option<String> {
    if prev_bid <= 0.0 || bid <= 0.0 || prev_bid == bid {
        return None;
    }
    let mut hit_action: Option<String> = None;
    let login = state.strategy.login.clone();
    for kf in state.strategy.keyframes.iter_mut() {
        if kf.status != "PENDING" || kf.trigger_type != "price_cross" {
            continue;
        }
        if let Some(p) = kf.price {
            if (prev_bid - p) * (bid - p) <= 0.0 {
                kf.status = "HIT".to_string();
                let _ = db::sqlite::log_hit(db_path, &kf.id, Some(bid));
                let _ = db::sqlite::upsert_keyframe(db_path, &login, kf);
                if hit_action.is_none() {
                    hit_action = Some(kf.action.clone());
                }
            }
        }
    }
    hit_action
}

/// Evaluates `time_reached` keyframes against `now`. Marks any hit keyframe as `HIT`,
/// logs to SQLite, and returns the first triggered action (if any).
pub fn evaluate_time_reached_keyframes(
    state: &AppState,
    now: DateTime<Utc>,
) -> Option<String> {
    let mut hit_action: Option<String> = None;
    let mut guard = state.inner.lock().ok()?;
    let login = guard.strategy.login.clone();

    for kf in guard.strategy.keyframes.iter_mut() {
        if kf.status != "PENDING" || kf.trigger_type != "time_reached" {
            continue;
        }
        let Some(ref time_str) = kf.time_utc else {
            continue;
        };
        if let Ok(target_dt) = DateTime::parse_from_rfc3339(time_str) {
            if now >= target_dt.with_timezone(&Utc) {
                kf.status = "HIT".to_string();
                let _ = db::sqlite::log_hit(&state.db_path, &kf.id, None);
                let _ = db::sqlite::upsert_keyframe(&state.db_path, &login, kf);
                if hit_action.is_none() {
                    hit_action = Some(kf.action.clone());
                }
            }
        }
    }

    hit_action
}

fn refresh_news_from_disk(state: &AppState, files_dir: &Path) -> Option<bool> {
    let now_utc = Utc::now().timestamp();
    let news_path = files_dir.join("news.json");
    let disk_news = inputs::load_next_news_from_file(&news_path, now_utc);
    let mut guard = state.inner.lock().ok()?;

    if let Some(ev) = disk_news {
        let active = inputs::is_pre_news_window(ev.event_time_utc, now_utc);
        let prev_active = guard
            .strategy
            .news_guard
            .as_ref()
            .is_some_and(|ng| ng.pre_news_active);
        guard.next_news = Some(ev.clone());
        guard.strategy.news_guard = Some(NewsGuard {
            title: ev.title,
            impact: ev.impact,
            event_time_utc: ev.event_time_utc,
            pre_news_active: active,
            min_distance: 120,
        });
        if active != prev_active {
            return Some(active);
        }
    } else if let Some(ref mut ev) = guard.next_news {
        if ev.event_time_utc > 0 {
            ev.seconds_until = ev.event_time_utc - now_utc;
            let active = inputs::is_pre_news_window(ev.event_time_utc, now_utc);
            let prev_active = guard
                .strategy
                .news_guard
                .as_ref()
                .is_some_and(|ng| ng.pre_news_active);
            if let Some(ref mut ng) = guard.strategy.news_guard {
                ng.pre_news_active = active;
            }
            if active != prev_active {
                return Some(active);
            }
        }
    }
    None
}

fn handle_bridge_event(
    event: BridgeEvent,
    watch_state: &AppState,
    watch_handle: &AppHandle,
    prev_bid: &mut Option<f64>,
    last_heartbeat: &Arc<Mutex<Option<Instant>>>,
    last_mcp_success: &Arc<Mutex<Option<Instant>>>,
) {
    match event {
        BridgeEvent::StateUpdated(snapshot) => {
            // Single-writer guard: when MCP is active and healthy (< 3s), do not let
            // omt_bridge overwrite state.account (prevents Daily Goal / symbol flickering).
            let mcp_is_primary = last_mcp_success
                .lock()
                .ok()
                .and_then(|g| *g)
                .is_some_and(|t| t.elapsed() < Duration::from_secs(3));
            if mcp_is_primary {
                return;
            }

            if let Ok(mut hb) = last_heartbeat.lock() {
                *hb = Some(Instant::now());
            }

            let login_changed = {
                watch_state
                    .inner
                    .lock()
                    .map(|s| s.strategy.login != snapshot.login)
                    .unwrap_or(false)
            };

            if login_changed {
                let dir_opt = watch_state
                    .mt5_files_dir
                    .lock()
                    .ok()
                    .and_then(|g| g.clone());
                let needs_write =
                    hydrate_strategy_for_login(watch_state, dir_opt.as_deref(), &snapshot.login);
                if needs_write {
                    if let Some(ref dir) = dir_opt {
                        if let Ok(s) = watch_state.inner.lock() {
                            let _ = bridge::write_strategy_atomic(dir, &s.strategy);
                        }
                    }
                }
            }

            // Hot-swap handler: when TradeWire_EA moves to a different symbol chart
            // (e.g. XAUUSDc -> BTCUSDc), immediately reset zones & regenerate
            // Resistance/Support keyframes for the new symbol.
            let apply_snapshot = |s: &mut state::CockpitState, snap: state::Mt5AccountSnapshot, ea_attached: bool, overlay_attached: bool| -> bool {
                let symbol_swapped = !s.strategy.symbol.is_empty()
                    && !snap.symbol.is_empty()
                    && s.strategy.symbol != snap.symbol;

                s.account = snap;
                s.mt5_detected = true;
                s.ea_attached = ea_attached;
                s.account.overlay_attached = overlay_attached;
                s.strategy.login = s.account.login.clone();
                s.strategy.symbol = s.account.symbol.clone();
                s.strategy.avg_buy = s.account.avg_buy;
                s.strategy.avg_sell = s.account.avg_sell;

                if symbol_swapped {
                    s.strategy.rev += 1;
                    s.strategy.buy_zone = None;
                    s.strategy.sell_zone = None;
                    s.strategy.keyframes.clear();
                    s.strategy.analysis_vi = format!(
                        "Đã hot-swap sang {}. Đã cập nhật balance, equity, PnL và tạo lại keyframes Trần/Đáy mới.",
                        s.strategy.symbol
                    );
                    s.strategy.updated_at = Utc::now().to_rfc3339();
                    let hint = s.account.bid;
                    guardrails::ensure_min_keyframes_for_price(&mut s.strategy, Some(hint));
                    return true;
                }
                false
            };

            let bid = snapshot.bid;
            let mut hit_action: Option<String> = None;
            let mut trigger_alarm = false;
            let swapped: bool;

            let emit_payload = {
                let mut s = match watch_state.inner.lock() {
                    Ok(g) => g,
                    Err(_) => return,
                };
                let ea_ok = snapshot.connected;
                let ovl_ok = snapshot.overlay_attached;
                swapped = apply_snapshot(&mut s, snapshot, ea_ok, ovl_ok);

                if s.account.open_lots >= guardrails::ALARM_OPEN_LOTS && !s.strategy.hold_grid {
                    trigger_alarm = true;
                }

                // Keyframe price_cross detection (trigger #4) — skip on hot-swap tick.
                if !swapped {
                    if let Some(prev) = *prev_bid {
                        hit_action = evaluate_price_cross_keyframes(
                            &watch_state.db_path,
                            &mut s,
                            prev,
                            bid,
                        );
                    }
                }
                s.clone()
            };

            if swapped {
                *prev_bid = Some(bid);
                if let Ok(dir_opt) = watch_state.mt5_files_dir.lock() {
                    if let Some(dir) = dir_opt.as_ref() {
                        let _ = bridge::write_strategy_atomic(dir, &emit_payload.strategy);
                    }
                }
            }

            *prev_bid = Some(bid);
            let _ = watch_handle.emit("tradewire://state", emit_payload);

            if trigger_alarm {
                let app = watch_handle.clone();
                let st = watch_state.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = commands::execute_hold_grid(
                        Some(&app),
                        &st,
                        TriggerKind::Alarm,
                        "open_lots >= 0.51",
                    );
                });
            } else if let Some(action) = hit_action {
                let app = watch_handle.clone();
                let st = watch_state.clone();
                tauri::async_runtime::spawn(async move {
                    let _ = commands::submit_compose(
                        Some(&app),
                        &st,
                        TriggerKind::Keyframe,
                        "KEYFRAME",
                        Some(&action),
                        false,
                        None,
                    )
                    .await;
                });
            }
        }
        BridgeEvent::AckUpdated(ack) => {
            if let Ok(mut s) = watch_state.inner.lock() {
                s.ack = Some(ack);
                let payload = s.clone();
                drop(s);
                let _ = watch_handle.emit("tradewire://state", payload);
            }
        }
        BridgeEvent::NewsUpdated => {
            let dir_opt = watch_state
                .mt5_files_dir
                .lock()
                .ok()
                .and_then(|g| g.clone());
            if let Some(ref dir) = dir_opt {
                let transition = refresh_news_from_disk(watch_state, dir);
                if let Ok(s) = watch_state.inner.lock() {
                    let _ = watch_handle.emit("tradewire://state", s.clone());
                }
                if transition.is_some() {
                    let app = watch_handle.clone();
                    let st = watch_state.clone();
                    tauri::async_runtime::spawn(async move {
                        let _ = commands::submit_compose(
                            Some(&app),
                            &st,
                            TriggerKind::PreNews,
                            "PRE_NEWS",
                            None,
                            false,
                            None,
                        )
                        .await;
                    });
                }
            }
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(move |app| {
            let db_path = resolve_db_path(app.handle());
            let _ = db::sqlite::init_db(&db_path);
            let app_state = state::AppState::new(db_path.clone());

            // Hydrate persisted settings before UI queries state or detector starts.
            if let Ok(Some(saved_cfg)) = db::sqlite::load_settings(&db_path) {
                if let Ok(mut cfg_guard) = app_state.settings.lock() {
                    *cfg_guard = saved_cfg.clone();
                }
                if let Ok(mut s) = app_state.inner.lock() {
                    s.ai_provider = saved_cfg.ai_provider.clone();
                    s.strategy.symbol = saved_cfg.symbol.clone();
                    s.strategy.mode_ea = saved_cfg.mode_ea.clone();
                    s.strategy.volume = saved_cfg.volume;
                    s.strategy.multiplier = saved_cfg.multiplier;
                    s.strategy.stoploss = saved_cfg.stoploss_cents;
                    s.strategy.btc_reserve_lock = saved_cfg.btc_reserve_lock;
                    s.account.daily_goal_cents = saved_cfg.daily_goal_cents;
                }
            }

            // Hydrate initial default login from SQLite if present before UI queries state.
            let initial_login = app_state
                .inner
                .lock()
                .map(|g| g.strategy.login.clone())
                .unwrap_or_else(|_| "184185280".to_string());
            let _ = hydrate_strategy_for_login(&app_state, None, &initial_login);

            app.manage(app_state.clone());

            let handle = app.handle().clone();
            let resources_dir = resolve_resources_dir(&handle);
            let last_heartbeat: Arc<Mutex<Option<Instant>>> = Arc::new(Mutex::new(None));
            let last_mcp_success: Arc<Mutex<Option<Instant>>> = Arc::new(Mutex::new(None));

            // Continuous 2s MT5 detector & clean watcher lifecycle loop.
            let det_state = app_state.clone();
            let det_handle = handle.clone();
            let det_hb = last_heartbeat.clone();
            let det_mcp_ok = last_mcp_success.clone();
            thread::spawn(move || {
                let mut watcher_handle: Option<BridgeWatcherHandle> = None;
                let mut active_data_folder: Option<PathBuf> = None;

                loop {
                    let instances = mt5::detector::detect_mt5_instances();
                    let cfg_snapshot = det_state
                        .settings
                        .lock()
                        .map(|g| g.clone())
                        .unwrap_or_default();
                    let target_folder =
                        config::select_target_data_folder(&cfg_snapshot, &instances);
                    if let Some(data_folder) = target_folder {
                        let files_dir = bridge::bridge_dir(&data_folder);

                        if active_data_folder.as_ref() != Some(&data_folder) {
                            // Cleanly stop & drop previous watcher before spawning a new one.
                            if let Some(mut old) = watcher_handle.take() {
                                old.stop();
                            }

                            let _ = std::fs::create_dir_all(&files_dir);
                            let _ = mt5::injector::inject_resources(&resources_dir, &data_folder);

                            if let Ok(mut dir_guard) = det_state.mt5_files_dir.lock() {
                                *dir_guard = Some(files_dir.clone());
                            }

                            // Read existing state.json / ack.json / news.json on disk immediately
                            // only when it matches the configured target symbol and MCP isn't primary.
                            let target_sym = cfg_snapshot.symbol.clone();
                            let mcp_active = det_mcp_ok
                                .lock()
                                .ok()
                                .and_then(|g| *g)
                                .is_some_and(|t| t.elapsed() < Duration::from_secs(3));
                            if let Ok(snapshot) = bridge::read_state_snapshot(&files_dir) {
                                if !mcp_active
                                    && mt5::mcp_client::symbol_matches(&snapshot.symbol, &target_sym)
                                {
                                    if let Ok(mut hb) = det_hb.lock() {
                                        *hb = Some(Instant::now());
                                    }
                                    let login = snapshot.login.clone();
                                    let needs_write = hydrate_strategy_for_login(
                                        &det_state,
                                        Some(&files_dir),
                                        &login,
                                    );
                                    if let Ok(mut s) = det_state.inner.lock() {
                                        s.account = snapshot;
                                        s.ea_attached = s.account.connected;
                                        s.strategy.avg_buy = s.account.avg_buy;
                                        s.strategy.avg_sell = s.account.avg_sell;
                                        if needs_write {
                                            let _ = bridge::write_strategy_atomic(&files_dir, &s.strategy);
                                        }
                                    }
                                }
                            } else {
                                let login = det_state
                                    .inner
                                    .lock()
                                    .map(|s| s.strategy.login.clone())
                                    .unwrap_or_else(|_| "184185280".to_string());
                                let needs_write = hydrate_strategy_for_login(
                                    &det_state,
                                    Some(&files_dir),
                                    &login,
                                );
                                if needs_write {
                                    if let Ok(s) = det_state.inner.lock() {
                                        let _ = bridge::write_strategy_atomic(&files_dir, &s.strategy);
                                    }
                                }
                            }

                            if let Ok(ack) = bridge::read_ack_status(&files_dir) {
                                if let Ok(mut s) = det_state.inner.lock() {
                                    s.ack = Some(ack);
                                }
                            }
                            let _ = refresh_news_from_disk(&det_state, &files_dir);

                            if let Ok(mut s) = det_state.inner.lock() {
                                s.mt5_detected = true;
                                let _ = det_handle.emit("tradewire://state", s.clone());
                            }

                            let watch_state = det_state.clone();
                            let watch_handle = det_handle.clone();
                            let watch_hb = det_hb.clone();
                            let watch_mcp_ok = det_mcp_ok.clone();
                            let mut prev_bid: Option<f64> = None;
                            if let Ok(new_watcher) =
                                bridge::watch_bridge_files(files_dir.clone(), move |ev| {
                                    handle_bridge_event(
                                        ev,
                                        &watch_state,
                                        &watch_handle,
                                        &mut prev_bid,
                                        &watch_hb,
                                        &watch_mcp_ok,
                                    );
                                })
                            {
                                watcher_handle = Some(new_watcher);
                            }

                            active_data_folder = Some(data_folder);
                        } else if let Ok(mut s) = det_state.inner.lock() {
                            if !s.mt5_detected {
                                s.mt5_detected = true;
                                let _ = det_handle.emit("tradewire://state", s.clone());
                            }
                        }
                    } else if active_data_folder.is_some() || watcher_handle.is_some() {
                        if let Some(mut old) = watcher_handle.take() {
                            old.stop();
                        }
                        active_data_folder = None;
                        if let Ok(mut dir_guard) = det_state.mt5_files_dir.lock() {
                            *dir_guard = None;
                        }
                        if let Ok(mut hb) = det_hb.lock() {
                            *hb = None;
                        }
                        if let Ok(mut s) = det_state.inner.lock() {
                            s.mt5_detected = false;
                            s.ea_attached = false;
                            s.account.connected = false;
                            s.account.overlay_attached = false;
                            let _ = det_handle.emit("tradewire://state", s.clone());
                        }
                    }

                    thread::sleep(Duration::from_secs(2));
                }
            });

            // Periodic 1s evaluator: heartbeat staleness (3s), time_reached keyframes, PRE_NEWS transitions.
            let eval_state = app_state.clone();
            let eval_handle = handle.clone();
            let eval_hb = last_heartbeat.clone();
            thread::spawn(move || {
                loop {
                    thread::sleep(Duration::from_secs(1));

                    // 1. Check 3s heartbeat staleness.
                    let stale = eval_hb
                        .lock()
                        .ok()
                        .and_then(|g| *g)
                        .is_some_and(|t| t.elapsed() > Duration::from_secs(3));

                    if stale {
                        if let Ok(mut s) = eval_state.inner.lock() {
                            if s.account.connected || s.ea_attached || s.account.overlay_attached {
                                s.account.connected = false;
                                s.ea_attached = false;
                                s.account.overlay_attached = false;
                                let _ = eval_handle.emit("tradewire://state", s.clone());
                            }
                        }
                    }

                    // 2. Evaluate time_reached keyframes.
                    if let Some(action) = evaluate_time_reached_keyframes(&eval_state, Utc::now()) {
                        if let Ok(s) = eval_state.inner.lock() {
                            let _ = eval_handle.emit("tradewire://state", s.clone());
                        }
                        let app = eval_handle.clone();
                        let st = eval_state.clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = commands::submit_compose(
                                Some(&app),
                                &st,
                                TriggerKind::Keyframe,
                                "KEYFRAME",
                                Some(&action),
                                false,
                                None,
                            )
                            .await;
                        });
                    }

                    // 3. Evaluate PRE_NEWS [-900s, +900s] transitions & news.json polling (without rewriting JSON every second).
                    let dir_opt = eval_state
                        .mt5_files_dir
                        .lock()
                        .ok()
                        .and_then(|g| g.clone());
                    let transition = if let Some(ref dir) = dir_opt {
                        refresh_news_from_disk(&eval_state, dir)
                    } else {
                        let now_utc = Utc::now().timestamp();
                        eval_state.inner.lock().ok().and_then(|mut guard| {
                            let ev = guard.next_news.as_mut()?;
                            if ev.event_time_utc <= 0 {
                                return None;
                            }
                            ev.seconds_until = ev.event_time_utc - now_utc;
                            let active = inputs::is_pre_news_window(ev.event_time_utc, now_utc);
                            let prev_active = guard
                                .strategy
                                .news_guard
                                .as_ref()
                                .is_some_and(|ng| ng.pre_news_active);
                            if let Some(ref mut ng) = guard.strategy.news_guard {
                                ng.pre_news_active = active;
                            }
                            if active != prev_active {
                                Some(active)
                            } else {
                                None
                            }
                        })
                    };

                    if transition.is_some() {
                        if let Ok(s) = eval_state.inner.lock() {
                            let _ = eval_handle.emit("tradewire://state", s.clone());
                        }
                        let app = eval_handle.clone();
                        let st = eval_state.clone();
                        tauri::async_runtime::spawn(async move {
                            let _ = commands::submit_compose(
                                Some(&app),
                                &st,
                                TriggerKind::PreNews,
                                "PRE_NEWS",
                                None,
                                false,
                                None,
                            )
                            .await;
                        });
                    }
                }
            });

            // Dedicated MT5 MCP polling loop (read-only 6-tool allowlist) when enabled in Settings.
            let mcp_state = app_state.clone();
            let mcp_handle = handle;
            let mcp_hb = last_heartbeat;
            let mcp_ok_flag = last_mcp_success;
            tauri::async_runtime::spawn(async move {
                let mut cached_key: Option<(String, String)> = None;
                let mut client: Option<mt5::mcp_client::Mt5McpClient> = None;
                let mut last_news_fetch: Option<Instant> = None;
                let mut last_h1_symbol: Option<String> = None;
                let mut mcp_was_connected = false;
                let mut prev_mcp_bid: Option<f64> = None;

                loop {
                    let cfg = mcp_state
                        .settings
                        .lock()
                        .map(|g| g.clone())
                        .unwrap_or_default();

                    if !cfg.mcp_enabled {
                        cached_key = None;
                        client = None;
                        mcp_was_connected = false;
                        tokio::time::sleep(Duration::from_secs(2)).await;
                        continue;
                    }

                    let token = cfg
                        .mcp_auth_token
                        .clone()
                        .or_else(|| std::env::var("MT5_MCP_TOKEN").ok())
                        .unwrap_or_default();
                    if token.trim().is_empty() {
                        tokio::time::sleep(Duration::from_secs(2)).await;
                        continue;
                    }

                    let key = (cfg.mcp_terminal_url.clone(), token.clone());
                    if cached_key.as_ref() != Some(&key) {
                        client = mt5::mcp_client::Mt5McpClient::new(&key.0, &key.1).ok();
                        cached_key = Some(key);
                    }

                    if let Some(ref c) = client {
                        match c
                            .fetch_snapshot_with_orders(&cfg.symbol, cfg.daily_goal_cents)
                            .await
                        {
                            Ok((
                                mut snap,
                                ea_attached,
                                overlay_attached,
                                open_positions,
                                pending_orders,
                            )) => {
                                let just_connected = !mcp_was_connected;
                                mcp_was_connected = true;

                                let context_empty = mcp_state
                                    .inner
                                    .lock()
                                    .map(|s| {
                                        s.news_headlines.is_empty()
                                            || s.economic_calendar.is_empty()
                                    })
                                    .unwrap_or(true);
                                let refresh_interval = if context_empty {
                                    Duration::from_secs(6)
                                } else {
                                    Duration::from_secs(60)
                                };
                                let should_fetch_news = just_connected
                                    || last_news_fetch
                                        .is_none_or(|t| t.elapsed() >= refresh_interval);

                                let (fetched_headlines, fetched_cal) = if should_fetch_news {
                                    last_news_fetch = Some(Instant::now());
                                    (
                                        c.get_news_subjects(336, 30).await.ok(),
                                        c.get_current_week_calendar(60).await.ok(),
                                    )
                                } else {
                                    (None, None)
                                };

                                let h1_symbol_changed = !snap.symbol.is_empty()
                                    && last_h1_symbol.as_deref() != Some(snap.symbol.as_str());
                                let needs_full_h1 = just_connected || h1_symbol_changed;
                                let fetched_h1_recent =
                                    if needs_full_h1 && !snap.symbol.is_empty() {
                                        // Chunk 1: load newest H1 bars (24h) first so the chart appears immediately.
                                        c.get_compact_candles(&snap.symbol, "H1", 24, 24)
                                            .await
                                            .ok()
                                            .filter(|b| !b.is_empty())
                                    } else {
                                        None
                                    };
                                if let Some(ref recent) = fetched_h1_recent {
                                    let early_payload = mcp_state.inner.lock().ok().map(|mut s| {
                                        s.account = snap.clone();
                                        s.mt5_detected = true;
                                        s.ea_attached = ea_attached;
                                        s.account.overlay_attached = overlay_attached;
                                        s.h1_candles = recent.clone();
                                        s.clone()
                                    });
                                    if let Some(ep) = early_payload {
                                        let _ = mcp_handle.emit("tradewire://state", ep);
                                    }
                                }
                                let fetched_h1 = if (needs_full_h1 || should_fetch_news)
                                    && !snap.symbol.is_empty()
                                {
                                    // Chunk 2: load older history (240h / 10 days, max 48 bars) after recent bars render.
                                    let bars = c
                                        .get_compact_candles(&snap.symbol, "H1", 240, 48)
                                        .await
                                        .ok();
                                    if bars.as_ref().is_some_and(|b| !b.is_empty()) {
                                        last_h1_symbol = Some(snap.symbol.clone());
                                    }
                                    bars.or(fetched_h1_recent)
                                } else {
                                    None
                                };
                                if let Ok(mut hb) = mcp_hb.lock() {
                                    *hb = Some(Instant::now());
                                }
                                if let Ok(mut ok_t) = mcp_ok_flag.lock() {
                                    *ok_t = Some(Instant::now());
                                }
                                let payload = {
                                    if let Ok(mut s) = mcp_state.inner.lock() {
                                        if let Some(ref h) = fetched_headlines {
                                            if !h.is_empty() {
                                                s.news_headlines = h.clone();
                                            }
                                        }
                                        if let Some(ref cal) = fetched_cal {
                                            if !cal.is_empty() {
                                                s.economic_calendar = cal.clone();
                                            }
                                        }
                                        let swapped = !s.strategy.symbol.is_empty()
                                            && !snap.symbol.is_empty()
                                            && s.strategy.symbol != snap.symbol;

                                        if let Some(ref h1) = fetched_h1 {
                                            if !h1.is_empty() {
                                                s.h1_candles = h1.clone();
                                            } else if swapped {
                                                s.h1_candles.clear();
                                            }
                                        } else if swapped {
                                            s.h1_candles.clear();
                                        }

                                        // When 0 open positions exist, MCP position list has no price_last;
                                        // fall back to latest H1 candle close so live bid & keyframe checks work.
                                        if snap.bid <= 0.0 {
                                            if let Some(last_close) = s.h1_candles.last().map(|c| c.4) {
                                                snap.bid = last_close;
                                                snap.ask = last_close;
                                            }
                                        }

                                        s.account = snap;
                                        s.open_positions = open_positions;
                                        s.pending_orders = pending_orders;
                                        s.mt5_detected = true;
                                        s.ea_attached = ea_attached;
                                        s.account.overlay_attached = overlay_attached;
                                        s.strategy.login = s.account.login.clone();
                                        s.strategy.symbol = s.account.symbol.clone();
                                        s.strategy.avg_buy = s.account.avg_buy;
                                        s.strategy.avg_sell = s.account.avg_sell;

                                        let bid = s.account.bid;
                                        let mut hit_action: Option<String> = None;
                                        let trigger_alarm = s.account.open_lots
                                            >= guardrails::ALARM_OPEN_LOTS
                                            && !s.strategy.hold_grid;

                                        if swapped {
                                            s.strategy.rev += 1;
                                            s.strategy.buy_zone = None;
                                            s.strategy.sell_zone = None;
                                            s.strategy.keyframes.clear();
                                            s.strategy.analysis_vi = format!(
                                                "Đã hot-swap sang {}. Đã cập nhật balance, equity, PnL và tạo lại keyframes Trần/Đáy mới.",
                                                s.strategy.symbol
                                            );
                                            s.strategy.updated_at = Utc::now().to_rfc3339();
                                            let hint = s.account.bid;
                                            guardrails::ensure_min_keyframes_for_price(
                                                &mut s.strategy,
                                                Some(hint),
                                            );
                                        } else if s.strategy.mode != "MANUAL" {
                                            if let Some(prev) = prev_mcp_bid {
                                                hit_action = evaluate_price_cross_keyframes(
                                                    &mcp_state.db_path,
                                                    &mut s,
                                                    prev,
                                                    bid,
                                                );
                                            }
                                        }
                                        if bid > 0.0 {
                                            prev_mcp_bid = Some(bid);
                                        }
                                        Some((s.clone(), swapped, trigger_alarm, hit_action))
                                    } else {
                                        None
                                    }
                                };
                                if let Some((p, swapped, trigger_alarm, hit_action)) = payload {
                                    if swapped {
                                        if let Ok(dir_opt) = mcp_state.mt5_files_dir.lock() {
                                            if let Some(dir) = dir_opt.as_ref() {
                                                let _ =
                                                    bridge::write_strategy_atomic(dir, &p.strategy);
                                            }
                                        }
                                    }
                                    let _ = mcp_handle.emit("tradewire://state", p);

                                    if trigger_alarm {
                                        let app = mcp_handle.clone();
                                        let st = mcp_state.clone();
                                        tauri::async_runtime::spawn(async move {
                                            let _ = commands::execute_hold_grid(
                                                Some(&app),
                                                &st,
                                                TriggerKind::Alarm,
                                                "open_lots >= 0.51",
                                            );
                                        });
                                    } else if let Some(action) = hit_action {
                                        let app = mcp_handle.clone();
                                        let st = mcp_state.clone();
                                        tauri::async_runtime::spawn(async move {
                                            let _ = commands::submit_compose(
                                                Some(&app),
                                                &st,
                                                TriggerKind::Keyframe,
                                                "KEYFRAME",
                                                Some(&action),
                                                false,
                                                None,
                                            )
                                            .await;
                                        });
                                    }
                                }
                            }
                            Err(_) => {
                                // MT5 is not running yet or MCP restarted: reset connection flag so
                                // News, Economy Calendar, and H1 candles reload immediately once MT5 starts.
                                mcp_was_connected = false;
                                prev_mcp_bid = None;
                            }
                        }
                    }

                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_cockpit_state,
            commands::compose_strategy,
            commands::set_mode,
            commands::hold_grid,
            commands::approve_proposal,
            commands::reject_proposal,
            commands::set_ai_provider,
            commands::set_always_on_top,
            commands::get_settings_autofill,
            commands::scan_mt5_instances,
            commands::save_settings,
            commands::test_llm_key,
            commands::test_mcp_connection,
            commands::inject_mt5_now,
            commands::add_keyframe,
            commands::delete_keyframe,
            commands::place_single_order,
            commands::place_grid_orders,
            commands::close_single_position,
            commands::delete_pending_order,
            commands::close_symbol_grid,
        ])
        .run(tauri::generate_context!())
        .expect("error while running TradeWire");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Keyframe;

    fn temp_db(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tradewire_kf_test_{}_{}",
            name,
            Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = std::fs::create_dir_all(&dir);
        let db = dir.join("test.db");
        let _ = db::sqlite::init_db(&db);
        db
    }

    #[test]
    fn price_cross_triggers_on_up_down_and_exact_touch_without_double_fire() {
        let db_path = temp_db("cross");
        let mut s = state::CockpitState::default();
        s.strategy.login = "184185280".to_string();
        s.strategy.keyframes = vec![
            Keyframe {
                id: "kf-res".to_string(),
                trigger_type: "price_cross".to_string(),
                price: Some(3595.0),
                time_utc: None,
                action: "SELL".to_string(),
                note: "Resistance".to_string(),
                status: "PENDING".to_string(),
            },
            Keyframe {
                id: "kf-sup".to_string(),
                trigger_type: "price_cross".to_string(),
                price: Some(3590.0),
                time_utc: None,
                action: "BUY".to_string(),
                note: "Support".to_string(),
                status: "PENDING".to_string(),
            },
        ];

        // Invalid & flat ticks must NOT trigger
        assert_eq!(evaluate_price_cross_keyframes(&db_path, &mut s, 0.0, 3596.0), None);
        assert_eq!(evaluate_price_cross_keyframes(&db_path, &mut s, 3595.0, 3595.0), None);

        // Exact touch / cross UP through 3595.0 -> triggers SELL and marks HIT
        assert_eq!(
            evaluate_price_cross_keyframes(&db_path, &mut s, 3594.0, 3595.0),
            Some("SELL".to_string())
        );
        assert_eq!(s.strategy.keyframes[0].status, "HIT");

        // Re-crossing 3595.0 must NOT double-fire
        assert_eq!(
            evaluate_price_cross_keyframes(&db_path, &mut s, 3596.0, 3594.0),
            None
        );

        // Crossing DOWN through 3590.0 -> triggers BUY and marks HIT
        assert_eq!(
            evaluate_price_cross_keyframes(&db_path, &mut s, 3591.0, 3589.5),
            Some("BUY".to_string())
        );
        assert_eq!(s.strategy.keyframes[1].status, "HIT");

        // Verify hits were actually persisted in SQLite
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        let hit_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM hits", [], |r| r.get(0))
            .unwrap();
        assert_eq!(hit_count, 2);

        let _ = std::fs::remove_dir_all(db_path.parent().unwrap());
    }

    #[tokio::test]
    async fn price_cross_hit_triggers_compose_pipeline_and_bumps_rev() {
        let db_path = temp_db("e2e_compose");
        let files_dir = db_path.parent().unwrap().join("mt5_files");
        std::fs::create_dir_all(&files_dir).unwrap();

        let app_state = AppState::new(db_path.clone());
        {
            let mut d = app_state.mt5_files_dir.lock().unwrap();
            *d = Some(files_dir.clone());
        }
        let rev_before = {
            let mut g = app_state.inner.lock().unwrap();
            g.account.connected = true;
            g.account.login = "184185280".to_string();
            g.account.symbol = "XAUUSDc".to_string();
            g.account.bid = 3594.0;
            g.strategy.login = "184185280".to_string();
            g.strategy.symbol = "XAUUSDc".to_string();
            g.strategy.mode = "AUTO_PILOT".to_string();
            g.strategy.keyframes = vec![Keyframe {
                id: "kf-e2e".to_string(),
                trigger_type: "price_cross".to_string(),
                price: Some(3595.0),
                time_utc: None,
                action: "COMPOSE".to_string(),
                note: "E2E trigger".to_string(),
                status: "PENDING".to_string(),
            }];
            g.strategy.rev
        };

        let action = {
            let mut g = app_state.inner.lock().unwrap();
            g.account.bid = 3595.5;
            evaluate_price_cross_keyframes(&db_path, &mut g, 3594.0, 3595.5)
        };
        assert_eq!(action.as_deref(), Some("COMPOSE"));

        // Feed an unreachable local LLM URL override so submit_compose executes
        // deterministically via conservative fallback without hitting external network.
        let updated = commands::submit_compose(
            None,
            &app_state,
            TriggerKind::Keyframe,
            "KEYFRAME",
            action.as_deref(),
            false,
            Some("http://127.0.0.1:9"),
        )
        .await
        .expect("submit_compose should succeed");

        assert!(updated.rev > rev_before, "Expected rev to bump after keyframe Compose");
        assert!(
            files_dir.join("strategy_184185280.json").is_file(),
            "Expected strategy_184185280.json to be written atomically"
        );
        let pending_count = updated
            .keyframes
            .iter()
            .filter(|k| k.status == "PENDING")
            .count();
        assert!(pending_count >= 2, "Expected >= 2 fresh PENDING keyframes after Compose");

        let _ = std::fs::remove_dir_all(db_path.parent().unwrap());
    }
}
