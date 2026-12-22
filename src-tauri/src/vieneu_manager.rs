//! Cross-Game Shared `VieNeu-TTS-Rust` (`48 kHz` Offline + 5-Second Host Zero-Shot Voice Cloning) Manager.
//! - Shared install root: `%LOCALAPPDATA%\BirkenShared\VieNeu-Rust` (Windows) / `~/Library/Application Support/BirkenShared/VieNeu-Rust` (macOS).
//! - Verified official `vuisme/VieNeu-TTS-Rust` `v0.2.6` binary release with strict SHA-256 + magic-byte checks.
//! - CPU-capped (`--threads 2` / `CANDLE_NUM_THREADS=2`, `--idle-timeout 60`) so OBS / TikTok LIVE Studio retains >= 80% CPU headroom.
//! - Zero-FFmpeg 48 kHz 16-bit PCM `.wav` validation & `POST /v1/voices/clone` integration returning `SECS` similarity score.

use crate::config::{birken_shared_dir, engine_config};
use crate::tiktok_webcast::SseFrame;
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::process::Command;
use tokio::sync::{broadcast, Mutex};

const WIN_X64_URL: &str =
    "https://github.com/vuisme/VieNeu-TTS-Rust/releases/download/v0.2.6/vieneu-windows-x86_64.zip";
const WIN_X64_SHA256: &str =
    "0a4640c7d27994735e3fa334f996b7d70d1869ef818833ab815079a1dc529fbd";

const MAC_ARM64_URL: &str =
    "https://github.com/vuisme/VieNeu-TTS-Rust/releases/download/v0.2.6/vieneu-macos-arm64.tar.gz";
const MAC_ARM64_SHA256: &str =
    "6dd7010421d67517f5d324f2450bc2858cc37aa646959d7eb537bfd9a8ec9dd9";

const MAC_X64_URL: &str =
    "https://github.com/vuisme/VieNeu-TTS-Rust/releases/download/v0.2.6/vieneu-macos-x86_64.tar.gz";
const MAC_X64_SHA256: &str =
    "21f0d943a6805f89c4a11920a416eea72d785185ae8303d4f69d75cf82e53c8f";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VieNeuVoiceItem {
    pub id: String,
    pub name: String,
    pub region: String,
    pub gender: String,
    pub is_cloned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VieNeuStatus {
    pub state: String, // "not_installed" | "installing" | "ready" | "running" | "error"
    pub progress_pct: u8,
    pub message: String,
    pub shared_dir: String,
    pub daemon_port: u16,
    pub binary_installed: bool,
    pub model_installed: bool,
    pub daemon_healthy: bool,
    pub voices: Vec<VieNeuVoiceItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceCloneResult {
    pub ok: bool,
    pub voice_id: String,
    pub name: String,
    pub secs_score: Option<f64>,
    pub message: String,
}

pub fn vieneu_home_dir() -> PathBuf {
    birken_shared_dir().join("VieNeu-Rust")
}

pub fn vieneu_binary_path() -> PathBuf {
    let home = vieneu_home_dir();
    #[cfg(target_os = "windows")]
    {
        let direct = home.join("vieneu.exe");
        if direct.exists() {
            return direct;
        }
        let bin_sub = home.join("bin").join("vieneu.exe");
        if bin_sub.exists() {
            return bin_sub;
        }
        direct
    }
    #[cfg(not(target_os = "windows"))]
    {
        let direct = home.join("vieneu");
        if direct.exists() {
            return direct;
        }
        let bin_sub = home.join("bin").join("vieneu");
        if bin_sub.exists() {
            return bin_sub;
        }
        direct
    }
}

fn has_gguf_model_on_disk(home: &Path) -> bool {
    fn scan(dir: &Path, depth: u8) -> bool {
        if depth > 3 {
            return false;
        }
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() {
                    if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
                        if ext.eq_ignore_ascii_case("gguf") {
                            return true;
                        }
                    }
                } else if p.is_dir() && scan(&p, depth + 1) {
                    return true;
                }
            }
        }
        false
    }
    scan(home, 0)
}

