use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::OnceLock;

const RAW_ENGINE_CONFIG: &str = include_str!("../../engine.config.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EditionTier {
    #[serde(rename = "PRO_99K")]
    Pro99k,
    #[serde(rename = "GLOBAL_USD999")]
    GlobalUsd999,
    #[serde(rename = "FREE_0D")]
    Free0d,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineConfig {
    pub app_code: String,
    pub app_name: String,
    pub short_title: String,
    pub version: String,
    pub security_version: String,
    pub hwid_prefix: String,
    pub default_port: u16,
    pub edition: EditionTier,
    pub price_vnd: u64,
    pub price_formatted: String,
    pub combo10_price_vnd: u64,
    pub vip_all_price_vnd: u64,
    pub price_usd: String,
    pub vieneu_daemon_port: u16,
    pub vieneu_release_version: String,
}

static CONFIG_CELL: OnceLock<EngineConfig> = OnceLock::new();

pub fn engine_config() -> &'static EngineConfig {
    CONFIG_CELL.get_or_init(|| {
        serde_json::from_str(RAW_ENGINE_CONFIG)
            .expect("Invalid compile-time engine.config.json")
    })
}

/// Persistent app data root (`%LOCALAPPDATA%\BirkenGames\<appCode>` on Windows,
/// `~/Library/Application Support/BirkenGames/<appCode>` on macOS) so all user
/// data survives portable .exe moves and OTA updates cleanly.
pub fn app_data_dir() -> PathBuf {
    let cfg = engine_config();
    #[cfg(target_os = "windows")]
    {
        let base = std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("APPDATA"))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("BirkenGames").join(&cfg.app_code)
    }
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        home.join("Library")
            .join("Application Support")
            .join("BirkenGames")
            .join(&cfg.app_code)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        home.join(".local")
            .join("share")
            .join("BirkenGames")
            .join(&cfg.app_code)
    }
}

/// Cross-game shared Birken folder (`%LOCALAPPDATA%\BirkenShared` on Windows,
/// `~/Library/Application Support/BirkenShared` on macOS).
/// Stores `VieNeu-Rust` (~198 MB offline 48kHz voice pack + cloned host voices),
/// `recent-tiktok-channels.json`, `euler-sign-key.json`, and `community-zalo-profile.json`
/// so customers only install or configure ONCE across all 30+ Birken games!
pub fn birken_shared_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("BirkenShared")
    }
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        home.join("Library")
            .join("Application Support")
            .join("BirkenShared")
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        home.join(".local").join("share").join("BirkenShared")
    }
}

/// Hidden trial registry directory (`%APPDATA%\.<appCode>`) matching Round 7.2 standard.
pub fn appdata_trial_dir() -> PathBuf {
    let cfg = engine_config();
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("LOCALAPPDATA"))
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join(format!(".{}", cfg.app_code))
}
