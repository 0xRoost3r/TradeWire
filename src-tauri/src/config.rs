use crate::composer::guardrails::{
    normalize_mode_ea, BTC_RESERVE_LOCK_USD, MULTIPLIER_MAX, MULTIPLIER_MIN, VOLUME_MAX, VOLUME_MIN,
};
use crate::mt5::bridge::bridge_dir;
use crate::mt5::detector::Mt5Instance;
use crate::state::{configured_gemini_model, CockpitState, DEFAULT_GEMINI_MODEL};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AppSettings {
    /// "auto" | "instance" | "manual"
    #[serde(default = "default_mt5_link_mode")]
    pub mt5_link_mode: String,
    #[serde(default)]
    pub linked_data_folder: Option<String>,
    /// Optional saved Gemini API key (never logged to SQLite events or stdout).
    #[serde(default)]
    pub gemini_api_key: Option<String>,
    #[serde(default = "configured_gemini_model")]
    pub gemini_model: String,
    #[serde(default)]
    pub claude_api_key: Option<String>,
    #[serde(default = "default_claude_model")]
    pub claude_model: String,
    #[serde(default)]
    pub openai_api_key: Option<String>,
    #[serde(default = "default_openai_model")]
    pub openai_model: String,
    #[serde(default = "default_custom_base_url")]
    pub custom_base_url: String,
    #[serde(default)]
    pub custom_api_key: Option<String>,
    #[serde(default)]
    pub custom_model: String,
    /// "claude" | "openai" | "gemini" | "custom"
    #[serde(default = "default_ai_provider")]
    pub ai_provider: String,
    /// "AUTO_PILOT" | "HITL" | "MANUAL"
    #[serde(default = "default_operating_mode")]
    pub default_mode: String,
    #[serde(default = "default_symbol")]
    pub symbol: String,
    /// "am" | "duong"
    #[serde(default = "default_mode_ea")]
    pub mode_ea: String,
    #[serde(default = "default_volume")]
    pub volume: f64,
    #[serde(default = "default_multiplier")]
    pub multiplier: f64,
    #[serde(default = "default_stoploss_cents")]
    pub stoploss_cents: f64,
    #[serde(default = "default_btc_reserve_lock")]
    pub btc_reserve_lock: f64,
    #[serde(default = "default_daily_goal_cents")]
    pub daily_goal_cents: i32,
    #[serde(default)]
    pub mcp_enabled: bool,
    #[serde(default = "default_mcp_terminal_url")]
    pub mcp_terminal_url: String,
    #[serde(default = "default_mcp_metaeditor_url")]
    pub mcp_metaeditor_url: String,
    /// Optional MT5 MCP Bearer token (never logged to SQLite events or Journal).
    #[serde(default)]
    pub mcp_auth_token: Option<String>,
}

fn default_mt5_link_mode() -> String {
    "auto".to_string()
}
fn default_ai_provider() -> String {
    "gemini".to_string()
}
fn default_claude_model() -> String {
    "claude-sonnet-4-5".to_string()
}
fn default_openai_model() -> String {
    "gpt-4.1-mini".to_string()
}
fn default_custom_base_url() -> String {
    "http://127.0.0.1:11434/v1".to_string()
}
fn default_operating_mode() -> String {
    "AUTO_PILOT".to_string()
}
fn default_symbol() -> String {
    "XAUUSD".to_string()
}
fn default_mode_ea() -> String {
    "am".to_string()
}
fn default_volume() -> f64 {
    0.02
}
fn default_multiplier() -> f64 {
    1.3
}
fn default_stoploss_cents() -> f64 {
    -10000.0
}
fn default_btc_reserve_lock() -> f64 {
    BTC_RESERVE_LOCK_USD
}
fn default_daily_goal_cents() -> i32 {
    200
}
fn default_mcp_terminal_url() -> String {
    "http://127.0.0.1:22346/mcp".to_string()
}
fn default_mcp_metaeditor_url() -> String {
    "http://127.0.0.1:22345/mcp".to_string()
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            mt5_link_mode: default_mt5_link_mode(),
            linked_data_folder: None,
            gemini_api_key: None,
            gemini_model: configured_gemini_model(),
            claude_api_key: None,
            claude_model: default_claude_model(),
            openai_api_key: None,
            openai_model: default_openai_model(),
            custom_base_url: default_custom_base_url(),
            custom_api_key: None,
            custom_model: String::new(),
            ai_provider: default_ai_provider(),
            default_mode: default_operating_mode(),
            symbol: default_symbol(),
            mode_ea: default_mode_ea(),
            volume: default_volume(),
            multiplier: default_multiplier(),
            stoploss_cents: default_stoploss_cents(),
            btc_reserve_lock: default_btc_reserve_lock(),
            daily_goal_cents: default_daily_goal_cents(),
            mcp_enabled: false,
            mcp_terminal_url: default_mcp_terminal_url(),
            mcp_metaeditor_url: default_mcp_metaeditor_url(),
            mcp_auth_token: None,
        }
    }
}

