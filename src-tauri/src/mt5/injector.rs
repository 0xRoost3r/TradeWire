use anyhow::Result;
use std::fs;
use std::path::Path;

pub struct InjectionReport {
    pub copied_files: Vec<String>,
    pub skipped_files: Vec<String>,
}

/// Copies pre-compiled `.ex5` binaries and `.tpl` backup template from
/// `resources_dir` into the detected MT5 Data Folder (`MQL5/`).
pub fn inject_resources(resources_dir: &Path, data_folder: &Path) -> Result<InjectionReport> {
    let targets = [
        ("TradeWire_EA.ex5", data_folder.join("MQL5").join("Experts")),
        (
            "TradeWire_Overlay.ex5",
            data_folder.join("MQL5").join("Indicators"),
        ),
        (
            "TradeWire.tpl",
            data_folder.join("MQL5").join("Profiles").join("Templates"),
        ),
    ];

    fs::create_dir_all(crate::mt5::bridge::bridge_dir(data_folder))?;

    let mut copied_files = Vec::new();
    let mut skipped_files = Vec::new();

    for (file_name, dest_dir) in targets {
        let src = resources_dir.join(file_name);
        if !src.is_file() {
            skipped_files.push(file_name.to_string());
            continue;
        }
        fs::create_dir_all(&dest_dir)?;
        let dest = dest_dir.join(file_name);
        fs::copy(&src, &dest)?;
        copied_files.push(dest.to_string_lossy().to_string());
    }

    Ok(InjectionReport {
        copied_files,
        skipped_files,
    })
}