pub fn default_preset_voices() -> Vec<VieNeuVoiceItem> {
    vec![
        VieNeuVoiceItem {
            id: "Binh".into(),
            name: "Bình (Nam Miền Bắc • MC Trầm Ấm)".into(),
            region: "Miền Bắc".into(),
            gender: "Nam".into(),
            is_cloned: false,
        },
        VieNeuVoiceItem {
            id: "Tuyen".into(),
            name: "Tuyên (Nam Miền Bắc • Năng Lượng)".into(),
            region: "Miền Bắc".into(),
            gender: "Nam".into(),
            is_cloned: false,
        },
        VieNeuVoiceItem {
            id: "Doan".into(),
            name: "Đoan (Nữ Miền Bắc • Truyền Cảm)".into(),
            region: "Miền Bắc".into(),
            gender: "Nữ".into(),
            is_cloned: false,
        },
        VieNeuVoiceItem {
            id: "Ly".into(),
            name: "Ly (Nữ Miền Bắc • Trẻ Trung)".into(),
            region: "Miền Bắc".into(),
            gender: "Nữ".into(),
            is_cloned: false,
        },
        VieNeuVoiceItem {
            id: "Ngoc".into(),
            name: "Ngọc (Nữ Miền Bắc • Kể Chuyện)".into(),
            region: "Miền Bắc".into(),
            gender: "Nữ".into(),
            is_cloned: false,
        },
        VieNeuVoiceItem {
            id: "Vinh".into(),
            name: "Vĩnh (Nam Miền Nam • Thân Thiện)".into(),
            region: "Miền Nam".into(),
            gender: "Nam".into(),
            is_cloned: false,
        },
        VieNeuVoiceItem {
            id: "Dung".into(),
            name: "Dung (Nữ Miền Nam • Ngọt Ngào)".into(),
            region: "Miền Nam".into(),
            gender: "Nữ".into(),
            is_cloned: false,
        },
        VieNeuVoiceItem {
            id: "Huong".into(),
            name: "Hương (Nữ Miền Trung • Dịu Dàng)".into(),
            region: "Miền Trung".into(),
            gender: "Nữ".into(),
            is_cloned: false,
        },
    ]
}

/// Validates a pure RIFF WAVE file (44+ bytes, `RIFF....WAVE`) so zero `ffmpeg` is needed on customer PCs!
pub fn validate_riff_wav_bytes(wav_bytes: &[u8]) -> Result<(u32, u16, u16), String> {
    if wav_bytes.len() < 44 {
        return Err("File ghi âm quá ngắn (< 44 bytes). Vui lòng thu âm đủ 4–5 giây!".to_string());
    }
    if wav_bytes.len() > 10_000_000 {
        return Err("File WAV vượt quá giới hạn 10 MB.".to_string());
    }
    if &wav_bytes[0..4] != b"RIFF" || &wav_bytes[8..12] != b"WAVE" {
        return Err("Định dạng âm thanh phải là chuẩn RIFF WAV (.wav 16-bit PCM).".to_string());
    }

    // Walk RIFF chunks to verify `fmt ` chunk
    let mut offset = 12usize;
    let mut sample_rate = 0u32;
    let mut channels = 0u16;
    let mut bits_per_sample = 0u16;
    while offset + 8 <= wav_bytes.len() {
        let chunk_id = &wav_bytes[offset..offset + 4];
        let chunk_len = u32::from_le_bytes([
            wav_bytes[offset + 4],
            wav_bytes[offset + 5],
            wav_bytes[offset + 6],
            wav_bytes[offset + 7],
        ]) as usize;
        let data_start = offset + 8;
        if chunk_id == b"fmt " && data_start + 16 <= wav_bytes.len() {
            channels = u16::from_le_bytes([wav_bytes[data_start + 2], wav_bytes[data_start + 3]]);
            sample_rate = u32::from_le_bytes([
                wav_bytes[data_start + 4],
                wav_bytes[data_start + 5],
                wav_bytes[data_start + 6],
                wav_bytes[data_start + 7],
            ]);
            bits_per_sample =
                u16::from_le_bytes([wav_bytes[data_start + 14], wav_bytes[data_start + 15]]);
            break;
        }
        offset = data_start.saturating_add(chunk_len + (chunk_len % 2));
    }

    if sample_rate < 8_000 || sample_rate > 96_000 || channels == 0 {
        return Err("Thông số PCM của file WAV không hợp lệ.".to_string());
    }
    Ok((sample_rate, channels, bits_per_sample))
}

