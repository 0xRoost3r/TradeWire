use std::fs;
use std::path::{Path, PathBuf};
use sysinfo::System;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mt5Instance {
    pub pid: u32,
    pub exe_path: PathBuf,
    pub data_folder: PathBuf,
    /// true when launched with `/portable` (data folder sits next to terminal64.exe).
    pub portable: bool,
}

/// Scans running `terminal64.exe` processes and resolves each MT5 Data Folder:
/// - `/portable` -> folder containing terminal64.exe
/// - Standard install -> `%APPDATA%\MetaQuotes\Terminal\<hash>` matched via `origin.txt`
pub fn detect_mt5_instances() -> Vec<Mt5Instance> {
    let mut sys = System::new_all();
    sys.refresh_all();

    let terminal_roots = terminal_data_roots();
    let mut results = Vec::new();

    for (pid, proc_info) in sys.processes() {
        let name = proc_info.name().to_string_lossy().to_lowercase();
        if !name.contains("terminal64") {
            continue;
        }
        let Some(exe) = proc_info.exe() else {
            continue;
        };
        let Some(exe_dir) = exe.parent() else {
            continue;
        };

        let has_portable_flag = proc_info
            .cmd()
            .iter()
            .any(|a| a.to_string_lossy().to_lowercase() == "/portable");

        if let Some((data_folder, portable)) =
            resolve_data_folder(exe_dir, has_portable_flag, &terminal_roots)
        {
            results.push(Mt5Instance {
                pid: pid.as_u32(),
                exe_path: exe.to_path_buf(),
                data_folder,
                portable,
            });
        }
    }

    results.sort_by_key(|inst| inst.pid);
    results
}

/// Pure helper resolving `(data_folder, portable)` for a given `terminal64.exe` directory.
pub fn resolve_data_folder(
    exe_dir: &Path,
    has_portable_flag: bool,
    terminal_roots: &[PathBuf],
) -> Option<(PathBuf, bool)> {
    if has_portable_flag {
        return Some((exe_dir.to_path_buf(), true));
    }

    if let Some(data_folder) = match_origin_txt(terminal_roots, exe_dir) {
        return Some((data_folder, false));
    }

    if exe_dir.join("MQL5").is_dir() {
        // Portable install without flag visible in cmdline: MQL5 lives beside the exe.
        return Some((exe_dir.to_path_buf(), true));
    }

    None
}

pub fn terminal_data_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(appdata) = std::env::var("APPDATA") {
        let path = PathBuf::from(appdata).join("MetaQuotes").join("Terminal");
        if let Ok(entries) = fs::read_dir(path) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    roots.push(p);
                }
            }
        }
    }
    roots
}

fn norm(s: &str) -> String {
    s.trim()
        .trim_end_matches(['\\', '/'])
        .to_lowercase()
        .replace('/', "\\")
}

fn match_origin_txt(roots: &[PathBuf], exe_dir: &Path) -> Option<PathBuf> {
    let normalized_exe = norm(&exe_dir.to_string_lossy());
    for root in roots {
        let origin = root.join("origin.txt");
        if !origin.is_file() {
            continue;
        }
        if let Ok(content) = read_origin_file(&origin) {
            if norm(&content) == normalized_exe {
                return Some(root.clone());
            }
        }
    }
    None
}

pub fn read_origin_file(path: &Path) -> std::io::Result<String> {
    let bytes = fs::read(path)?;
    // MetaTrader writes origin.txt as UTF-16LE with BOM on Windows.
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let u16s: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return Ok(String::from_utf16_lossy(&u16s)
            .trim_matches('\0')
            .to_string());
    }
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return Ok(String::from_utf8_lossy(&bytes[3..]).to_string());
    }
    Ok(String::from_utf8_lossy(&bytes).to_string())
}
