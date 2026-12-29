use chrono::{Duration, Utc};
use serde_json::Value;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};
use tradewire_lib::commands::{
    execute_approve_proposal, execute_hold_grid, execute_reject_proposal, execute_set_mode,
    submit_compose,
};
use tradewire_lib::composer::guardrails::{
    compute_xau_available_equity, enforce_guardrails, enforce_guardrails_with_context,
    validate_stoploss_risk,
};
use tradewire_lib::composer::inputs::{
    collect_inputs_with_dir, format_candles_csv, parse_bars_content, parse_next_usd_high_news,
};
use tradewire_lib::composer::llm::{compose_with_gemini_with_key, conservative_fallback};
use tradewire_lib::composer::triggers::{TriggerKind, TriggerQueue};
use tradewire_lib::db::sqlite;
use tradewire_lib::mt5::bridge::{
    bridge_dir, read_ack_status, read_state_snapshot, read_strategy_file, write_strategy_atomic,
};
use tradewire_lib::mt5::detector::resolve_data_folder;
use tradewire_lib::state::{AppState, CockpitState, Keyframe, NewsGuard, PriceZone, StrategyContract};
use tradewire_lib::{evaluate_time_reached_keyframes, hydrate_strategy_for_login};

fn temp_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("tradewire_test_{}_{}", name, nanos));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn spawn_mock_http_server(
    status_line: &str,
    response_body: &str,
    delay_ms: u64,
) -> (String, Arc<Mutex<Vec<String>>>, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let captured = Arc::new(Mutex::new(Vec::new()));
    let cap_clone = captured.clone();
    let status = status_line.to_string();
    let body = response_body.to_string();

    let handle = thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 32768];
            let mut full = Vec::new();
            loop {
                match stream.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        full.extend_from_slice(&buf[..n]);
                        let s = String::from_utf8_lossy(&full);
                        if let Some(hdr_end) = s.find("\r\n\r\n") {
                            let hdrs = &s[..hdr_end];
                            let content_len = hdrs
                                .lines()
                                .find_map(|l| {
                                    let lower = l.to_lowercase();
                                    lower
                                        .strip_prefix("content-length:")
                                        .and_then(|v| v.trim().parse::<usize>().ok())
                                })
                                .unwrap_or(0);
                            if full.len() >= hdr_end + 4 + content_len {
                                break;
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
            let req_str = String::from_utf8_lossy(&full).to_string();
            cap_clone.lock().unwrap().push(req_str);

            if delay_ms > 0 {
                thread::sleep(std::time::Duration::from_millis(delay_ms));
            }

            let resp = format!(
                "{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                status,
                body.len(),
                body
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
        }
    });

    (format!("http://{}", addr), captured, handle)
}