impl AppSettings {
    /// Normalizes and clamps all editable fields to safe guardrail bounds.
    pub fn sanitize(&mut self) {
        self.mt5_link_mode = match self.mt5_link_mode.trim().to_lowercase().as_str() {
            "instance" => "instance".to_string(),
            "manual" => "manual".to_string(),
            _ => "auto".to_string(),
        };

        self.linked_data_folder = self
            .linked_data_folder
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());

        self.gemini_api_key = self
            .gemini_api_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());

        let model = self.gemini_model.trim();
        self.gemini_model = if model.is_empty() {
            DEFAULT_GEMINI_MODEL.to_string()
        } else {
            model.to_string()
        };

        self.claude_api_key = self
            .claude_api_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        let cm = self.claude_model.trim();
        self.claude_model = if cm.is_empty() {
            default_claude_model()
        } else {
            cm.to_string()
        };

        self.openai_api_key = self
            .openai_api_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        let om = self.openai_model.trim();
        self.openai_model = if om.is_empty() {
            default_openai_model()
        } else {
            om.to_string()
        };

        let c_url = self.custom_base_url.trim();
        self.custom_base_url = if c_url.is_empty() {
            default_custom_base_url()
        } else {
            c_url.to_string()
        };
        self.custom_api_key = self
            .custom_api_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        self.custom_model = self.custom_model.trim().to_string();

        self.ai_provider = match self.ai_provider.trim().to_lowercase().as_str() {
            "claude" => "claude".to_string(),
            "openai" => "openai".to_string(),
            "custom" | "aiprovider" => "custom".to_string(),
            _ => "gemini".to_string(),
        };

        self.default_mode = match self.default_mode.trim().to_uppercase().as_str() {
            "HITL" => "HITL".to_string(),
            "MANUAL" => "MANUAL".to_string(),
            _ => "AUTO_PILOT".to_string(),
        };

        let sym = self.symbol.trim();
        self.symbol = if sym.is_empty() {
            "XAUUSD".to_string()
        } else {
            sym.to_string()
        };

        self.mode_ea = normalize_mode_ea(&self.mode_ea);

        if !self.volume.is_finite() {
            self.volume = default_volume();
        }
        self.volume = self.volume.clamp(VOLUME_MIN, VOLUME_MAX);

        if !self.multiplier.is_finite() {
            self.multiplier = default_multiplier();
        }
        self.multiplier = self.multiplier.clamp(MULTIPLIER_MIN, MULTIPLIER_MAX);

        if !self.stoploss_cents.is_finite() {
            self.stoploss_cents = default_stoploss_cents();
        } else if self.stoploss_cents > 0.0 {
            self.stoploss_cents = -self.stoploss_cents;
        }

        if !self.btc_reserve_lock.is_finite() || self.btc_reserve_lock < 0.0 {
            self.btc_reserve_lock = default_btc_reserve_lock();
        }

        if self.daily_goal_cents < 1 {
            self.daily_goal_cents = default_daily_goal_cents();
        }

        let mcp_url = self.mcp_terminal_url.trim();
        self.mcp_terminal_url = if mcp_url.is_empty() {
            default_mcp_terminal_url()
        } else {
            mcp_url.to_string()
        };

        let me_url = self.mcp_metaeditor_url.trim();
        self.mcp_metaeditor_url = if me_url.is_empty() {
            default_mcp_metaeditor_url()
        } else {
            me_url.to_string()
        };

        self.mcp_auth_token = self
            .mcp_auth_token
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DetectedMt5Dto {
    pub pid: u32,
    pub exe_path: String,
    pub data_folder: String,
    pub portable: bool,
    pub has_bridge_dir: bool,
    pub has_state_json: bool,
}

