use chrono::Utc;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tradewire_lib::commands::{execute_hold_grid, submit_compose};
use tradewire_lib::composer::guardrails::{
    compute_xau_available_equity, enforce_guardrails, enforce_guardrails_with_context,
    validate_stoploss_risk,
};
use tradewire_lib::composer::inputs::{
    collect_inputs_with_dir, is_pre_news_window, parse_next_usd_high_news,
};
use tradewire_lib::composer::llm::compose_with_gemini_with_key;
use tradewire_lib::composer::triggers::{TriggerKind, TriggerQueue};
use tradewire_lib::db::sqlite;
use tradewire_lib::mt5::bridge::{
    bridge_dir, read_ack_status, read_state_snapshot, read_strategy_file, write_strategy_atomic,
};
use tradewire_lib::mt5::detector::resolve_data_folder;
use tradewire_lib::mt5::injector::inject_resources;
use tradewire_lib::state::{AppState, CockpitState, Keyframe, NewsGuard};
use tradewire_lib::hydrate_strategy_for_login;

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn temp_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("tradewire_accept_{}_{}", name, nanos));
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
                                    l.to_lowercase()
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
            cap_clone
                .lock()
                .unwrap()
                .push(String::from_utf8_lossy(&full).to_string());

            if delay_ms > 0 {
                thread::sleep(Duration::from_millis(delay_ms));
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

fn write_atomic_json(path: &Path, content: &str) {
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, content.as_bytes()).unwrap();
    fs::rename(&tmp, path).unwrap();
}