struct InstallTrack {
    installing: bool,
    progress_pct: u8,
    message: String,
    last_error: Option<String>,
}

static INSTALL_TRACK: OnceLock<Mutex<InstallTrack>> = OnceLock::new();
static SPAWN_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn install_track() -> &'static Mutex<InstallTrack> {
    INSTALL_TRACK.get_or_init(|| {
        Mutex::new(InstallTrack {
            installing: false,
            progress_pct: 0,
            message: String::new(),
            last_error: None,
        })
    })
}

fn spawn_lock() -> &'static Mutex<()> {
    SPAWN_LOCK.get_or_init(|| Mutex::new(()))
}

pub async fn check_daemon_health() -> bool {
    let port = engine_config().vieneu_daemon_port;
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_millis(850))
        .build()
    {
        Ok(c) => c,
        Err(_) => return false,
    };
    match client
        .get(format!("http://127.0.0.1:{}/health", port))
        .send()
        .await
    {
        Ok(r) => r.status().is_success(),
        Err(_) => false,
    }
}

pub async fn fetch_daemon_voices() -> Vec<VieNeuVoiceItem> {
    let port = engine_config().vieneu_daemon_port;
    let presets = default_preset_voices();
    let preset_ids: std::collections::HashSet<String> =
        presets.iter().map(|v| v.id.clone()).collect();

    let client = match reqwest::Client::builder()
        .timeout(Duration::from_millis(1500))
        .build()
    {
        Ok(c) => c,
        Err(_) => return presets,
    };

    let Ok(resp) = client
        .get(format!("http://127.0.0.1:{}/v1/voices", port))
        .send()
        .await
    else {
        return presets;
    };
    let Ok(json) = resp.json::<serde_json::Value>().await else {
        return presets;
    };

    let mut result = presets;
    let arr_opt = json
        .as_array()
        .or_else(|| json.get("voices").and_then(|v| v.as_array()))
        .or_else(|| json.get("data").and_then(|v| v.as_array()));

    if let Some(arr) = arr_opt {
        for item in arr {
            let id = item
                .get("id")
                .or_else(|| item.get("voice_id"))
                .and_then(|v| v.as_str())
                .or_else(|| item.as_str())
                .unwrap_or("")
                .trim();
            if id.is_empty() || preset_ids.contains(id) {
                continue;
            }
            let name = item
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or(id)
                .trim();
            let is_cloned = item
                .get("cloned")
                .or_else(|| item.get("is_cloned"))
                .or_else(|| item.get("custom"))
                .and_then(|v| v.as_bool())
                .unwrap_or(id.starts_with("host_") || id.starts_with("custom_"));
            result.insert(
                0,
                VieNeuVoiceItem {
                    id: id.to_string(),
                    name: if is_cloned {
                        format!("🎙️ {} (Giọng Chủ Kênh Nhân Bản)", name)
                    } else {
                        name.to_string()
                    },
                    region: if is_cloned {
                        "Nhân bản 5s".into()
                    } else {
                        "VieNeu 48kHz".into()
                    },
                    gender: "AI 48kHz".into(),
                    is_cloned,
                },
            );
        }
    }
    result
}