impl From<&Mt5Instance> for DetectedMt5Dto {
    fn from(inst: &Mt5Instance) -> Self {
        let bdir = bridge_dir(&inst.data_folder);
        Self {
            pid: inst.pid,
            exe_path: inst.exe_path.to_string_lossy().to_string(),
            data_folder: inst.data_folder.to_string_lossy().to_string(),
            portable: inst.portable,
            has_bridge_dir: bdir.is_dir(),
            has_state_json: bdir.join("state.json").is_file(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SettingsAutoFill {
    pub settings: AppSettings,
    /// "saved" | "env" | "none"
    pub api_key_source: String,
    /// "saved" | "env" | "default"
    pub model_source: String,
    pub detected_instances: Vec<DetectedMt5Dto>,
    pub active_data_folder: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LlmTestResult {
    pub ok: bool,
    pub latency_ms: u64,
    pub status_code: Option<u16>,
    pub message: String,
}

/// Pure resolver implementing precedence: Saved -> Env -> Current State/Default.
pub fn resolve_autofill_with_env(
    saved: Option<&AppSettings>,
    current: &CockpitState,
    env_api_key: Option<&str>,
    env_model: Option<&str>,
    detected_instances: Vec<DetectedMt5Dto>,
    active_data_folder: Option<String>,
) -> SettingsAutoFill {
    let mut s = match saved {
        Some(existing) => existing.clone(),
        None => AppSettings {
            ai_provider: current.ai_provider.clone(),
            default_mode: current.strategy.mode.clone(),
            symbol: current.strategy.symbol.clone(),
            mode_ea: current.strategy.mode_ea.clone(),
            volume: current.strategy.volume,
            multiplier: current.strategy.multiplier,
            stoploss_cents: current.strategy.stoploss,
            btc_reserve_lock: current.strategy.btc_reserve_lock,
            daily_goal_cents: current.account.daily_goal_cents,
            ..AppSettings::default()
        },
    };

    let clean_env_key = env_api_key
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(|v| v.to_string());
    let clean_env_model = env_model
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(|v| v.to_string());

    if s.claude_api_key.as_deref().is_none_or(|v| v.trim().is_empty()) {
        if let Ok(v) = std::env::var("ANTHROPIC_API_KEY") {
            let t = v.trim();
            if !t.is_empty() {
                s.claude_api_key = Some(t.to_string());
            }
        }
    }
    if s.openai_api_key.as_deref().is_none_or(|v| v.trim().is_empty()) {
        if let Ok(v) = std::env::var("OPENAI_API_KEY") {
            let t = v.trim();
            if !t.is_empty() {
                s.openai_api_key = Some(t.to_string());
            }
        }
    }
    if s.custom_api_key.as_deref().is_none_or(|v| v.trim().is_empty()) {
        if let Ok(v) = std::env::var("CUSTOM_AI_API_KEY") {
            let t = v.trim();
            if !t.is_empty() {
                s.custom_api_key = Some(t.to_string());
            }
        }
    }
    if saved.is_none() {
        if let Ok(v) = std::env::var("CUSTOM_AI_BASE_URL") {
            let t = v.trim();
            if !t.is_empty() {
                s.custom_base_url = t.to_string();
            }
        }
        if let Ok(v) = std::env::var("CUSTOM_AI_MODEL") {
            let t = v.trim();
            if !t.is_empty() {
                s.custom_model = t.to_string();
            }
        }
    }

    if s.mcp_auth_token
        .as_deref()
        .is_none_or(|v| v.trim().is_empty())
    {
        if let Ok(env_tok) = std::env::var("MT5_MCP_TOKEN") {
            let trimmed = env_tok.trim();
            if !trimmed.is_empty() {
                s.mcp_auth_token = Some(trimmed.to_string());
            }
        }
    }
    if let Ok(env_url) = std::env::var("MT5_MCP_URL") {
        let trimmed = env_url.trim();
        if !trimmed.is_empty() && saved.is_none() {
            s.mcp_terminal_url = trimmed.to_string();
        }
    }

    let api_key_source = if s
        .gemini_api_key
        .as_deref()
        .is_some_and(|v| !v.trim().is_empty())
    {
        "saved"
    } else if let Some(ek) = clean_env_key {
        s.gemini_api_key = Some(ek);
        "env"
    } else {
        "none"
    }
    .to_string();

    let model_source = if saved
        .map(|x| x.gemini_model.trim())
        .is_some_and(|v| !v.is_empty() && v != DEFAULT_GEMINI_MODEL)
    {
        "saved"
    } else if let Some(em) = clean_env_model {
        s.gemini_model = em;
        "env"
    } else {
        "default"
    }
    .to_string();

    s.sanitize();

    SettingsAutoFill {
        settings: s,
        api_key_source,
        model_source,
        detected_instances,
        active_data_folder,
    }
}

/// Resolves the effective `(api_key, model)` at runtime using Saved -> Env -> Default.
pub fn resolve_runtime_llm_credentials(settings: &AppSettings) -> (String, String) {
    let api_key = settings
        .gemini_api_key
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(|v| v.to_string())
        .or_else(|| {
            std::env::var("GEMINI_API_KEY")
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        })
        .unwrap_or_default();

    let model_trimmed = settings.gemini_model.trim();
    let model = if !model_trimmed.is_empty() {
        model_trimmed.to_string()
    } else {
        configured_gemini_model()
    };

    (api_key, model)
}

/// Picks the target MT5 Data Folder based on `settings.mt5_link_mode`.
pub fn select_target_data_folder(
    settings: &AppSettings,
    instances: &[Mt5Instance],
) -> Option<std::path::PathBuf> {
    match settings.mt5_link_mode.as_str() {
        "manual" => {
            if let Some(ref p) = settings.linked_data_folder {
                let path = Path::new(p);
                if path.is_dir() {
                    return Some(path.to_path_buf());
                }
            }
            None
        }
        "instance" => {
            if let Some(ref wanted) = settings.linked_data_folder {
                let norm = |s: &str| {
                    s.trim()
                        .trim_end_matches(['\\', '/'])
                        .to_lowercase()
                        .replace('/', "\\")
                };
                let wanted_n = norm(wanted);
                if let Some(found) = instances
                    .iter()
                    .find(|i| norm(&i.data_folder.to_string_lossy()) == wanted_n)
                {
                    return Some(found.data_folder.clone());
                }
            }
            instances.first().map(|i| i.data_folder.clone())
        }
        _ => instances.first().map(|i| i.data_folder.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autofill_precedence_saved_over_env_over_default() {
        let current = CockpitState::default();
        let saved = AppSettings {
            gemini_api_key: Some("saved-key".to_string()),
            gemini_model: "gemini-custom-model".to_string(),
            ..AppSettings::default()
        };

        let res = resolve_autofill_with_env(
            Some(&saved),
            &current,
            Some("env-key"),
            Some("env-model"),
            vec![],
            None,
        );
        assert_eq!(res.api_key_source, "saved");
        assert_eq!(res.settings.gemini_api_key.as_deref(), Some("saved-key"));
        assert_eq!(res.model_source, "saved");
        assert_eq!(res.settings.gemini_model, "gemini-custom-model");
    }

    #[test]
    fn autofill_falls_back_to_env_when_unsaved() {
        let current = CockpitState::default();
        let res = resolve_autofill_with_env(
            None,
            &current,
            Some("env-key-123"),
            Some("gemini-env-model"),
            vec![],
            None,
        );
        assert_eq!(res.api_key_source, "env");
        assert_eq!(res.settings.gemini_api_key.as_deref(), Some("env-key-123"));
        assert_eq!(res.model_source, "env");
        assert_eq!(res.settings.gemini_model, "gemini-env-model");
    }

    #[test]
    fn sanitize_clamps_invalid_trading_values() {
        let mut s = AppSettings {
            volume: 5.0,
            multiplier: 0.2,
            stoploss_cents: 2500.0,
            btc_reserve_lock: -100.0,
            daily_goal_cents: 0,
            symbol: "  XAUUSDc ".to_string(),
            mode_ea: "DUONG".to_string(),
            ..AppSettings::default()
        };
        s.sanitize();
        assert_eq!(s.volume, VOLUME_MAX);
        assert_eq!(s.multiplier, MULTIPLIER_MIN);
        assert_eq!(s.stoploss_cents, -2500.0);
        assert_eq!(s.btc_reserve_lock, BTC_RESERVE_LOCK_USD);
        assert_eq!(s.daily_goal_cents, 200);
        assert_eq!(s.symbol, "XAUUSDc");
        assert_eq!(s.mode_ea, "duong");
    }

    #[test]
    fn sqlite_settings_roundtrip() {
        let tmp_dir = std::env::temp_dir().join(format!("tw_cfg_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp_dir);
        let db_path = tmp_dir.join("test.db");

        crate::db::sqlite::init_db(&db_path).expect("init_db");
        let s = AppSettings {
            mt5_link_mode: "instance".to_string(),
            linked_data_folder: Some("C:\\MT5\\Data".to_string()),
            gemini_api_key: Some("secret-test-key".to_string()),
            gemini_model: "gemini-4-helium".to_string(),
            symbol: "XAUUSDc".to_string(),
            daily_goal_cents: 350,
            ..AppSettings::default()
        };
        crate::db::sqlite::save_settings(&db_path, &s).expect("save_settings");
        let loaded = crate::db::sqlite::load_settings(&db_path)
            .expect("load_settings")
            .expect("Some");
        assert_eq!(loaded.symbol, "XAUUSDc");
        assert_eq!(loaded.daily_goal_cents, 350);
        assert_eq!(loaded.gemini_api_key.as_deref(), Some("secret-test-key"));

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