#[test]
fn acceptance_schema_contract_and_vietnamese_utf8() {
    let schema_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("shared")
        .join("strategy.schema.json");
    let schema_raw = fs::read_to_string(&schema_path)
        .unwrap_or_else(|e| panic!("Failed to read {:?}: {}", schema_path, e));
    let schema: Value = serde_json::from_str(&schema_raw).unwrap();

    let mut strat = CockpitState::default().strategy;
    strat.rev = 128;
    strat.mode_ea = "duong".to_string();
    strat.volume = 0.04;
    strat.multiplier = 1.6;
    strat.stoploss = -12500.0;
    strat.avg_buy = Some(3641.73);
    strat.avg_sell = Some(3658.20);
    strat.analysis_vi =
        "Đang giữ 0.09 lot BUY quanh 3641.73 — Kháng cự H1 mạnh, tránh quét stop-hunt trước tin CPI Mỹ!"
            .to_string();
    strat.keyframes = vec![
        Keyframe {
            id: "kf-128-0".to_string(),
            trigger_type: "price_cross".to_string(),
            price: Some(3655.0),
            time_utc: None,
            action: "SELL".to_string(),
            note: "Mốc kháng cự Đỉnh cũ 3655 — Chốt lời & đảo chiều".to_string(),
            status: "PENDING".to_string(),
        },
        Keyframe {
            id: "kf-128-1".to_string(),
            trigger_type: "time_reached".to_string(),
            price: None,
            time_utc: Some("2026-12-26T13:30:00Z".to_string()),
            action: "COMPOSE".to_string(),
            note: "Phiên Mỹ mở cửa — đánh giá lại vùng lưới".to_string(),
            status: "PENDING".to_string(),
        },
    ];

    let serialized: Value = serde_json::to_value(&strat).unwrap();
    let obj = serialized.as_object().expect("StrategyContract must serialize to JSON object");

    // 1. Validate every required field in shared/strategy.schema.json exists in Rust serialization.
    let required = schema["required"].as_array().unwrap();
    let schema_props = schema["properties"].as_object().unwrap();
    for req_key in required {
        let key = req_key.as_str().unwrap();
        assert!(
            obj.contains_key(key),
            "Serialized StrategyContract missing required schema key '{}'",
            key
        );
    }
    let rust_keys: HashSet<&str> = obj.keys().map(|s| s.as_str()).collect();
    let schema_keys: HashSet<&str> = schema_props.keys().map(|s| s.as_str()).collect();
    assert_eq!(
        rust_keys, schema_keys,
        "Rust StrategyContract keys must match shared/strategy.schema.json properties exactly"
    );

    // 2. Validate schema constraints on field types and ranges.
    assert_eq!(obj["schema_version"].as_u64(), Some(1));
    assert!(obj["rev"].as_u64().unwrap() >= 1);
    assert!(["AUTO_PILOT", "HITL", "MANUAL"].contains(&obj["mode"].as_str().unwrap()));
    assert!(["am", "duong"].contains(&obj["mode_ea"].as_str().unwrap()));
    let vol = obj["volume"].as_f64().unwrap();
    assert!((0.01..=0.10).contains(&vol));
    let mult = obj["multiplier"].as_f64().unwrap();
    assert!((1.0..=2.0).contains(&mult));
    assert!(obj["volume_cap_tier"].as_u64().unwrap() <= 4);
    let dist = obj["distance"].as_i64().unwrap();
    assert!((20..=2000).contains(&dist));
    let tp = obj["takeprofit"].as_i64().unwrap();
    assert!((20..=200).contains(&tp));
    assert!(obj["stoploss"].as_f64().unwrap() <= 0.0);
    assert!(obj["avg_buy"].is_number());
    assert!(obj["avg_sell"].is_number());
    assert!(obj["news_guard"].is_object());
    assert!(obj["news_guard"]["event_time_utc"].is_i64());

    // 3. Round-trip Vietnamese UTF-8 through atomic disk write/read & SQLite.
    let tmp = temp_dir("schema_utf8");
    let files_dir = tmp.join("omt_bridge");
    write_strategy_atomic(&files_dir, &strat).unwrap();
    let disk_read = read_strategy_file(&files_dir, &strat.login).unwrap().unwrap();
    assert_eq!(disk_read, strat);
    assert_eq!(disk_read.analysis_vi, strat.analysis_vi);
    assert_eq!(disk_read.keyframes[0].note, strat.keyframes[0].note);

    let db_path = tmp.join("tradewire.db");
    sqlite::init_db(&db_path).unwrap();
    sqlite::save_strategy(&db_path, &strat, "MANUAL").unwrap();
    let db_read = sqlite::load_latest_strategy(&db_path, &strat.login)
        .unwrap()
        .unwrap();
    assert_eq!(db_read.analysis_vi, strat.analysis_vi);
    assert_eq!(db_read.keyframes[1].note, strat.keyframes[1].note);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn acceptance_tc_a01_a02_detector_and_injector_deploy_resources() {
    let tmp = temp_dir("a01_a02_injector");

    // Verify bundled all-in-one resources in src-tauri/resources exist and are non-empty.
    let resources_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources");
    for required_file in ["TradeWire_EA.ex5", "TradeWire.tpl"] {
        let p = resources_dir.join(required_file);
        assert!(p.is_file(), "Missing bundled resource {:?}", p);
        let meta = fs::metadata(&p).unwrap();
        assert!(meta.len() > 0, "Bundled resource {:?} must be non-empty", p);
    }

    // TC-A01: Standard MT5 install matched via origin.txt (UTF-16LE BOM and UTF-8 BOM).
    let exe_dir = tmp.join("C_Program_Files_MT5");
    fs::create_dir_all(&exe_dir).unwrap();

    let appdata_hash_1 = tmp.join("MetaQuotes_Terminal_AAA111");
    fs::create_dir_all(&appdata_hash_1).unwrap();
    let mut utf16 = vec![0xFFu8, 0xFEu8];
    for u in format!("{}\\", exe_dir.to_string_lossy()).encode_utf16() {
        utf16.extend_from_slice(&u.to_le_bytes());
    }
    fs::write(appdata_hash_1.join("origin.txt"), utf16).unwrap();

    let (df_std, portable_std) =
        resolve_data_folder(&exe_dir, false, &[appdata_hash_1.clone()]).unwrap();
    assert_eq!(df_std, appdata_hash_1);
    assert!(!portable_std);

    // TC-A02: /portable flag overrides origin.txt and uses exe_dir.
    let (df_port, portable_flag) =
        resolve_data_folder(&exe_dir, true, &[appdata_hash_1.clone()]).unwrap();
    assert_eq!(df_port, exe_dir);
    assert!(portable_flag);

    // Also test injector deployment into temp MT5 data folder (all-in-one EA + template).
    let report = inject_resources(&resources_dir, &df_std).unwrap();
    assert_eq!(report.copied_files.len(), 2);

    let deployed_ea = df_std.join("MQL5").join("Experts").join("TradeWire_EA.ex5");
    let deployed_tpl = df_std
        .join("MQL5")
        .join("Profiles")
        .join("Templates")
        .join("TradeWire.tpl");
    let deployed_bridge = bridge_dir(&df_std);

    assert!(deployed_ea.is_file());
    assert!(deployed_tpl.is_file());
    assert!(deployed_bridge.is_dir());

    assert_eq!(
        fs::metadata(&deployed_ea).unwrap().len(),
        fs::metadata(resources_dir.join("TradeWire_EA.ex5")).unwrap().len()
    );
    assert_eq!(
        fs::metadata(&deployed_tpl).unwrap().len(),
        fs::metadata(resources_dir.join("TradeWire.tpl")).unwrap().len()
    );

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn acceptance_tc_c01_concurrent_atomic_write_stress() {
    let tmp = temp_dir("tc_c01_stress");
    let files_dir = bridge_dir(&tmp);
    fs::create_dir_all(&files_dir).unwrap();

    let login = "184185280";
    let done = Arc::new(AtomicBool::new(false));
    let errors = Arc::new(Mutex::new(Vec::<String>::new()));
    let max_rev_seen = Arc::new(Mutex::new(0u64));

    // Seed initial state.json and ack.json so readers exercise all 3 files simultaneously.
    let mut initial = CockpitState::default().strategy;
    initial.rev = 1;
    initial.login = login.to_string();
    write_strategy_atomic(&files_dir, &initial).unwrap();
    write_atomic_json(
        &files_dir.join("state.json"),
        &json!({
            "connected": true,
            "login": login,
            "symbol": "XAUUSD",
            "bid": 3641.65,
            "ask": 3641.81,
            "equity": 13177.84,
            "balance": 13182.64,
            "floating_usd": -4.80,
            "floating_pips": -48,
            "open_lots": 0.09,
            "avg_buy": 3641.73,
            "avg_sell": null,
            "btc_open": false,
            "daily_pnl_cents": 145,
            "daily_goal_cents": 200,
            "overlay_attached": true,
            "last_sync_ms": 250
        })
        .to_string(),
    );
    write_atomic_json(
        &files_dir.join("ack.json"),
        &json!({
            "rev": 1,
            "login": login,
            "applied_at": 1766674200,
            "status": "ok",
            "error": null
        })
        .to_string(),
    );

    let reader_dir = files_dir.clone();
    let reader_done = done.clone();
    let reader_errs = errors.clone();
    let reader_max = max_rev_seen.clone();
    let reader_handle = thread::spawn(move || {
        let mut last_rev = 0u64;
        while !reader_done.load(Ordering::SeqCst) {
            match read_strategy_file(&reader_dir, login) {
                Ok(Some(s)) => {
                    if s.rev < last_rev {
                        reader_errs.lock().unwrap().push(format!(
                            "Non-monotonic rev: {} -> {}",
                            last_rev, s.rev
                        ));
                    }
                    last_rev = s.rev;
                    let mut m = reader_max.lock().unwrap();
                    if s.rev > *m {
                        *m = s.rev;
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    reader_errs
                        .lock()
                        .unwrap()
                        .push(format!("strategy read error: {}", e));
                }
            }

            if let Err(e) = read_state_snapshot(&reader_dir) {
                reader_errs
                    .lock()
                    .unwrap()
                    .push(format!("state.json read error: {}", e));
            }
            if let Err(e) = read_ack_status(&reader_dir) {
                reader_errs
                    .lock()
                    .unwrap()
                    .push(format!("ack.json read error: {}", e));
            }
            thread::sleep(Duration::from_millis(5));
        }
    });

    // Writer emits 50 sequential revisions (rev 1..=50) at 15ms intervals alongside state/ack updates.
    for rev in 1..=50u64 {
        let mut strat = initial.clone();
        strat.rev = rev;
        strat.analysis_vi = format!("Cập nhật tự động lần #{} — giữ kỷ luật vùng giá.", rev);
        write_strategy_atomic(&files_dir, &strat).unwrap();

        write_atomic_json(
            &files_dir.join("state.json"),
            &json!({
                "connected": true,
                "login": login,
                "symbol": "XAUUSD",
                "bid": 3641.0 + rev as f64 * 0.05,
                "ask": 3641.2 + rev as f64 * 0.05,
                "equity": 13177.84,
                "balance": 13182.64,
                "floating_usd": -4.80,
                "floating_pips": -48,
                "open_lots": 0.09,
                "avg_buy": 3641.73,
                "avg_sell": null,
                "btc_open": false,
                "daily_pnl_cents": 145,
                "daily_goal_cents": 200,
                "overlay_attached": true,
                "last_sync_ms": 250
            })
            .to_string(),
        );
        write_atomic_json(
            &files_dir.join("ack.json"),
            &json!({
                "rev": rev,
                "login": login,
                "applied_at": 1766674200 + rev as i64,
                "status": "ok",
                "error": null
            })
            .to_string(),
        );
        thread::sleep(Duration::from_millis(15));
    }

    done.store(true, Ordering::SeqCst);
    reader_handle.join().unwrap();

    let errs = errors.lock().unwrap();
    assert!(errs.is_empty(), "Concurrent read errors: {:?}", *errs);

    let final_strat = read_strategy_file(&files_dir, login).unwrap().unwrap();
    let final_ack = read_ack_status(&files_dir).unwrap();
    assert_eq!(final_strat.rev, 50);
    assert_eq!(final_ack.rev, 50);
    assert!(*max_rev_seen.lock().unwrap() > 0);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn acceptance_tc_b02_local_news_guard_window_without_disk_rewrites() {
    let tmp = temp_dir("tc_b02_news");
    let files_dir = bridge_dir(&tmp);
    fs::create_dir_all(&files_dir).unwrap();

    let event_time: i64 = 1_766_674_200;

    // Boundary checks on [-900s, +900s]
    assert!(!is_pre_news_window(event_time, event_time - 901));
    assert!(is_pre_news_window(event_time, event_time - 900));
    assert!(is_pre_news_window(event_time, event_time));
    assert!(is_pre_news_window(event_time, event_time + 900));
    assert!(!is_pre_news_window(event_time, event_time + 901));

    // Write strategy_<login>.json with static event_time_utc 16 minutes in the future.
    let now = Utc::now().timestamp();
    let future_event = now + 960;
    let mut strat = CockpitState::default().strategy;
    strat.news_guard = Some(NewsGuard {
        title: "USD CPI m/m".to_string(),
        impact: "HIGH".to_string(),
        event_time_utc: future_event,
        pre_news_active: false,
        min_distance: 120,
    });
    let strat_path = write_strategy_atomic(&files_dir, &strat).unwrap();
    let initial_mtime = fs::metadata(&strat_path).unwrap().modified().unwrap();

    // Write news.json for T+600s (inside [-900s, +900s]) and collect inputs.
    let near_event = now + 600;
    fs::write(
        files_dir.join("news.json"),
        json!([{
            "title": "USD CPI m/m",
            "currency": "USD",
            "impact": "HIGH",
            "event_time_utc": near_event
        }])
        .to_string(),
    )
    .unwrap();

    let parsed = parse_next_usd_high_news(
        &fs::read_to_string(files_dir.join("news.json")).unwrap(),
        now,
    )
    .unwrap();
    assert_eq!(parsed.event_time_utc, near_event);

    let cockpit = CockpitState::default();
    let bundle = collect_inputs_with_dir(&cockpit, Some(&files_dir));
    assert!(bundle.pre_news_active);
    assert_eq!(bundle.next_usd_high_news.unwrap().title, "USD CPI m/m");

    // Verify strategy_<login>.json was NOT rewritten during local input evaluation.
    let after_mtime = fs::metadata(&strat_path).unwrap().modified().unwrap();
    assert_eq!(initial_mtime, after_mtime);

    let _ = fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn acceptance_tc_d01_to_d05_priority_btc_reserve_and_fallbacks() {
    // TC-D01 & D02: TP clamp [20, 200], lots >= 0.51 immediate HOLD_GRID
    let mut s = CockpitState::default().strategy;
    s.takeprofit = 5;
    enforce_guardrails(&mut s, 10000.0);
    assert_eq!(s.takeprofit, 20);
    s.takeprofit = 500;
    enforce_guardrails(&mut s, 10000.0);
    assert_eq!(s.takeprofit, 200);

    enforce_guardrails_with_context(&mut s, 10000.0, 0.52, None);
    assert!(s.hold_grid);
    assert!(s.buy_zone.is_none());
    assert!(s.sell_zone.is_none());
    assert_eq!(s.distance, 2000);
    assert_eq!(s.takeprofit, 20);

    // TC-D03: Simultaneous KEYFRAME_HIT(BUY) + COMPOSE + ALARM_0.51 -> ALARM_0.51 wins, buy_zone is None
    let mut q = TriggerQueue::new();
    q.push(TriggerKind::Keyframe, "KEYFRAME_HIT(BUY)");
    q.push(TriggerKind::Manual, "COMPOSE");
    q.push(TriggerKind::Alarm, "ALARM_0.51");
    assert_eq!(q.pop().unwrap().kind, TriggerKind::Manual);
    assert_eq!(q.pop().unwrap().kind, TriggerKind::Alarm);
    assert_eq!(q.pop().unwrap().kind, TriggerKind::Keyframe);

    // Async race: slow KEYFRAME(BUY) + COMPOSE + immediate ALARM_0.51
    let tmp = temp_dir("tc_d03_race");
    let db_path = tmp.join("tradewire.db");
    sqlite::init_db(&db_path).unwrap();
    let files_dir = bridge_dir(&tmp);
    fs::create_dir_all(&files_dir).unwrap();

    let state = AppState::new(db_path.clone());
    *state.mt5_files_dir.lock().unwrap() = Some(files_dir.clone());
    {
        let mut g = state.inner.lock().unwrap();
        g.account.open_lots = 0.52;
    }

    let buy_proposal_body = json!({
        "candidates": [{
            "content": {
                "parts": [{
                    "text": json!({
                        "buy_zone": { "low": 3625.0, "high": 3630.0 },
                        "sell_zone": null,
                        "distance": 80,
                        "takeprofit": 35,
                        "analysis_vi": "Keyframe BUY proposal",
                        "keyframes": []
                    }).to_string()
                }]
            }
        }]
    })
    .to_string();

    let (kf_url, _, kf_handle) = spawn_mock_http_server("HTTP/1.1 200 OK", &buy_proposal_body, 200);
    {
        let _guard = ENV_LOCK.lock().unwrap();
        std::env::set_var("GEMINI_API_KEY", "test-key");
    }

    let st_kf = state.clone();
    let kf_task = tokio::spawn(async move {
        submit_compose(
            None,
            &st_kf,
            TriggerKind::Keyframe,
            "KEYFRAME_HIT(BUY)",
            Some("BUY"),
            false,
            Some(&kf_url),
        )
        .await
    });

    let st_comp = state.clone();
    let comp_task = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(20)).await;
        submit_compose(
            None,
            &st_comp,
            TriggerKind::Manual,
            "COMPOSE",
            None,
            true,
            None,
        )
        .await
    });

    tokio::time::sleep(Duration::from_millis(40)).await;
    let alarm = execute_hold_grid(None, &state, TriggerKind::Alarm, "ALARM_0.51").unwrap();
    assert!(alarm.hold_grid);
    assert!(alarm.buy_zone.is_none());
    assert!(alarm.sell_zone.is_none());
    assert_eq!(alarm.distance, 2000);
    assert_eq!(alarm.takeprofit, 20);

    let _ = kf_task.await.unwrap();
    let _ = comp_task.await.unwrap();
    let _ = kf_handle.join();

    let final_s = state.inner.lock().unwrap().strategy.clone();
    assert!(final_s.hold_grid);
    assert!(final_s.buy_zone.is_none());
    assert!(final_s.sell_zone.is_none());
    assert_eq!(final_s.distance, 2000);

    // TC-D04: BTC lock removed -> available equity equals full symbol equity
    assert_eq!(compute_xau_available_equity(5000.0), 5000.0);
    let (clamped_sl, force_hold, warn) = validate_stoploss_risk(-600000.0, 5000.0);
    assert_eq!(clamped_sl, -500000.0);
    assert!(!force_hold);
    assert!(warn.is_some());

    let mut s_btc = CockpitState::default().strategy;
    s_btc.stoploss = -600000.0;
    s_btc.volume_cap_tier = 4;
    enforce_guardrails(&mut s_btc, 5000.0);
    assert_eq!(s_btc.stoploss, -500000.0);
    assert_eq!(s_btc.volume_cap_tier, 4);

    // TC-D05: HTTP 429, HTTP 503, and malformed JSON -> Conservative Fallback
    let cockpit = CockpitState::default();
    let bundle = collect_inputs_with_dir(&cockpit, None);

    for (status, body) in [
        ("HTTP/1.1 429 Too Many Requests", "{}"),
        ("HTTP/1.1 503 Service Unavailable", "upstream unavailable"),
        (
            "HTTP/1.1 200 OK",
            r#"{"candidates":[{"content":{"parts":[{"text":"{not valid json"}]}}]}"#,
        ),
    ] {
        let (url, _, h) = spawn_mock_http_server(status, body, 0);
        let res =
            compose_with_gemini_with_key(&url, "test-key", &bundle, &cockpit.strategy, false).await;
        let _ = h.join();
        assert!(res.used_fallback, "Expected fallback for {}", status);
        assert_eq!(res.strategy.model_used, "fallback-conservative");
        assert!(res.strategy.distance >= 120);
    }

    let _ = fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn acceptance_abnormal_cases_corrupt_files_missing_key_and_restart_rev_hydration() {
    let tmp = temp_dir("abnormal_cases");
    let files_dir = bridge_dir(&tmp);
    fs::create_dir_all(&files_dir).unwrap();

    // 1. Corrupt & empty state.json and ack.json return clean Err (never panic)
    fs::write(files_dir.join("state.json"), "{corrupt json").unwrap();
    assert!(read_state_snapshot(&files_dir).is_err());

    fs::write(files_dir.join("state.json"), "   ").unwrap();
    assert!(read_state_snapshot(&files_dir).is_err());

    fs::write(files_dir.join("ack.json"), "{bad ack").unwrap();
    assert!(read_ack_status(&files_dir).is_err());

    fs::write(files_dir.join("ack.json"), "").unwrap();
    assert!(read_ack_status(&files_dir).is_err());

    // Empty strategy_<login>.json returns Ok(None); corrupt returns Err
    fs::write(files_dir.join("strategy_184185280.json"), "   ").unwrap();
    assert!(read_strategy_file(&files_dir, "184185280")
        .unwrap()
        .is_none());

    fs::write(files_dir.join("strategy_184185280.json"), "{broken").unwrap();
    assert!(read_strategy_file(&files_dir, "184185280").is_err());

    // 2. Missing GEMINI_API_KEY -> Conservative Fallback
    let cockpit = CockpitState::default();
    let bundle = collect_inputs_with_dir(&cockpit, None);
    let res_missing =
        compose_with_gemini_with_key("http://127.0.0.1:1", "", &bundle, &cockpit.strategy, false)
            .await;
    assert!(res_missing.used_fallback);
    assert_eq!(res_missing.strategy.model_used, "fallback-conservative");
    assert!(res_missing.strategy.analysis_vi.contains("GEMINI_API_KEY"));

    // 3. Restart rev hydration preserves rev > 105 from SQLite/disk
    let db_path = tmp.join("tradewire.db");
    sqlite::init_db(&db_path).unwrap();

    let mut disk_strat = CockpitState::default().strategy;
    disk_strat.login = "999001".to_string();
    disk_strat.rev = 210;
    write_strategy_atomic(&files_dir, &disk_strat).unwrap();

    let mut db_strat = disk_strat.clone();
    db_strat.rev = 225;
    sqlite::save_strategy(&db_path, &db_strat, "COMPOSE").unwrap();

    let fresh_state = AppState::new(db_path.clone());
    assert_eq!(fresh_state.inner.lock().unwrap().strategy.rev, 105);

    let needs_disk_sync = hydrate_strategy_for_login(&fresh_state, Some(&files_dir), "999001");
    assert!(needs_disk_sync);
    assert_eq!(fresh_state.inner.lock().unwrap().strategy.rev, 225);

    // Also verify disk > sqlite case (e.g. disk=240, sqlite=225)
    let mut newer_disk = db_strat.clone();
    newer_disk.rev = 240;
    write_strategy_atomic(&files_dir, &newer_disk).unwrap();

    let fresh_state_2 = AppState::new(db_path);
    let needs_disk_sync_2 =
        hydrate_strategy_for_login(&fresh_state_2, Some(&files_dir), "999001");
    assert!(!needs_disk_sync_2);
    assert_eq!(fresh_state_2.inner.lock().unwrap().strategy.rev, 240);

    let _ = fs::remove_dir_all(&tmp);
}