pub async fn get_vieneu_status() -> VieNeuStatus {
    let home = vieneu_home_dir();
    let bin = vieneu_binary_path();
    let bin_ok = bin.exists();
    let model_ok = has_gguf_model_on_disk(&home);
    let healthy = check_daemon_health().await;
    let voices = if healthy {
        fetch_daemon_voices().await
    } else {
        default_preset_voices()
    };

    let track = install_track().lock().await;
    let (state, pct, msg) = if track.installing {
        (
            "installing".to_string(),
            track.progress_pct,
            track.message.clone(),
        )
    } else if let Some(ref err) = track.last_error {
        ("error".to_string(), 0, err.clone())
    } else if healthy {
        (
            "running".to_string(),
            100,
            "VieNeu-TTS-Rust 48kHz đang chạy sẵn sàng (Giới hạn 2 luồng CPU bảo vệ OBS).".to_string(),
        )
    } else if bin_ok && model_ok {
        (
            "ready".to_string(),
            100,
            "Đã cài đặt gói giọng Offline 48kHz trong BirkenShared (Tự bật tức thì khi MC đọc)."
                .to_string(),
        )
    } else {
        (
            "not_installed".to_string(),
            0,
            "Chưa tải gói giọng Offline 48kHz & Nhân bản giọng (~198 MB dùng chung mọi game Birken)."
                .to_string(),
        )
    };

    VieNeuStatus {
        state,
        progress_pct: pct,
        message: msg,
        shared_dir: home.to_string_lossy().to_string(),
        daemon_port: engine_config().vieneu_daemon_port,
        binary_installed: bin_ok,
        model_installed: model_ok,
        daemon_healthy: healthy,
        voices,
    }
}

fn configure_hidden_command(bin: &Path, home: &Path) -> Command {
    let mut cmd = Command::new(bin);
    cmd.env("VIENEU_HOME", home)
        .env("CANDLE_NUM_THREADS", "2")
        .env("RAYON_NUM_THREADS", "2")
        .env("OMP_NUM_THREADS", "2")
        .current_dir(home)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(target_os = "windows")]
    {
        #[allow(unused_imports)]
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

pub async fn ensure_vieneu_daemon_running() -> Result<(), String> {
    if check_daemon_health().await {
        return Ok(());
    }
    let _guard = spawn_lock().lock().await;
    if check_daemon_health().await {
        return Ok(());
    }

    let home = vieneu_home_dir();
    let bin = vieneu_binary_path();
    if !bin.exists() {
        return Err("Chưa cài đặt nhân VieNeu-TTS-Rust trong BirkenShared.".to_string());
    }

    let port = engine_config().vieneu_daemon_port;
    let mut cmd = configure_hidden_command(&bin, &home);
    cmd.args([
        "serve",
        "--host",
        "127.0.0.1",
        "--port",
        &port.to_string(),
        "--model",
        "q8",
        "--threads",
        "2",
        "--idle-timeout",
        "60",
    ]);

    cmd.spawn()
        .map_err(|e| format!("Không thể khởi chạy tiến trình VieNeu 48kHz: {}", e))?;

    for _ in 0..32 {
        tokio::time::sleep(Duration::from_millis(350)).await;
        if check_daemon_health().await {
            return Ok(());
        }
    }
    Err("Tiến trình VieNeu-TTS-Rust khởi động quá thời gian chờ.".to_string())
}

fn broadcast_vieneu_progress(
    sse_tx: &broadcast::Sender<SseFrame>,
    pct: u8,
    msg: &str,
) {
    let payload = serde_json::json!({
        "state": "installing",
        "progressPct": pct,
        "message": msg,
    });
    if let Ok(data_json) = serde_json::to_string(&payload) {
        let _ = sse_tx.send(SseFrame {
            event: "vieneuProgress".to_string(),
            data_json,
        });
    }
}

fn resolve_platform_release_artifact() -> Result<(&'static str, &'static str, bool), String> {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        return Ok((WIN_X64_URL, WIN_X64_SHA256, true));
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        return Ok((MAC_ARM64_URL, MAC_ARM64_SHA256, false));
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        return Ok((MAC_X64_URL, MAC_X64_SHA256, false));
    }
    #[allow(unreachable_code)]
    Err("Hệ điều hành/kiến trúc hiện tại chưa có gói binary VieNeu dựng sẵn.".to_string())
}