#[test]
fn test_guardrails_clamps_and_rules() {
    let mut s = CockpitState::default().strategy;
    s.takeprofit = 5;
    s.distance = 5;
    s.volume = 0.50;
    s.multiplier = 3.5;
    s.mode_ea = "pm".to_string();
    s.buy_zone = Some(PriceZone {
        low: 3630.0,
        high: 3635.0,
    });
    s.sell_zone = Some(PriceZone {
        low: 3650.0,
        high: 3655.0,
    });

    enforce_guardrails_with_context(&mut s, 10000.0, 0.10, Some("BUY"));
    assert_eq!(s.takeprofit, 20);
    assert_eq!(s.distance, 20);
    assert!((s.volume - 0.10).abs() < 1e-9);
    assert!((s.multiplier - 2.0).abs() < 1e-9);
    assert_eq!(s.mode_ea, "am");
    assert!(s.buy_zone.is_some());
    assert!(s.sell_zone.is_none()); // BUY keyframe hit clears sell_zone

    // SELL hit clears buy_zone
    s.buy_zone = Some(PriceZone {
        low: 3630.0,
        high: 3635.0,
    });
    s.sell_zone = Some(PriceZone {
        low: 3650.0,
        high: 3655.0,
    });
    s.takeprofit = 500;
    s.volume = 0.001;
    s.multiplier = 0.5;
    s.mode_ea = "duong".to_string();
    enforce_guardrails_with_context(&mut s, 10000.0, 0.10, Some("SELL"));
    assert_eq!(s.takeprofit, 200);
    assert!((s.volume - 0.01).abs() < 1e-9);
    assert!((s.multiplier - 1.0).abs() < 1e-9);
    assert_eq!(s.mode_ea, "duong");
    assert!(s.buy_zone.is_none());
    assert!(s.sell_zone.is_some());

    // Both zones None even when !hold_grid => distance >= 2000
    s.buy_zone = None;
    s.sell_zone = None;
    s.hold_grid = false;
    s.distance = 80;
    enforce_guardrails(&mut s, 10000.0);
    assert_eq!(s.distance, 2000);

    // pre_news_active => distance >= 120
    s.buy_zone = Some(PriceZone {
        low: 3630.0,
        high: 3635.0,
    });
    s.distance = 50;
    s.news_guard = Some(NewsGuard {
        title: "USD NFP".to_string(),
        impact: "HIGH".to_string(),
        event_time_utc: Utc::now().timestamp() + 300,
        pre_news_active: true,
        min_distance: 120,
    });
    enforce_guardrails(&mut s, 10000.0);
    assert_eq!(s.distance, 120);

    // open_lots >= 0.51 forces hold_grid
    enforce_guardrails_with_context(&mut s, 10000.0, 0.51, None);
    assert!(s.hold_grid);
    assert!(s.buy_zone.is_none());
    assert!(s.sell_zone.is_none());
    assert_eq!(s.distance, 2000);
    assert_eq!(s.takeprofit, 20);
}

#[test]
fn test_btc_reserve_and_stoploss_risk() {
    assert!((compute_xau_available_equity(13177.84) - 13177.84).abs() < 1e-6);
    assert_eq!(compute_xau_available_equity(4000.0), 4000.0);
    assert_eq!(compute_xau_available_equity(0.0), 0.0);

    // Equity = 500 => max loss = -50000 cents
    let (sl, force_hold, warn) = validate_stoploss_risk(-80000.0, 500.0);
    assert_eq!(sl, -50000.0);
    assert!(!force_hold);
    assert!(warn.is_some());

    // Equity <= 0 => available = 0 => force hold_grid
    let (sl2, force_hold2, _) = validate_stoploss_risk(-10000.0, 0.0);
    assert_eq!(sl2, 0.0);
    assert!(force_hold2);

    let mut s = CockpitState::default().strategy;
    s.volume_cap_tier = 4;
    s.stoploss = -999999.0;
    // equity = 1000 (< 2000) => cap_tier <= 1, sl clamped to -100000
    enforce_guardrails(&mut s, 1000.0);
    assert_eq!(s.volume_cap_tier, 1);
    assert_eq!(s.stoploss, -100000.0);
    assert!(!s.hold_grid);

    // equity = 0 => available = 0 => force hold_grid
    enforce_guardrails(&mut s, 0.0);
    assert!(s.hold_grid);
    assert_eq!(s.distance, 2000);
}

#[test]
fn test_trigger_queue_priority_order() {
    let mut q = TriggerQueue::new();
    q.push(TriggerKind::Keyframe, "kf");
    q.push(TriggerKind::PreNews, "news");
    q.push(TriggerKind::Alarm, "alarm");
    q.push(TriggerKind::Manual, "manual");

    assert_eq!(q.pop().unwrap().kind, TriggerKind::Manual);
    assert_eq!(q.pop().unwrap().kind, TriggerKind::Alarm);
    assert_eq!(q.pop().unwrap().kind, TriggerKind::PreNews);
    assert_eq!(q.pop().unwrap().kind, TriggerKind::Keyframe);
    assert!(q.pop().is_none());
}

