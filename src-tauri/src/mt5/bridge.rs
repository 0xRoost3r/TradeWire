use crate::composer::guardrails::compute_xau_available_equity;
use crate::state::{AckStatus, Mt5AccountSnapshot, StrategyContract};
use anyhow::{Context, Result};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Bridge folder name inside `<DataFolder>\MQL5\Files\`.
pub const BRIDGE_DIR_NAME: &str = "omt_bridge";

pub fn bridge_dir(data_folder: &Path) -> PathBuf {
    data_folder.join("MQL5").join("Files").join(BRIDGE_DIR_NAME)
}

/// Reads a file with a brief retry loop (3 × 15ms) to survive transient Windows
/// sharing violations when MT5 is atomically replacing a file.
pub fn read_string_with_retry(path: &Path) -> std::io::Result<String> {
    let mut last_err = None;
    for attempt in 0..3 {
        match fs::read_to_string(path) {
            Ok(s) => return Ok(s),
            Err(e) => {
                last_err = Some(e);
                if attempt < 2 {
                    thread::sleep(Duration::from_millis(15));
                }
            }
        }
    }
    Err(last_err.unwrap_or_else(|| std::io::Error::new(std::io::ErrorKind::Other, "read failed")))
}

fn is_transient_windows_lock(err: &std::io::Error) -> bool {
    if err.kind() == std::io::ErrorKind::PermissionDenied {
        return true;
    }
    matches!(err.raw_os_error(), Some(5 | 32 | 33))
}

fn rename_with_retry(tmp: &Path, target: &Path) -> std::io::Result<()> {
    let mut last_err = None;
    for attempt in 0..5 {
        match fs::rename(tmp, target) {
            Ok(()) => return Ok(()),
            Err(e) => {
                let retryable = is_transient_windows_lock(&e);
                last_err = Some(e);
                if retryable && attempt < 4 {
                    thread::sleep(Duration::from_millis(15));
                    continue;
                }
                break;
            }
        }
    }
    Err(last_err.unwrap_or_else(|| std::io::Error::new(std::io::ErrorKind::Other, "rename failed")))
}

/// Atomically writes `strategy_<login>.json` via temp file + rename so MT5 never
/// reads a partially written JSON payload. Retries brief Windows sharing violations.
pub fn write_strategy_atomic(files_dir: &Path, strategy: &StrategyContract) -> Result<PathBuf> {
    fs::create_dir_all(files_dir)?;
    let target = files_dir.join(format!("strategy_{}.json", strategy.login));
    let tmp = files_dir.join(format!("strategy_{}.json.tmp", strategy.login));

    let payload = serde_json::to_string_pretty(strategy)?;
    fs::write(&tmp, payload.as_bytes())
        .with_context(|| format!("Failed writing temp strategy file {:?}", tmp))?;
    rename_with_retry(&tmp, &target)
        .with_context(|| format!("Failed atomic rename {:?} -> {:?}", tmp, target))?;

    Ok(target)
}

/// Reads existing `strategy_<login>.json` on disk (used for restart `rev` hydration).
pub fn read_strategy_file(files_dir: &Path, login: &str) -> Result<Option<StrategyContract>> {
    let path = files_dir.join(format!("strategy_{}.json", login));
    if !path.is_file() {
        return Ok(None);
    }
    let raw = read_string_with_retry(&path)
        .with_context(|| format!("Failed reading strategy file {:?}", path))?;
    let trimmed = raw.trim().trim_start_matches('\u{feff}');
    if trimmed.is_empty() {
        return Ok(None);
    }
    let parsed: StrategyContract = serde_json::from_str(trimmed)?;
    Ok(Some(parsed))
}

/// Detects Cent accounts using currency code (`USC`, `CNT`, `USX`, `EUC`,
/// `EURC`, `GBPC`, `*CENT*`), explicit `is_cent`, or Exness lowercase `'c'` suffix.
pub fn is_cent_snapshot(snapshot: &Mt5AccountSnapshot) -> bool {
    if let Some(flag) = snapshot.is_cent {
        return flag;
    }
    if let Some(ref cur) = snapshot.currency {
        let u = cur.trim().to_uppercase();
        if matches!(u.as_str(), "USC" | "CNT" | "USX" | "EUC" | "EURC" | "GBPC")
            || u.contains("CENT")
        {
            return true;
        }
    }
    let sym = snapshot.symbol.trim();
    sym.len() >= 7 && sym.ends_with('c')
}

/// Ensures `equity`, `balance`, and `floating_usd` are always normalized to USD.
/// Never double-divides when `units_normalized == Some(true)`.
pub fn normalize_snapshot_to_usd(snapshot: &mut Mt5AccountSnapshot) {
    let cent = is_cent_snapshot(snapshot);
    snapshot.is_cent = Some(cent);

    if cent && snapshot.units_normalized != Some(true) {
        snapshot.equity /= 100.0;
        snapshot.balance /= 100.0;
        snapshot.floating_usd /= 100.0;
        snapshot.units_normalized = Some(true);
    }
    snapshot.xau_available_equity = compute_xau_available_equity(snapshot.equity);
}

/// Reads MT5 `state.json` emitted by `TradeWire_EA.ex5`.
pub fn read_state_snapshot(files_dir: &Path) -> Result<Mt5AccountSnapshot> {
    let path = files_dir.join("state.json");
    let raw = read_string_with_retry(&path)
        .with_context(|| format!("Failed reading MT5 state file {:?}", path))?;
    let trimmed = raw.trim().trim_start_matches('\u{feff}');
    let mut snapshot: Mt5AccountSnapshot = serde_json::from_str(trimmed)?;
    normalize_snapshot_to_usd(&mut snapshot);
    Ok(snapshot)
}

/// Reads MT5 `ack.json` emitted by `TradeWire_EA.ex5`.
pub fn read_ack_status(files_dir: &Path) -> Result<AckStatus> {
    let path = files_dir.join("ack.json");
    let raw = read_string_with_retry(&path)
        .with_context(|| format!("Failed reading MT5 ack file {:?}", path))?;
    let trimmed = raw.trim().trim_start_matches('\u{feff}');
    let ack: AckStatus = serde_json::from_str(trimmed)?;
    Ok(ack)
}

#[derive(Debug, Clone)]
pub enum BridgeEvent {
    StateUpdated(Mt5AccountSnapshot),
    AckUpdated(AckStatus),
    NewsUpdated,
}

/// RAII handle that cleanly stops and joins the `notify::RecommendedWatcher` thread
/// when dropped or explicitly stopped (e.g. when MT5 exits or changes Data Folder).
pub struct BridgeWatcherHandle {
    stop_flag: Arc<AtomicBool>,
    join_handle: Option<JoinHandle<()>>,
    pub files_dir: PathBuf,
}

impl BridgeWatcherHandle {
    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for BridgeWatcherHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Watches `MQL5/Files/omt_bridge/` for `state.json`, `ack.json`, and `news.json`
/// using OS file notifications, returning a `BridgeWatcherHandle` for clean shutdown.
pub fn watch_bridge_files<F>(files_dir: PathBuf, mut on_event: F) -> Result<BridgeWatcherHandle>
where
    F: FnMut(BridgeEvent) + Send + 'static,
{
    fs::create_dir_all(&files_dir)?;
    let stop_flag = Arc::new(AtomicBool::new(false));
    let thread_stop = stop_flag.clone();
    let watched_dir = files_dir.clone();

    let (tx, rx) = channel::<notify::Result<Event>>();
    let mut watcher: RecommendedWatcher = notify::recommended_watcher(tx)?;
    watcher.watch(&watched_dir, RecursiveMode::NonRecursive)?;

    let join_handle = thread::spawn(move || {
        // Keep watcher alive inside the worker thread until stop_flag is set.
        let _watcher = watcher;
        while !thread_stop.load(Ordering::SeqCst) {
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(Ok(event)) => {
                    let mut touched_state = false;
                    let mut touched_ack = false;
                    let mut touched_news = false;

                    for p in &event.paths {
                        match p.file_name().and_then(|n| n.to_str()) {
                            Some("state.json") => touched_state = true,
                            Some("ack.json") => touched_ack = true,
                            Some("news.json") => touched_news = true,
                            _ => {}
                        }
                    }

                    if touched_state {
                        if let Ok(snapshot) = read_state_snapshot(&watched_dir) {
                            on_event(BridgeEvent::StateUpdated(snapshot));
                        }
                    }
                    if touched_ack {
                        if let Ok(ack) = read_ack_status(&watched_dir) {
                            on_event(BridgeEvent::AckUpdated(ack));
                        }
                    }
                    if touched_news {
                        on_event(BridgeEvent::NewsUpdated);
                    }
                }
                Ok(Err(_)) => {}
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    });

    Ok(BridgeWatcherHandle {
        stop_flag,
        join_handle: Some(join_handle),
        files_dir,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_snapshot(
        symbol: &str,
        currency: Option<&str>,
        is_cent: Option<bool>,
        units_normalized: Option<bool>,
        equity: f64,
        balance: f64,
        floating: f64,
    ) -> Mt5AccountSnapshot {
        Mt5AccountSnapshot {
            connected: true,
            login: "123".to_string(),
            symbol: symbol.to_string(),
            bid: 3640.0,
            ask: 3640.2,
            digits: None,
            currency: currency.map(|s| s.to_string()),
            is_cent,
            units_normalized,
            equity,
            balance,
            floating_usd: floating,
            floating_pips: -10,
            open_lots: 0.02,
            avg_buy: None,
            avg_sell: None,
            btc_open: false,
            xau_available_equity: 0.0,
            daily_pnl_cents: 0,
            daily_goal_cents: 200,
            overlay_attached: true,
            last_sync_ms: 250,
        }
    }

    #[test]
    fn normalizes_unconverted_cent_account_to_usd() {
        let mut s = sample_snapshot("XAUUSDc", Some("USC"), None, None, 1_317_784.0, 1_318_264.0, -480.0);
        normalize_snapshot_to_usd(&mut s);
        assert_eq!(s.is_cent, Some(true));
        assert_eq!(s.units_normalized, Some(true));
        assert!((s.equity - 13_177.84).abs() < 1e-6);
        assert!((s.balance - 13_182.64).abs() < 1e-6);
        assert!((s.floating_usd - (-4.80)).abs() < 1e-6);
        assert!((s.xau_available_equity - 13_177.84).abs() < 1e-6);
    }

    #[test]
    fn does_not_double_divide_already_normalized_cent_snapshot() {
        let mut s = sample_snapshot("XAUUSDc", Some("USC"), Some(true), Some(true), 13_177.84, 13_182.64, -4.80);
        normalize_snapshot_to_usd(&mut s);
        assert!((s.equity - 13_177.84).abs() < 1e-6);
        assert!((s.balance - 13_182.64).abs() < 1e-6);
        assert!((s.floating_usd - (-4.80)).abs() < 1e-6);
    }
}