fn extract_archive_contained(bytes: &[u8], dest_dir: &Path, is_zip: bool) -> Result<(), String> {
    fs::create_dir_all(dest_dir).map_err(|e| e.to_string())?;
    let canon_dest = dest_dir
        .canonicalize()
        .unwrap_or_else(|_| dest_dir.to_path_buf());

    if is_zip {
        if bytes.len() < 4 || &bytes[0..4] != b"PK\x03\x04" {
            return Err("Gói tải về không đúng chữ ký Magic-Byte ZIP (PK\\x03\\x04)!".to_string());
        }
        let reader = Cursor::new(bytes);
        let mut archive = zip::ZipArchive::new(reader).map_err(|e| e.to_string())?;
        for i in 0..archive.len() {
            let mut file = archive.by_index(i).map_err(|e| e.to_string())?;
            let Some(enclosed) = file.enclosed_name().map(|p| p.to_path_buf()) else {
                continue;
            };
            // Flatten top-level folder if archive wraps files inside `vieneu-.../`
            let file_name_only = enclosed
                .file_name()
                .map(PathBuf::from)
                .unwrap_or(enclosed);
            if file.is_dir() {
                continue;
            }
            let out_path = canon_dest.join(&file_name_only);
            if !out_path.starts_with(&canon_dest) {
                return Err("Phát hiện đường dẫn vượt thư mục (Zip-Slip Blocked)!".to_string());
            }
            let mut buf = Vec::new();
            file.read_to_end(&mut buf).map_err(|e| e.to_string())?;
            fs::write(&out_path, &buf).map_err(|e| e.to_string())?;
        }
    } else {
        if bytes.len() < 2 || bytes[0] != 0x1f || bytes[1] != 0x8b {
            return Err("Gói tải về không đúng chữ ký Magic-Byte GZIP!".to_string());
        }
        let gz = flate2::read::GzDecoder::new(Cursor::new(bytes));
        let mut archive = tar::Archive::new(gz);
        for entry_res in archive.entries().map_err(|e| e.to_string())? {
            let mut entry = entry_res.map_err(|e| e.to_string())?;
            let path = entry.path().map_err(|e| e.to_string())?.into_owned();
            let Some(fname) = path.file_name() else {
                continue;
            };
            let out_path = canon_dest.join(fname);
            if !out_path.starts_with(&canon_dest) {
                continue;
            }
            entry.unpack(&out_path).map_err(|e| e.to_string())?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&out_path, fs::Permissions::from_mode(0o755));
            }
        }
    }
    Ok(())
}

pub async fn start_one_click_vieneu_install(
    sse_tx: Arc<broadcast::Sender<SseFrame>>,
) -> Result<(), String> {
    {
        let mut track = install_track().lock().await;
        if track.installing {
            return Err("Đang tải & cài đặt gói giọng VieNeu-TTS-Rust, vui lòng chờ...".to_string());
        }
        track.installing = true;
        track.progress_pct = 3;
        track.last_error = None;
        track.message = "Đang khởi tạo thư mục dùng chung BirkenShared\\VieNeu-Rust...".to_string();
    }

    tokio::spawn(async move {
        let outcome = run_install_pipeline(&sse_tx).await;
        let mut track = install_track().lock().await;
        track.installing = false;
        match outcome {
            Ok(()) => {
                track.progress_pct = 100;
                track.last_error = None;
                track.message =
                    "🎉 Đã cài đặt & khởi chạy thành công VieNeu-TTS-Rust 48kHz!".to_string();
            }
            Err(e) => {
                track.progress_pct = 0;
                track.last_error = Some(e.clone());
                track.message = e;
            }
        }
        drop(track);
        let st = get_vieneu_status().await;
        if let Ok(data_json) = serde_json::to_string(&st) {
            let _ = sse_tx.send(SseFrame {
                event: "vieneuStatus".to_string(),
                data_json,
            });
        }
    });

    Ok(())
}