#[tokio::test]
async fn test_epoch_guard_prevents_slow_llm_overwrite() {
    let tmp = temp_dir("epoch_guard");
    let db_path = tmp.join("tradewire.db");
    sqlite::init_db(&db_path).unwrap();
    let files_dir = tmp.join("omt_bridge");
    fs::create_dir_all(&files_dir).unwrap();

    let state = AppState::new(db_path);
    *state.mt5_files_dir.lock().unwrap() = Some(files_dir.clone());

    let gemini_ok = serde_json::json!({
        "candidates": [{
            "content": {
                "parts": [{
                    "text": serde_json::json!({
                        "buy_zone": { "low": 3625.0, "high": 3630.0 },
                        "sell_zone": null,
                        "distance": 90,
                        "takeprofit": 30,
                        "analysis_vi": "Slow AI proposal",
                        "keyframes": []
                    }).to_string()
                }]
            }
        }]
    })
    .to_string();

    // Server delays 250ms before responding.
    let (base_url, _, handle) = spawn_mock_http_server("HTTP/1.1 200 OK", &gemini_ok, 250);
    std::env::set_var("GEMINI_API_KEY", "test-key");

    let st_clone = state.clone();
    let slow_task = tokio::spawn(async move {
        submit_compose(
            None,
            &st_clone,
            TriggerKind::Keyframe,
            "KEYFRAME",
            Some("BUY"),
            false,
            Some(&base_url),
        )
        .await
    });

    // Wait briefly so slow_task enters the HTTP call, then fire immediate ALARM_0.51 HOLD_GRID.
    tokio::time::sleep(std::time::Duration::from_millis(60)).await;
    let alarm_res = execute_hold_grid(None, &state, TriggerKind::Alarm, "open_lots >= 0.51").unwrap();
    assert!(alarm_res.hold_grid);
    assert_eq!(alarm_res.distance, 2000);
    let rev_after_alarm = alarm_res.rev;

    let _ = slow_task.await.unwrap();
    let _ = handle.join();

    // State and disk MUST still reflect ALARM HOLD_GRID (not overwritten by slow KEYFRAME compose).
    let final_state = state.inner.lock().unwrap().strategy.clone();
    assert!(final_state.hold_grid);
    assert_eq!(final_state.rev, rev_after_alarm);
    assert!(final_state.buy_zone.is_none());

    let disk_strategy = read_strategy_file(&files_dir, &final_state.login)
        .unwrap()
        .unwrap();
    assert!(disk_strategy.hold_grid);
    assert_eq!(disk_strategy.rev, rev_after_alarm);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_inputs_m5_h1_and_news_parsing() {
    // 60 bars -> capped at last 48
    let mut bars = Vec::new();
    for i in 0..60 {
        bars.push(vec![
            serde_json::json!(1766670000 + i * 300),
            serde_json::json!(3640.0 + i as f64 * 0.1),
            serde_json::json!(3642.0 + i as f64 * 0.1),
            serde_json::json!(3639.0 + i as f64 * 0.1),
            serde_json::json!(3641.0 + i as f64 * 0.1),
        ]);
    }
    let m5_json = serde_json::to_string(&bars).unwrap();
    let parsed_m5 = parse_bars_content(&m5_json);
    assert_eq!(parsed_m5.len(), 48);
    assert_eq!(parsed_m5[0].0, 1766670000 + 12 * 300);
    assert_eq!(parsed_m5[47].0, 1766670000 + 59 * 300);

    // CSV format
    let csv = "1766670000,3640.0,3645.0,3638.0,3642.5\n1766673600,3642.5,3648.0,3641.0,3647.0\n";
    let parsed_csv = parse_bars_content(csv);
    assert_eq!(parsed_csv.len(), 2);
    assert!(!format_candles_csv(&parsed_csv).is_empty());

    // news.json USD HIGH filtering
    let now = Utc::now().timestamp();
    let news_json = serde_json::json!([
        {
            "title": "EUR ECB Rate",
            "currency": "EUR",
            "impact": "HIGH",
            "event_time_utc": now + 300
        },
        {
            "title": "USD Low Event",
            "currency": "USD",
            "impact": "LOW",
            "event_time_utc": now + 200
        },
        {
            "title": "USD Past Old",
            "currency": "USD",
            "impact": "HIGH",
            "event_time_utc": now - 3600
        },
        {
            "title": "USD CPI m/m",
            "currency": "USD",
            "impact": "HIGH",
            "event_time_utc": now + 600
        }
    ])
    .to_string();
    let next_ev = parse_next_usd_high_news(&news_json, now).unwrap();
    assert_eq!(next_ev.title, "USD CPI m/m");
    assert_eq!(next_ev.seconds_until, 600);

    // Full collect_inputs_with_dir
    let tmp = temp_dir("inputs");
    fs::write(tmp.join("m5.json"), &m5_json).unwrap();
    fs::write(tmp.join("h1.json"), serde_json::json!({"bars": [[1766670000, 3640.0, 3645.0, 3638.0, 3642.0]]}).to_string()).unwrap();
    fs::write(tmp.join("news.json"), &news_json).unwrap();

    let cockpit = CockpitState::default();
    let bundle = collect_inputs_with_dir(&cockpit, Some(&tmp));
    assert_eq!(bundle.m5_candles.len(), 48);
    assert_eq!(bundle.h1_candles.len(), 1);
    assert!(bundle.pre_news_active);
    assert_eq!(bundle.next_usd_high_news.unwrap().title, "USD CPI m/m");

    let _ = fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn test_llm_payload_thinking_low_and_fallbacks() {
    let cockpit = CockpitState::default();
    let bundle = collect_inputs_with_dir(&cockpit, None);

    // 1. Valid response + check request payload contains thinkingLevel: LOW, temperature: 0.25, json mime
    let ok_body = serde_json::json!({
        "candidates": [{
            "content": {
                "parts": [{
                    "text": serde_json::json!({
                        "buy_zone": { "low": 3628.0, "high": 3632.0 },
                        "sell_zone": null,
                        "mode_ea": "duong",
                        "volume": 0.03,
                        "multiplier": 1.4,
                        "distance": 140,
                        "takeprofit": 35,
                        "analysis_vi": "Xu hướng tăng nhẹ.",
                        "keyframes": [
                            { "price": 3660.0, "dir": "SELL", "label": "Đỉnh cũ" }
                        ]
                    }).to_string()
                }]
            }
        }]
    })
    .to_string();

    let (base_url, captured, handle) = spawn_mock_http_server("HTTP/1.1 200 OK", &ok_body, 0);
    let res = compose_with_gemini_with_key(&base_url, "unit-test-key", &bundle, &cockpit.strategy, false).await;
    let _ = handle.join();

    assert!(!res.used_fallback);
    assert_eq!(res.strategy.rev, cockpit.strategy.rev + 1);
    assert_eq!(res.strategy.mode_ea, "duong");
    assert_eq!(res.strategy.keyframes[0].action, "SELL");
    assert_eq!(res.strategy.keyframes[0].note, "Đỉnh cũ");

    let reqs = captured.lock().unwrap();
    let raw_req = &reqs[0];
    assert!(raw_req.contains("gemini-4-helium"));
    let body_start = raw_req.find("\r\n\r\n").unwrap() + 4;
    let body_json: Value = serde_json::from_str(&raw_req[body_start..]).unwrap();
    assert_eq!(body_json["generationConfig"]["temperature"], 0.25);
    assert_eq!(
        body_json["generationConfig"]["responseMimeType"],
        "application/json"
    );
    assert_eq!(
        body_json["generationConfig"]["thinkingConfig"]["thinkingLevel"],
        "LOW"
    );

    // 2. HTTP 429 fallback
    let (url_429, _, h429) = spawn_mock_http_server("HTTP/1.1 429 Too Many Requests", "{}", 0);
    let res_429 = compose_with_gemini_with_key(&url_429, "unit-test-key", &bundle, &cockpit.strategy, false).await;
    let _ = h429.join();
    assert!(res_429.used_fallback);
    assert_eq!(res_429.strategy.model_used, "fallback-conservative");
    assert!(res_429.strategy.distance >= 120);
    assert_eq!(res_429.strategy.rev, cockpit.strategy.rev + 1);

    // 3. HTTP 500 fallback
    let (url_500, _, h500) = spawn_mock_http_server("HTTP/1.1 500 Internal Server Error", "{}", 0);
    let res_500 = compose_with_gemini_with_key(&url_500, "unit-test-key", &bundle, &cockpit.strategy, false).await;
    let _ = h500.join();
    assert!(res_500.used_fallback);
    assert_eq!(res_500.strategy.model_used, "fallback-conservative");

    // 4. Missing API key fallback
    let res_nokey = compose_with_gemini_with_key(&base_url, "", &bundle, &cockpit.strategy, false).await;
    assert!(res_nokey.used_fallback);
    assert_eq!(res_nokey.strategy.model_used, "fallback-conservative");

    // 5. Conservative fallback preserves existing zones (does not open new ones)
    let mut no_zone_strat = cockpit.strategy.clone();
    no_zone_strat.buy_zone = None;
    no_zone_strat.sell_zone = None;
    let fb = conservative_fallback(&bundle, &no_zone_strat, 5, "test");
    assert!(fb.used_fallback);
    assert!(fb.strategy.buy_zone.is_none());
    assert!(fb.strategy.sell_zone.is_none());
}

#[tokio::test]
async fn test_hitl_approve_reject_and_alarm_bypass() {
    let tmp = temp_dir("hitl");
    let db_path = tmp.join("tradewire.db");
    sqlite::init_db(&db_path).unwrap();
    let files_dir = tmp.join("omt_bridge");
    fs::create_dir_all(&files_dir).unwrap();

    let state = AppState::new(db_path);
    *state.mt5_files_dir.lock().unwrap() = Some(files_dir.clone());

    let s1 = execute_set_mode(None, &state, "HITL").unwrap();
    assert_eq!(s1.mode, "HITL");
    let rev_before = s1.rev;

    // Automatic KEYFRAME in HITL creates pending_proposal without bumping active rev or writing disk
    let ok_body = serde_json::json!({
        "candidates": [{
            "content": {
                "parts": [{
                    "text": serde_json::json!({
                        "buy_zone": null,
                        "sell_zone": { "low": 3650.0, "high": 3655.0 },
                        "distance": 130,
                        "takeprofit": 30,
                        "analysis_vi": "Đề xuất SELL vùng 3650-3655.",
                        "keyframes": []
                    }).to_string()
                }]
            }
        }]
    })
    .to_string();

    let (base_url, _, handle) = spawn_mock_http_server("HTTP/1.1 200 OK", &ok_body, 0);
    std::env::set_var("GEMINI_API_KEY", "test-key");
    let _ = submit_compose(
        None,
        &state,
        TriggerKind::Keyframe,
        "KEYFRAME",
        Some("SELL"),
        false,
        Some(&base_url),
    )
    .await
    .unwrap();
    let _ = handle.join();

    {
        let guard = state.inner.lock().unwrap();
        assert!(guard.pending_proposal.is_some());
        assert_eq!(guard.strategy.rev, rev_before);
    }
    let disk_before = read_strategy_file(&files_dir, "184185280").unwrap().unwrap();
    assert_eq!(disk_before.rev, rev_before);

    // Reject clears proposal without modifying strategy
    let after_reject = execute_reject_proposal(None, &state).unwrap();
    assert!(after_reject.pending_proposal.is_none());
    assert_eq!(after_reject.strategy.rev, rev_before);

    // Generate again and Approve
    let (base_url2, _, handle2) = spawn_mock_http_server("HTTP/1.1 200 OK", &ok_body, 0);
    let _ = submit_compose(
        None,
        &state,
        TriggerKind::Keyframe,
        "KEYFRAME",
        Some("SELL"),
        false,
        Some(&base_url2),
    )
    .await
    .unwrap();
    let _ = handle2.join();

    let approved = execute_approve_proposal(None, &state).unwrap();
    assert_eq!(approved.rev, rev_before + 1);
    assert!(approved.sell_zone.is_some());
    assert!(state.inner.lock().unwrap().pending_proposal.is_none());
    let disk_after = read_strategy_file(&files_dir, "184185280").unwrap().unwrap();
    assert_eq!(disk_after.rev, approved.rev);

    // ALARM_0.51 executes immediately even in HITL mode
    let alarm = execute_hold_grid(None, &state, TriggerKind::Alarm, "open_lots >= 0.51").unwrap();
    assert!(alarm.hold_grid);
    assert_eq!(alarm.distance, 2000);
    assert_eq!(alarm.takeprofit, 20);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_detector_portable_and_origin_txt() {
    let tmp = temp_dir("detector");
    let exe_dir = tmp.join("MT5_Install");
    fs::create_dir_all(&exe_dir).unwrap();

    // 1. /portable flag
    let (df, portable) = resolve_data_folder(&exe_dir, true, &[]).unwrap();
    assert_eq!(df, exe_dir);
    assert!(portable);

    // 2. origin.txt with UTF-16LE BOM
    let term_root = tmp.join("AppData_Terminal_Hash");
    fs::create_dir_all(&term_root).unwrap();
    let mut utf16_bytes = vec![0xFFu8, 0xFEu8];
    for u in exe_dir.to_string_lossy().encode_utf16() {
        utf16_bytes.extend_from_slice(&u.to_le_bytes());
    }
    fs::write(term_root.join("origin.txt"), utf16_bytes).unwrap();

    let (df2, portable2) = resolve_data_folder(&exe_dir, false, &[term_root.clone()]).unwrap();
    assert_eq!(df2, term_root);
    assert!(!portable2);

    // 3. Adjacent MQL5 folder without /portable flag
    let portable_dir = tmp.join("MT5_Portable");
    fs::create_dir_all(portable_dir.join("MQL5")).unwrap();
    let (df3, portable3) = resolve_data_folder(&portable_dir, false, &[]).unwrap();
    assert_eq!(df3, portable_dir);
    assert!(portable3);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_atomic_bridge_ack_hydration_and_time_reached() {
    let tmp = temp_dir("bridge_hydrate");
    let db_path = tmp.join("tradewire.db");
    sqlite::init_db(&db_path).unwrap();

    let data_folder = tmp.join("MT5_Data");
    let files_dir = bridge_dir(&data_folder);
    fs::create_dir_all(&files_dir).unwrap();

    // Legacy JSON alias deserialization test
    let legacy_json = r#"{
        "schema_version": 1,
        "rev": 142,
        "login": "184185280",
        "symbol": "XAUUSD",
        "mode": "AUTO_PILOT",
        "buy_zone": { "low": 3630.0, "high": 3635.0 },
        "sell_zone": null,
        "distance": 120,
        "takeprofit": 25,
        "stoploss": -10000,
        "lot_base": 0.03,
        "lot_multiplier": 1.5,
        "volume_cap_tier": 2,
        "order_mode": "duong",
        "hold_grid": false,
        "pre_news_guard": true,
        "analysis_vi": "Legacy test",
        "keyframes": [
            { "id": "k1", "trigger_type": "price_cross", "price": 3660.0, "dir": "SELL", "label": "Res", "status": "PENDING" }
        ],
        "updated_at": "2026-12-26T00:00:00Z"
    }"#;
    let parsed_legacy: StrategyContract = serde_json::from_str(legacy_json).unwrap();
    assert_eq!(parsed_legacy.rev, 142);
    assert_eq!(parsed_legacy.mode_ea, "duong");
    assert!((parsed_legacy.volume - 0.03).abs() < 1e-9);
    assert!((parsed_legacy.multiplier - 1.5).abs() < 1e-9);
    assert!(parsed_legacy.news_guard.as_ref().unwrap().pre_news_active);
    assert_eq!(parsed_legacy.keyframes[0].action, "SELL");
    assert_eq!(parsed_legacy.keyframes[0].note, "Res");

    // Atomic write & read back (including concurrent reader stress for Windows rename retry)
    write_strategy_atomic(&files_dir, &parsed_legacy).unwrap();
    let stop_reader = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop_reader_clone = stop_reader.clone();
    let reader_dir = files_dir.clone();
    let reader_handle = thread::spawn(move || {
        while !stop_reader_clone.load(std::sync::atomic::Ordering::SeqCst) {
            let _ = read_strategy_file(&reader_dir, "184185280");
        }
    });
    for rev in 143..=162 {
        let mut s = parsed_legacy.clone();
        s.rev = rev;
        write_strategy_atomic(&files_dir, &s).unwrap();
    }
    stop_reader.store(true, std::sync::atomic::Ordering::SeqCst);
    let _ = reader_handle.join();
    let read_back = read_strategy_file(&files_dir, "184185280").unwrap().unwrap();
    assert_eq!(read_back.rev, 162);

    // Save higher rev 175 into SQLite, then test restart hydration picks max(175, 162, 105) == 175
    let mut sqlite_strat = parsed_legacy.clone();
    sqlite_strat.rev = 175;
    sqlite::save_strategy(&db_path, &sqlite_strat, "MANUAL").unwrap();

    let state = AppState::new(db_path.clone());
    let needs_write = hydrate_strategy_for_login(&state, Some(&files_dir), "184185280");
    assert!(needs_write);
    assert_eq!(state.inner.lock().unwrap().strategy.rev, 175);

    // Write state.json & ack.json
    fs::write(
        files_dir.join("state.json"),
        serde_json::json!({
            "connected": true,
            "login": "184185280",
            "symbol": "XAUUSD",
            "bid": 3641.5,
            "ask": 3641.7,
            "equity": 10000.0,
            "balance": 10010.0,
            "floating_usd": -10.0,
            "floating_pips": -20,
            "open_lots": 0.05,
            "avg_buy": 3640.0,
            "btc_open": true,
            "daily_pnl_cents": 100,
            "daily_goal_cents": 200,
            "overlay_attached": true,
            "last_sync_ms": 250
        })
        .to_string(),
    )
    .unwrap();
    let snap = read_state_snapshot(&files_dir).unwrap();
    assert_eq!(snap.avg_buy, Some(3640.0));
    assert!(snap.btc_open);
    assert!((snap.xau_available_equity - 10000.0).abs() < 1e-6);

    fs::write(
        files_dir.join("ack.json"),
        serde_json::json!({
            "rev": 158,
            "login": "184185280",
            "applied_at": 1766674201,
            "status": "ok",
            "error": null
        })
        .to_string(),
    )
    .unwrap();
    let ack = read_ack_status(&files_dir).unwrap();
    assert_eq!(ack.rev, 158);
    assert_eq!(ack.status, "ok");

    // time_reached keyframe evaluator
    {
        let mut g = state.inner.lock().unwrap();
        g.strategy.keyframes.push(Keyframe {
            id: "kf-time-1".to_string(),
            trigger_type: "time_reached".to_string(),
            price: None,
            time_utc: Some((Utc::now() - Duration::seconds(5)).to_rfc3339()),
            action: "COMPOSE".to_string(),
            note: "London open".to_string(),
            status: "PENDING".to_string(),
        });
    }
    let hit = evaluate_time_reached_keyframes(&state, Utc::now());
    assert_eq!(hit.as_deref(), Some("COMPOSE"));
    assert_eq!(
        state
            .inner
            .lock()
            .unwrap()
            .strategy
            .keyframes
            .iter()
            .find(|k| k.id == "kf-time-1")
            .unwrap()
            .status,
        "HIT"
    );

    let _ = fs::remove_dir_all(&tmp);
}