async fn run_install_pipeline(sse_tx: &broadcast::Sender<SseFrame>) -> Result<(), String> {
    let home = vieneu_home_dir();
    fs::create_dir_all(&home).map_err(|e| format!("Lỗi tạo thư mục BirkenShared: {}", e))?;

    let bin = vieneu_binary_path();
    if !bin.exists() {
        let (url, expected_sha, is_zip) = resolve_platform_release_artifact()?;
        {
            let mut t = install_track().lock().await;
            t.progress_pct = 8;
            t.message = "Đang tải nhân Rust VieNeu v0.2.6 (~12 MB) & đối chiếu SHA-256...".into();
        }
        broadcast_vieneu_progress(
            sse_tx,
            8,
            "Đang tải nhân Rust VieNeu v0.2.6 (~12 MB) & đối chiếu SHA-256...",
        );

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(180))
            .build()
            .map_err(|e| e.to_string())?;
        let resp = client
            .get(url)
            .header("User-Agent", "BirkenRustEngineV2/2.0")
            .send()
            .await
            .map_err(|e| format!("Lỗi tải binary VieNeu từ GitHub: {}", e))?;
        if !resp.status().is_success() {
            return Err(format!(
                "GitHub Releases trả mã lỗi HTTP {} khi tải VieNeu.",
                resp.status()
            ));
        }

        let total_len = resp.content_length().unwrap_or(12_800_000);
        let mut downloaded: u64 = 0;
        let mut archive_bytes = Vec::with_capacity(total_len as usize);
        let mut stream = resp.bytes_stream();
        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res.map_err(|e| format!("Lỗi luồng tải VieNeu: {}", e))?;
            downloaded += chunk.len() as u64;
            archive_bytes.extend_from_slice(&chunk);
            let pct = (8 + ((downloaded * 32) / total_len.max(1))).min(40) as u8;
            {
                let mut t = install_track().lock().await;
                t.progress_pct = pct;
            }
            broadcast_vieneu_progress(
                sse_tx,
                pct,
                &format!(
                    "Đang tải nhân VieNeu Rust... {:.1} / {:.1} MB",
                    downloaded as f64 / 1_048_576.0,
                    total_len as f64 / 1_048_576.0
                ),
            );
        }

        // Gate 5.3 & 6.4: Strict SHA-256 Checksum Verification before extraction
        let mut hasher = Sha256::new();
        hasher.update(&archive_bytes);
        let actual_sha = hex::encode(hasher.finalize());
        if actual_sha != expected_sha {
            return Err(format!(
                "🚫 Cảnh báo bảo mật: Mã băm SHA-256 của gói VieNeu ({}) không khớp chuẩn chính hãng!",
                &actual_sha[..12]
            ));
        }

        {
            let mut t = install_track().lock().await;
            t.progress_pct = 44;
            t.message = "Đã xác thực SHA-256! Đang giải nén vào BirkenShared...".into();
        }
        broadcast_vieneu_progress(sse_tx, 44, "Đã xác thực SHA-256! Đang giải nén...");
        extract_archive_contained(&archive_bytes, &home, is_zip)?;
    }

    let bin = vieneu_binary_path();
    if !bin.exists() {
        return Err("Không tìm thấy file thực thi vieneu sau khi giải nén.".to_string());
    }

    if !has_gguf_model_on_disk(&home) {
        {
            let mut t = install_track().lock().await;
            t.progress_pct = 55;
            t.message = "Đang tải mô hình giọng Q8 48kHz & Bộ Nhân Bản Giọng (~186 MB)...".into();
        }
        broadcast_vieneu_progress(
            sse_tx,
            55,
            "Đang tải mô hình giọng Q8 48kHz & Bộ Nhân Bản Giọng (~186 MB)...",
        );

        let mut dl_cmd = configure_hidden_command(&bin, &home);
        dl_cmd.args(["download", "--model", "q8", "--with-clone"]);
        let status = dl_cmd
            .status()
            .await
            .map_err(|e| format!("Lỗi tải model Q8 48kHz: {}", e))?;
        if !status.success() {
            return Err(
                "Tải mô hình Q8 48kHz chưa hoàn tất. Vui lòng kiểm tra kết nối mạng và bấm thử lại!"
                    .to_string(),
            );
        }
    }

    {
        let mut t = install_track().lock().await;
        t.progress_pct = 90;
        t.message = "Đang khởi động máy chủ giọng 48kHz (Giới hạn 2 luồng CPU)...".into();
    }
    broadcast_vieneu_progress(
        sse_tx,
        90,
        "Đang khởi động máy chủ giọng 48kHz (Giới hạn 2 luồng CPU)...",
    );

    ensure_vieneu_daemon_running().await?;
    Ok(())
}

/// Synthesizes 48 kHz studio WAV speech via local `VieNeu-TTS-Rust` daemon.
pub async fn synthesize_vieneu_speech(
    voice_id: &str,
    text: &str,
    speed: f32,
    emotion: Option<&str>,
) -> Result<Vec<u8>, String> {
    ensure_vieneu_daemon_running().await?;
    let port = engine_config().vieneu_daemon_port;

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|e| e.to_string())?;

    let mut body = serde_json::json!({
        "voice": if voice_id.is_empty() { "Binh" } else { voice_id },
        "input": text,
        "response_format": "wav",
        "speed": speed.clamp(0.7, 1.45),
    });
    if let Some(emo) = emotion.filter(|s| !s.is_empty() && *s != "auto") {
        body["emotion"] = serde_json::Value::String(emo.to_string());
        body["prosody"] = serde_json::Value::String(emo.to_string());
    }

    let resp = client
        .post(format!("http://127.0.0.1:{}/v1/audio/speech", port))
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Lỗi gọi daemon VieNeu 48kHz: {}", e))?;

    if !resp.status().is_success() {
        let err_txt = resp.text().await.unwrap_or_default();
        return Err(format!("VieNeu trả lỗi tổng hợp giọng: {}", err_txt));
    }

    let bytes = resp.bytes().await.map_err(|e| e.to_string())?.to_vec();
    if bytes.len() < 128 {
        return Err("Dữ liệu âm thanh trả về từ VieNeu quá ngắn.".to_string());
    }
    Ok(bytes)
}

/// Clones the streamer's real voice from a 4–6s 48 kHz 16-bit PCM `.wav` recording!
pub async fn clone_host_voice_wav(
    raw_voice_id: &str,
    display_name: &str,
    transcript: &str,
    wav_bytes: Vec<u8>,
) -> Result<VoiceCloneResult, String> {
    let (sr, ch, bits) = validate_riff_wav_bytes(&wav_bytes)?;
    ensure_vieneu_daemon_running().await?;

    let clean_id: String = {
        let slug: String = raw_voice_id
            .trim()
            .to_ascii_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let trimmed = slug.trim_matches('_');
        if trimmed.is_empty() {
            format!("host_{}", chrono::Utc::now().timestamp() % 100_000)
        } else if trimmed.starts_with("host_") {
            trimmed.chars().take(28).collect()
        } else {
            format!("host_{}", trimmed.chars().take(22).collect::<String>())
        }
    };
    let clean_name = if display_name.trim().is_empty() {
        "Giọng Chủ Kênh LIVE".to_string()
    } else {
        display_name.trim().chars().take(40).collect()
    };

    let audio_part = reqwest::multipart::Part::bytes(wav_bytes)
        .file_name("host_sample_48k.wav")
        .mime_str("audio/wav")
        .map_err(|e| e.to_string())?;

    let mut form = reqwest::multipart::Form::new()
        .text("id", clean_id.clone())
        .text("name", clean_name.clone())
        .part("audio", audio_part);

    if !transcript.trim().is_empty() {
        form = form.text("transcript", transcript.trim().to_string());
    }

    let port = engine_config().vieneu_daemon_port;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(25))
        .build()
        .map_err(|e| e.to_string())?;

    let resp = client
        .post(format!("http://127.0.0.1:{}/v1/voices/clone", port))
        .multipart(form)
        .send()
        .await
        .map_err(|e| format!("Lỗi gửi mẫu giọng tới VieNeu: {}", e))?;

    let status = resp.status();
    let header_secs = resp
        .headers()
        .get("x-secs")
        .or_else(|| resp.headers().get("X-SECS"))
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<f64>().ok());

    let body_text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!(
            "Nhân bản giọng chưa thành công ({}): {}",
            status.as_u16(),
            body_text
        ));
    }

    let json_opt: Option<serde_json::Value> = serde_json::from_str(&body_text).ok();
    let secs_score = header_secs.or_else(|| {
        json_opt
            .as_ref()
            .and_then(|j| j.get("secs").or_else(|| j.get("similarity")))
            .and_then(|v| v.as_f64())
    });

    Ok(VoiceCloneResult {
        ok: true,
        voice_id: clean_id,
        name: clean_name.clone(),
        secs_score,
        message: format!(
            "🎙️ Đã nhân bản thành công giọng \"{}\" ({} Hz • {} kênh • {}-bit){}! Giọng này đã được lưu vào BirkenShared để dùng chung cho mọi game Birken.",
            clean_name,
            sr,
            ch,
            bits,
            secs_score
                .map(|s| format!(" • Độ tương đồng SECS: {:.1}%", s * 100.0))
                .unwrap_or_default()
        ),
    })
}

pub async fn delete_cloned_voice(voice_id: &str) -> Result<(), String> {
    let clean: String = voice_id
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    if clean.is_empty() {
        return Err("Mã giọng không hợp lệ.".to_string());
    }
    ensure_vieneu_daemon_running().await?;
    let port = engine_config().vieneu_daemon_port;
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(6))
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .delete(format!(
            "http://127.0.0.1:{}/v1/voices/{}",
            port,
            urlencoding::encode(&clean)
        ))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("Không thể xóa giọng {} ({})", clean, resp.status()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_synthetic_pcm16_wav(sample_rate: u32, num_samples: usize) -> Vec<u8> {
        let data_len = (num_samples * 2) as u32;
        let riff_len = 36 + data_len;
        let mut buf = Vec::with_capacity(44 + data_len as usize);
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&riff_len.to_le_bytes());
        buf.extend_from_slice(b"WAVE");
        buf.extend_from_slice(b"fmt ");
        buf.extend_from_slice(&16u32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes()); // PCM
        buf.extend_from_slice(&1u16.to_le_bytes()); // Mono
        buf.extend_from_slice(&sample_rate.to_le_bytes());
        buf.extend_from_slice(&(sample_rate * 2).to_le_bytes());
        buf.extend_from_slice(&2u16.to_le_bytes());
        buf.extend_from_slice(&16u16.to_le_bytes());
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data_len.to_le_bytes());
        buf.resize(44 + data_len as usize, 0);
        buf
    }

    #[test]
    fn riff_wav_validator_accepts_48khz_mono_pcm_and_rejects_webm() {
        let wav = make_synthetic_pcm16_wav(48_000, 48_000); // 1 second
        let (sr, ch, bits) = validate_riff_wav_bytes(&wav).expect("Valid 48kHz WAV");
        assert_eq!(sr, 48_000);
        assert_eq!(ch, 1);
        assert_eq!(bits, 16);

        let fake_webm = vec![0x1a, 0x45, 0xdf, 0xa3, 0, 0, 0, 0];
        assert!(validate_riff_wav_bytes(&fake_webm).is_err());
    }
}
