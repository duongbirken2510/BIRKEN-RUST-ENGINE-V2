use crate::config::{appdata_trial_dir, app_data_dir, birken_shared_dir, engine_config, EditionTier};
use base64::engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use hmac::{Hmac, Mac};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

type HmacSha256 = Hmac<Sha256>;

const TRIAL_DURATION_HOURS: u64 = 12;
const TRIAL_DURATION_MS: i64 = (TRIAL_DURATION_HOURS as i64) * 3_600_000;
const FRESH_KEY_BOOTSTRAP_GRACE_MS: i64 = 15 * 60_000;

/// Hardcoded official Birken license endpoints — NEVER overridden by environment variables (VULN-02 Fix).
pub const OFFICIAL_LICENSE_ENDPOINTS: [&str; 2] = [
    "https://duongbirken.deta.vn/api/sepay/webhook",
    "https://www.tik.ap.vn/api/sepay/webhook",
];

/// XOR-masked 44-byte ASN.1 DER SubjectPublicKeyInfo (zero raw PEM/SPKI bytes in binary).
const SPKI_XOR_BYTES: [u8; 44] = [
    114, 67, 66, 110, 99, 109, 123, 23, 31, 70, 69, 50, 9, 234, 40, 55, 12, 188, 165, 42, 84, 231,
    93, 1, 214, 230, 225, 200, 1, 81, 173, 156, 210, 100, 238, 21, 160, 235, 205, 88, 54, 84, 161,
    186,
];
const SPKI_MASK_SEED: &[u8] = b"BirkenProEd25519ShieldV7_2026_KeyMask_Runaway!";
const EXPECTED_SPKI_SHA256: &str =
    "a184eb65a3d8dfd26e0cbe6fad74c12d39f606cf354c842f47c06efc047647a0";
const SELF_TEST_VECTOR_MSG: &[u8] = b"BIRKEN_ED25519_INTEGRITY_VECTOR_V7_RUNAWAY";
const SELF_TEST_VECTOR_SIG_B64URL: &str =
    "NgmAqOt4iIuCFgjEXID7Ab9CGPvw7XuVcvWqTab731jkrYFlIuiODkXJP5PY_Or9Xpbi-taHkqeecRkoL3LZBA";
const ED25519_SPKI_PREFIX: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];

#[derive(Debug, Clone)]
pub struct HwidBundle {
    pub primary: String,
    pub legacy_compat: String,
    pub all_cores: HashSet<String>,
}

struct MonotonicAnchor {
    server_ms: i64,
    anchor_instant: Instant,
    fake_server_blocked: bool,
    fake_server_reason: String,
    upgrade_required: bool,
    upgrade_min_version: String,
}

static HWID_CACHE: OnceLock<HwidBundle> = OnceLock::new();
static MONO_STATE: OnceLock<Mutex<MonotonicAnchor>> = OnceLock::new();

fn mono_state() -> &'static Mutex<MonotonicAnchor> {
    MONO_STATE.get_or_init(|| {
        Mutex::new(MonotonicAnchor {
            server_ms: 0,
            anchor_instant: Instant::now(),
            fake_server_blocked: false,
            fake_server_reason: String::new(),
            upgrade_required: false,
            upgrade_min_version: String::new(),
        })
    })
}

pub fn wall_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_millis() as i64
}

pub fn trusted_now_ms() -> i64 {
    let wall = wall_now_ms();
    if let Ok(guard) = mono_state().lock() {
        if guard.server_ms > 0 {
            let elapsed = guard.anchor_instant.elapsed().as_millis() as i64;
            let mono = guard.server_ms + elapsed.max(0);
            return wall.max(mono);
        }
    }
    wall
}

fn update_monotonic_server_clock(server_now_ms: i64) {
    if server_now_ms > 1_700_000_000_000 {
        let current = trusted_now_ms();
        if server_now_ms >= current - 60_000 {
            if let Ok(mut guard) = mono_state().lock() {
                guard.server_ms = server_now_ms;
                guard.anchor_instant = Instant::now();
            }
        }
    }
}

fn decode_b64url(s: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD
        .decode(s.trim_end_matches('='))
        .or_else(|_| URL_SAFE.decode(s))
        .ok()
}

/// Reconstructs the 32-byte Birken Ed25519 VerifyingKey from XOR-masked SPKI DER in RAM,
/// verifies SHA-256 integrity, and runs the 3-way Positive / Bit-Flip / Decoy negative self-test.
pub fn reconstruct_verified_public_key() -> Result<VerifyingKey, String> {
    let mut der = [0u8; 44];
    for i in 0..44 {
        der[i] = SPKI_XOR_BYTES[i] ^ SPKI_MASK_SEED[i % SPKI_MASK_SEED.len()];
    }

    let mut hasher = Sha256::new();
    hasher.update(der);
    let actual_sha = hex::encode(hasher.finalize());
    if actual_sha != EXPECTED_SPKI_SHA256 || der[..12] != ED25519_SPKI_PREFIX {
        return Err("🚫 Khóa công khai xác thực bản quyền đã bị thay đổi trái phép!".to_string());
    }

    let mut raw_pub = [0u8; 32];
    raw_pub.copy_from_slice(&der[12..44]);
    let vk = VerifyingKey::from_bytes(&raw_pub)
        .map_err(|_| "🚫 Không thể khởi tạo mô-đun mật mã Ed25519 nguyên bản!".to_string())?;

    // 1. Positive Vector Check
    let pos_sig_bytes = decode_b64url(SELF_TEST_VECTOR_SIG_B64URL)
        .ok_or_else(|| "🚫 Vector chữ ký tự kiểm thử không hợp lệ!".to_string())?;
    let pos_sig = Signature::from_slice(&pos_sig_bytes)
        .map_err(|_| "🚫 Độ dài chữ ký tự kiểm thử không hợp lệ!".to_string())?;
    if vk.verify(SELF_TEST_VECTOR_MSG, &pos_sig).is_err() {
        return Err("🚫 Kiểm thử dương tính mô-đun mật mã Ed25519 thất bại!".to_string());
    }

    // 2. Bit-Flip Negative Mutation Probe
    let mut rng = rand::thread_rng();
    let mut flipped = pos_sig_bytes.clone();
    let byte_idx = (rng.next_u32() as usize) % 64;
    let bit_idx = (rng.next_u32() as u8) % 8;
    flipped[byte_idx] ^= 1u8 << bit_idx;
    if let Ok(bad_sig) = Signature::from_slice(&flipped) {
        if vk.verify(SELF_TEST_VECTOR_MSG, &bad_sig).is_ok() {
            return Err("🚫 Phát hiện giả mạo kết quả kiểm tra chữ ký số trong bộ nhớ!".to_string());
        }
    }

    // 3. Decoy ED25519_V2 Payload Negative Probe
    let mut decoy_core_bytes = [0u8; 6];
    rng.fill_bytes(&mut decoy_core_bytes);
    let decoy_payload = format!(
        "ED25519_V2|{}|LIFETIME|{}|{}|0",
        engine_config().app_code,
        hex::encode_upper(decoy_core_bytes),
        wall_now_ms()
    );
    let mut decoy_sig_bytes = [0u8; 64];
    rng.fill_bytes(&mut decoy_sig_bytes);
    if let Ok(decoy_sig) = Signature::from_slice(&decoy_sig_bytes) {
        if vk.verify(decoy_payload.as_bytes(), &decoy_sig).is_ok() {
            return Err("🚫 Phát hiện giả mạo kết quả kiểm tra chữ ký số trong bộ nhớ!".to_string());
        }
    }

    Ok(vk)
}

pub fn verify_ed25519_payload(payload: &str, sig_b64url: &str) -> Result<bool, String> {
    let vk = reconstruct_verified_public_key()?;
    let sig_bytes = decode_b64url(sig_b64url)
        .ok_or_else(|| "Định dạng Base64URL của chữ ký số không hợp lệ!".to_string())?;
    if sig_bytes.len() != 64 {
        return Err("Độ dài chữ ký số Ed25519 không hợp lệ!".to_string());
    }
    let sig = Signature::from_slice(&sig_bytes)
        .map_err(|_| "Không thể đọc chữ ký số Ed25519!".to_string())?;
    Ok(vk.verify(payload.as_bytes(), &sig).is_ok())
}

fn sha256_core12(raw: &str) -> String {
    let mut h = Sha256::new();
    h.update(raw.as_bytes());
    let hex_up = hex::encode_upper(h.finalize());
    hex_up[..12].to_string()
}

pub fn format_hwid(core12: &str) -> String {
    let prefix = &engine_config().hwid_prefix;
    let c = format!("{:0<12}", core12);
    format!("{}-{}-{}-{}", prefix, &c[0..4], &c[4..8], &c[8..12])
}

pub fn normalize_hwid_core(raw: &str) -> String {
    let up = raw.trim().to_uppercase();
    let stripped = if let Some(idx) = up.find('-') {
        let head = &up[..idx];
        // Strip known Birken prefix before first dash if remaining alphanumeric >= 12 chars
        let rem: String = up[idx + 1..]
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect();
        if !head.is_empty() && rem.len() >= 12 {
            rem
        } else {
            up.chars().filter(|c| c.is_ascii_alphanumeric()).collect()
        }
    } else {
        up.chars().filter(|c| c.is_ascii_alphanumeric()).collect()
    };
    stripped.chars().take(12).collect()
}

#[cfg(target_os = "windows")]
fn read_live_windows_hardware_ids() -> (String, String, String) {
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};
    use winreg::RegKey;

    // Delete any legacy plaintext hw_machine_guid.txt (VULN-05 Fix)
    let legacy_txt = appdata_trial_dir().join("hw_machine_guid.txt");
    let _ = fs::remove_file(legacy_txt);

    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let flags = KEY_READ | KEY_WOW64_64KEY;

    let machine_guid = hklm
        .open_subkey_with_flags("SOFTWARE\\Microsoft\\Cryptography", flags)
        .and_then(|k| k.get_value::<String, _>("MachineGuid"))
        .unwrap_or_default()
        .trim()
        .to_lowercase();

    let hw_profile_guid = hklm
        .open_subkey_with_flags(
            "SYSTEM\\CurrentControlSet\\Control\\IDConfigDB\\Hardware Profiles\\0001",
            flags,
        )
        .and_then(|k| k.get_value::<String, _>("HwProfileGuid"))
        .unwrap_or_default()
        .trim()
        .trim_matches('{')
        .trim_matches('}')
        .to_lowercase();

    let cpu_model = hklm
        .open_subkey_with_flags("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0", flags)
        .and_then(|k| k.get_value::<String, _>("ProcessorNameString"))
        .unwrap_or_else(|_| "GENERIC-CPU".to_string())
        .trim()
        .to_string();

    (machine_guid, hw_profile_guid, cpu_model)
}

pub fn get_machine_hwid_bundle() -> &'static HwidBundle {
    HWID_CACHE.get_or_init(|| {
        let cpu_cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        let arch_node = match std::env::consts::ARCH {
            "x86_64" => "x64",
            "aarch64" => "arm64",
            other => other,
        };

        #[cfg(target_os = "windows")]
        {
            let (machine_guid, hw_profile_guid, cpu_model) = read_live_windows_hardware_ids();
            if !machine_guid.is_empty() {
                let v1_raw = format!(
                    "WIN_GUID:{}|win32|{}|{}|{}",
                    machine_guid, arch_node, cpu_model, cpu_cores
                );
                let v1_core = sha256_core12(&v1_raw);
                let v2_raw = if !hw_profile_guid.is_empty() {
                    format!(
                        "WIN_V2:{}|{}|win32|{}|{}|{}",
                        machine_guid, hw_profile_guid, arch_node, cpu_model, cpu_cores
                    )
                } else {
                    v1_raw
                };
                let v2_core = sha256_core12(&v2_raw);
                let mut all_cores = HashSet::new();
                all_cores.insert(v2_core.clone());
                all_cores.insert(v1_core.clone());
                return HwidBundle {
                    primary: format_hwid(&v2_core),
                    legacy_compat: format_hwid(&v1_core),
                    all_cores,
                };
            }
        }

        #[cfg(target_os = "macos")]
        {
            if let Ok(out) = std::process::Command::new("ioreg")
                .args(["-rd1", "-c", "IOPlatformExpertDevice"])
                .output()
            {
                let text = String::from_utf8_lossy(&out.stdout);
                let extract = |key: &str| -> String {
                    text.lines()
                        .find(|l| l.contains(key))
                        .and_then(|l| l.split('=').nth(1))
                        .map(|v| v.trim().trim_matches('"').to_string())
                        .unwrap_or_default()
                };
                let io_uuid = extract("IOPlatformUUID");
                let io_serial = extract("IOPlatformSerialNumber");
                if !io_uuid.is_empty() {
                    let raw = format!(
                        "DARWIN_V2:{}|{}|darwin|{}|APPLE-SILICON|{}",
                        io_uuid, io_serial, arch_node, cpu_cores
                    );
                    let core = sha256_core12(&raw);
                    let mut all_cores = HashSet::new();
                    all_cores.insert(core.clone());
                    return HwidBundle {
                        primary: format_hwid(&core),
                        legacy_compat: format_hwid(&core),
                        all_cores,
                    };
                }
            }
        }

        let host = std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .unwrap_or_else(|_| "BIRKEN-HOST".to_string());
        let raw = format!(
            "FALLBACK:{}|{}|{}|GENERIC-CPU|{}",
            host,
            std::env::consts::OS,
            arch_node,
            cpu_cores
        );
        let core = sha256_core12(&raw);
        let mut all_cores = HashSet::new();
        all_cores.insert(core.clone());
        HwidBundle {
            primary: format_hwid(&core),
            legacy_compat: format_hwid(&core),
            all_cores,
        }
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifiedKeyInfo {
    pub valid: bool,
    pub app_code: String,
    pub plan_code: String,
    pub plan_label: String,
    pub issued_at_ms: i64,
    pub expires_at_ms: i64,
    pub expiry_formatted: String,
    pub days_remaining: i64,
    pub hwid: String,
    pub wrong_app: bool,
    pub expired: bool,
    pub reason: Option<String>,
}

fn plan_label_for(plan_code: &str) -> String {
    let app_name = &engine_config().app_name;
    match plan_code {
        "TRIAL12H" => "Dùng Thử Miễn Phí (12 Giờ)".to_string(),
        "COMBO10" => format!("Combo 10 Game Livestream — {}", app_name),
        "VIPALL" => "VIP Trọn Bộ Kho Game Birken (All-Access)".to_string(),
        "30D" => "Gói 1 Tháng (30 Ngày)".to_string(),
        "365D" => "Gói 1 Năm (365 Ngày)".to_string(),
        _ => format!("Bản Quyền Trọn Đời — {}", app_name),
    }
}

fn format_epoch_vi(ms: i64) -> String {
    if ms <= 0 {
        return "Vĩnh viễn (Trọn đời theo máy)".to_string();
    }
    if let Some(dt) = chrono::DateTime::from_timestamp_millis(ms) {
        let vn = dt.with_timezone(&chrono::FixedOffset::east_opt(7 * 3600).unwrap());
        return vn.format("%H:%M ngày %d/%m/%Y").to_string();
    }
    "Vĩnh viễn".to_string()
}

/// Verifies a Round 7.2 `KEY2.<appCode>.<planCode>.<issuedAtMs>.<expiresAtMs>.<hwidCore>.<sigB64Url>` token.
/// `expected_app_code` defaults to `engine_config().app_code` (and also accepts `all-games-vip` / `all-access` master keys).
pub fn verify_key2_for_app_and_hwid(
    license_key: &str,
    expected_app_code: &str,
    valid_hwid_cores: &HashSet<String>,
    display_hwid: &str,
) -> VerifiedKeyInfo {
    let clean = license_key.trim();
    let fail = |reason: String, wrong_app: bool, expired: bool| VerifiedKeyInfo {
        valid: false,
        app_code: String::new(),
        plan_code: String::new(),
        plan_label: String::new(),
        issued_at_ms: 0,
        expires_at_ms: 0,
        expiry_formatted: String::new(),
        days_remaining: 0,
        hwid: display_hwid.to_string(),
        wrong_app,
        expired,
        reason: Some(reason),
    };

    if clean.is_empty() {
        return fail("Chưa nhập Mã Key Bản Quyền.".to_string(), false, false);
    }
    if clean.starts_with("KEY-") {
        return fail(
            "🔒 Mã Key định dạng cũ (V1) cần kết nối mạng Internet trong 2 giây để tự động nâng cấp lên chuẩn khóa bảo mật V2!"
                .to_string(),
            false,
            false,
        );
    }

    let parts: Vec<&str> = clean.split('.').collect();
    if parts.len() != 7 || parts[0] != "KEY2" {
        return fail(
            "Định dạng Mã Key Bản Quyền V2 không hợp lệ!".to_string(),
            false,
            false,
        );
    }

    let key_app = parts[1];
    let plan_code = parts[2];
    let issued_str = parts[3];
    let expires_str = parts[4];
    let key_hwid_core = parts[5];
    let sig_b64 = parts[6];

    let app_allowed = key_app == expected_app_code
        || key_app == "all-games-vip"
        || key_app == "all-access";
    if !app_allowed {
        return fail(
            format!(
                "🚫 Mã Key này được cấp cho ứng dụng khác ({}), không thể mở khóa {}!",
                key_app,
                engine_config().app_name
            ),
            true,
            false,
        );
    }

    if !valid_hwid_cores.contains(key_hwid_core) {
        return fail(
            format!(
                "Mã Key này được cấp cho thiết bị khác ({}), không khớp với Mã Máy hiện tại!",
                key_hwid_core
            ),
            false,
            false,
        );
    }

    let issued_ms: i64 = match issued_str.parse() {
        Ok(v) => v,
        Err(_) => return fail("Dấu thời gian cấp Key không hợp lệ!".to_string(), false, false),
    };
    let expires_ms: i64 = match expires_str.parse() {
        Ok(v) => v,
        Err(_) => return fail("Dấu thời gian hết hạn Key không hợp lệ!".to_string(), false, false),
    };

    let payload = format!(
        "ED25519_V2|{}|{}|{}|{}|{}",
        key_app, plan_code, key_hwid_core, issued_str, expires_str
    );
    match verify_ed25519_payload(&payload, sig_b64) {
        Ok(true) => {}
        Ok(false) => {
            return fail(
                "Chữ ký số Ed25519 của Mã Key không hợp lệ hoặc đã bị chỉnh sửa!".to_string(),
                false,
                false,
            )
        }
        Err(e) => return fail(e, false, false),
    }

    let wall = wall_now_ms();
    let trusted = trusted_now_ms();
    if wall < issued_ms - 300_000 {
        return fail(
            "⚠️ Phát hiện đồng hồ hệ thống đang bị chỉnh lùi về trước thời điểm cấp khóa! Vui lòng bật cập nhật giờ tự động (Internet Time)."
                .to_string(),
            false,
            false,
        );
    }

    if expires_ms > 0 && trusted >= expires_ms {
        let fmt = format_epoch_vi(expires_ms);
        return fail(
            format!(
                "⏳ Mã Key ({}) đã hết hạn vào {}. Vui lòng nâng cấp Bản Quyền Trọn Đời!",
                plan_code, fmt
            ),
            false,
            true,
        );
    }

    let days_left = if expires_ms == 0 {
        99_999
    } else {
        ((expires_ms - trusted + 86_399_999) / 86_400_000).max(1)
    };

    VerifiedKeyInfo {
        valid: true,
        app_code: key_app.to_string(),
        plan_code: plan_code.to_string(),
        plan_label: plan_label_for(plan_code),
        issued_at_ms: issued_ms,
        expires_at_ms: expires_ms,
        expiry_formatted: format_epoch_vi(expires_ms),
        days_remaining: days_left,
        hwid: display_hwid.to_string(),
        wrong_app: false,
        expired: false,
        reason: None,
    }
}

#[derive(Debug, Clone)]
pub struct LeaseCheckResult {
    pub valid: bool,
    pub revoked: bool,
    pub expired: bool,
    pub nonce_mismatch: bool,
    pub server_now_ms: i64,
    pub lease_expires_at_ms: i64,
    pub plan_code: String,
    pub reason: Option<String>,
}

/// Verifies a Round 7.2 `LEASE2.<app>.<hwidCore>.<plan>.<revFlag>.<nowMs>.<expMs>.<nonce>.<sigB64Url>` token.
pub fn verify_lease2_token(
    lease_token: &str,
    expected_app_code: &str,
    expected_nonce: Option<&str>,
    valid_hwid_cores: &HashSet<String>,
) -> LeaseCheckResult {
    let clean = lease_token.trim();
    let fail = |reason: String, expired: bool, nonce_mismatch: bool| LeaseCheckResult {
        valid: false,
        revoked: false,
        expired,
        nonce_mismatch,
        server_now_ms: 0,
        lease_expires_at_ms: 0,
        plan_code: String::new(),
        reason: Some(reason),
    };

    if clean.is_empty() {
        return fail(
            "Thiếu vé phiên xác thực (Session Lease) từ máy chủ!".to_string(),
            false,
            false,
        );
    }

    let parts: Vec<&str> = clean.split('.').collect();
    if parts.len() != 9 || parts[0] != "LEASE2" {
        return fail(
            "Định dạng vé phiên LEASE2 không hợp lệ!".to_string(),
            false,
            false,
        );
    }

    let lease_app = parts[1];
    let lease_hwid_core = parts[2];
    let plan_code = parts[3];
    let rev_flag = parts[4];
    let now_str = parts[5];
    let exp_str = parts[6];
    let lease_nonce = parts[7];
    let sig_b64 = parts[8];

    let app_allowed = lease_app == expected_app_code
        || lease_app == "all-games-vip"
        || lease_app == "all-access";
    if !app_allowed {
        return fail(
            format!("Vé phiên thuộc ứng dụng khác ({})!", lease_app),
            false,
            false,
        );
    }

    if !valid_hwid_cores.contains(lease_hwid_core) {
        return fail(
            "Vé phiên không thuộc thiết bị hiện tại!".to_string(),
            false,
            false,
        );
    }

    if let Some(exp_n) = expected_nonce {
        if lease_nonce != exp_n {
            return fail(
                "🚫 Mã thử thách phiên (Nonce) không khớp — phát hiện phản hồi phát lại hoặc Server giả mạo!"
                    .to_string(),
                false,
                true,
            );
        }
    }

    let server_now_ms: i64 = match now_str.parse() {
        Ok(v) => v,
        Err(_) => return fail("Dấu thời gian LEASE2 không hợp lệ!".to_string(), false, false),
    };
    let lease_exp_ms: i64 = match exp_str.parse() {
        Ok(v) => v,
        Err(_) => return fail("Hạn vé phiên LEASE2 không hợp lệ!".to_string(), false, false),
    };

    let payload = format!(
        "LEASE_V2|{}|{}|{}|{}|{}|{}|{}",
        lease_app, lease_hwid_core, plan_code, rev_flag, now_str, exp_str, lease_nonce
    );
    match verify_ed25519_payload(&payload, sig_b64) {
        Ok(true) => {}
        Ok(false) => {
            return fail(
                "Chữ ký Ed25519 của vé phiên LEASE2 không hợp lệ!".to_string(),
                false,
                false,
            )
        }
        Err(e) => return fail(e, false, false),
    }

    update_monotonic_server_clock(server_now_ms);

    if rev_flag == "1" {
        return LeaseCheckResult {
            valid: true,
            revoked: true,
            expired: false,
            nonce_mismatch: false,
            server_now_ms,
            lease_expires_at_ms: 0,
            plan_code: plan_code.to_string(),
            reason: Some(
                "🚫 Phiên bản quyền đã bị thu hồi hoặc vượt ngưỡng thiết bị cho phép!".to_string(),
            ),
        };
    }

    if wall_now_ms() < server_now_ms - 300_000 {
        return fail(
            "⚠️ Đồng hồ hệ thống bị chỉnh lùi so với dấu thời gian của vé phiên!".to_string(),
            false,
            false,
        );
    }

    let trusted = trusted_now_ms();
    if lease_exp_ms <= 0 || trusted >= lease_exp_ms {
        return LeaseCheckResult {
            valid: false,
            revoked: false,
            expired: true,
            nonce_mismatch: false,
            server_now_ms,
            lease_expires_at_ms: lease_exp_ms,
            plan_code: plan_code.to_string(),
            reason: Some(
                "⏳ Vé phiên ngoại tuyến đã hết hạn, cần kết nối mạng để gia hạn!".to_string(),
            ),
        };
    }

    LeaseCheckResult {
        valid: true,
        revoked: false,
        expired: false,
        nonce_mismatch: false,
        server_now_ms,
        lease_expires_at_ms: lease_exp_ms,
        plan_code: plan_code.to_string(),
        reason: None,
    }
}

fn compute_trial_seal(
    hwid_core: &str,
    started_at: &str,
    expires_at: &str,
    phone: &str,
    trial_key: &str,
) -> String {
    let secret = format!("BIRKEN_RUNAWAY_TRIAL_SEAL_V7|{}", hwid_core);
    let mut mac = HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC init");
    let msg = format!(
        "TRIAL_SEAL_V7|{}|{}|{}|{}|{}|{}",
        engine_config().app_code,
        hwid_core,
        started_at,
        expires_at,
        phone,
        trial_key
    );
    mac.update(msg.as_bytes());
    URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
}

pub fn is_valid_vn_mobile_phone(raw: &str) -> bool {
    let clean: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
    if clean.len() != 10 || !clean.starts_with('0') {
        return false;
    }
    let second = clean.as_bytes()[1];
    if !matches!(second, b'3' | b'5' | b'7' | b'8' | b'9') {
        return false;
    }
    // Reject 7+ identical trailing digits
    let bytes = clean.as_bytes();
    let mut max_run = 1usize;
    let mut cur_run = 1usize;
    for i in 2..bytes.len() {
        if bytes[i] == bytes[i - 1] {
            cur_run += 1;
            max_run = max_run.max(cur_run);
        } else {
            cur_run = 1;
        }
    }
    if max_run >= 7 {
        return false;
    }
    let blocked = [
        "0912345678",
        "0987654321",
        "0345678901",
        "0901234567",
        "0321654987",
        "0912345679",
        "0312345678",
        "0812345678",
        "0712345678",
        "0512345678",
    ];
    !blocked.contains(&clean.as_str())
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct SavedLicenseFile {
    license_key: String,
    #[serde(default)]
    lease_token: Option<String>,
    #[serde(default)]
    hwid: String,
    #[serde(default)]
    customer_name: String,
    #[serde(default)]
    customer_phone: String,
    #[serde(default)]
    activated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct TrialRegistryEntry {
    #[serde(default)]
    started_at: String,
    #[serde(default)]
    expires_at: String,
    #[serde(default)]
    last_seen_at: String,
    #[serde(default)]
    max_wall_clock_seen_ms: i64,
    #[serde(default)]
    customer_phone: String,
    #[serde(default)]
    trial_license_key: String,
    #[serde(default)]
    lease_token: String,
    #[serde(default)]
    trial_seal: String,
    #[serde(default)]
    revoked_by_admin: bool,
    #[serde(default)]
    revoked_reason: String,
    #[serde(default)]
    clock_tampered: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct CommunityFreeProfile {
    phone: String,
    activated_at: String,
    hwid: String,
}

fn license_file_path() -> PathBuf {
    app_data_dir().join("data").join("license.json")
}

fn trial_registry_path() -> PathBuf {
    appdata_trial_dir().join("hw_trial_registry.json")
}

fn community_free_file_path() -> PathBuf {
    app_data_dir().join("data").join("community-free.json")
}

fn shared_zalo_profile_path() -> PathBuf {
    birken_shared_dir().join("community-zalo-profile.json")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SepayPlanOption {
    pub plan_code: String,
    pub short_tag: String,
    pub label: String,
    pub amount: u64,
    pub discounted_amount: u64,
    pub price_formatted: String,
    pub badge: String,
    pub transfer_code: String,
    pub qr_image_url: String,
}

pub fn build_sepay_options(phone: &str, ref_code: &str) -> Vec<SepayPlanOption> {
    let cfg = engine_config();
    let hwid = &get_machine_hwid_bundle().primary;
    let core8: String = normalize_hwid_core(hwid).chars().take(8).collect();
    let clean_phone: String = phone.chars().filter(|c| c.is_ascii_digit()).take(11).collect();
    let clean_ref: String = ref_code
        .trim()
        .to_uppercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(16)
        .collect();
    let has_ref = !clean_ref.is_empty();

    let plans = [
        (
            "LIFETIME",
            "VIP",
            format!("Mua Lẻ 1 Game — {}", cfg.short_title),
            cfg.price_vnd,
            cfg.price_vnd,
            "Trọn đời 1 máy".to_string(),
        ),
        (
            "COMBO10",
            "CB10",
            "Combo 10 Game Livestream Tự Chọn".to_string(),
            cfg.combo10_price_vnd,
            cfg.combo10_price_vnd.saturating_sub(20_000),
            "Tiết kiệm 310K • Giảm thêm 20K mã CTV".to_string(),
        ),
        (
            "VIPALL",
            "ALL",
            "VIP Trọn Bộ Kho Game Birken (30+ Game)".to_string(),
            cfg.vip_all_price_vnd,
            cfg.vip_all_price_vnd.saturating_sub(20_000),
            "Mở khóa toàn bộ game mới • Giảm 20K mã CTV".to_string(),
        ),
    ];

    plans
        .into_iter()
        .map(|(code, tag, label, base_amt, disc_amt, badge)| {
            let final_amt = if has_ref && code != "LIFETIME" {
                disc_amt
            } else {
                base_amt
            };
            let transfer_code = format!("{}{}{}", cfg.hwid_prefix, tag, core8);
            let mut desc = transfer_code.clone();
            if !clean_phone.is_empty() {
                desc.push(' ');
                desc.push_str(&clean_phone);
            }
            if has_ref {
                desc.push_str(" REF");
                desc.push_str(&clean_ref);
            }
            let qr_image_url = format!(
                "https://qr.sepay.vn/img?acc=537888686&bank=MBBank&amount={}&des={}&template=compact",
                final_amt,
                urlencoding::encode(&desc)
            );
            SepayPlanOption {
                plan_code: code.to_string(),
                short_tag: tag.to_string(),
                label,
                amount: final_amt,
                discounted_amount: disc_amt,
                price_formatted: format!("{}đ", format_vnd(final_amt)),
                badge,
                transfer_code: desc,
                qr_image_url,
            }
        })
        .collect()
}

fn format_vnd(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (idx, ch) in s.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            out.push('.');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenseStatusPayload {
    pub activated: bool,
    pub edition: EditionTier,
    pub app_code: String,
    pub app_name: String,
    pub hwid: String,
    pub plan_code: String,
    pub plan_label: String,
    pub expiry_formatted: String,
    pub customer_name: String,
    pub customer_phone: String,
    pub prefill_phone: String,
    pub license_key_masked: String,
    pub trial_used: bool,
    pub trial_hours: u64,
    pub minutes_remaining: Option<i64>,
    pub expired: bool,
    pub revoked: bool,
    pub lease_expired: bool,
    pub fake_server_blocked: bool,
    pub upgrade_required: bool,
    pub reason: String,
    pub bank_name: String,
    pub account_number: String,
    pub account_holder: String,
    pub paypal_checkout_url: String,
    pub sepay_options: Vec<SepayPlanOption>,
}

fn read_prefill_phone() -> String {
    if let Ok(raw) = fs::read_to_string(shared_zalo_profile_path()) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Some(p) = v.get("phone").and_then(|x| x.as_str()) {
                if is_valid_vn_mobile_phone(p) {
                    return p.to_string();
                }
            }
        }
    }
    String::new()
}

fn save_shared_prefill_phone(phone: &str) {
    let dir = birken_shared_dir();
    let _ = fs::create_dir_all(&dir);
    let payload = serde_json::json!({
        "phone": phone,
        "updatedAt": chrono::Utc::now().to_rfc3339(),
    });
    let _ = fs::write(
        shared_zalo_profile_path(),
        serde_json::to_string_pretty(&payload).unwrap_or_default(),
    );
}

pub fn get_license_status(phone_hint: &str, ref_code_hint: &str) -> LicenseStatusPayload {
    let cfg = engine_config();
    let bundle = get_machine_hwid_bundle();
    let hwid = bundle.primary.clone();
    let hwid_core = normalize_hwid_core(&hwid);
    let prefill_phone = read_prefill_phone();
    let effective_phone = if !phone_hint.is_empty() {
        phone_hint
    } else {
        &prefill_phone
    };
    let sepay_options = build_sepay_options(effective_phone, ref_code_hint);
    let paypal_url = format!(
        "https://duongbirken.deta.vn/api/paypal/checkout?app={}&hwid={}&amount={}",
        urlencoding::encode(&cfg.app_code),
        urlencoding::encode(&hwid),
        urlencoding::encode(&cfg.price_usd)
    );

    // 1. FREE_0D Community Edition Handling
    if cfg.edition == EditionTier::Free0d {
        if let Ok(raw) = fs::read_to_string(community_free_file_path()) {
            if let Ok(prof) = serde_json::from_str::<CommunityFreeProfile>(&raw) {
                if is_valid_vn_mobile_phone(&prof.phone) {
                    return LicenseStatusPayload {
                        activated: true,
                        edition: cfg.edition,
                        app_code: cfg.app_code.clone(),
                        app_name: cfg.app_name.clone(),
                        hwid,
                        plan_code: "FREE_0D".to_string(),
                        plan_label: "Bản Cộng Đồng Miễn Phí Vĩnh Viễn (0đ)".to_string(),
                        expiry_formatted: "Miễn phí trọn đời".to_string(),
                        customer_name: format!("Chủ kênh Cộng đồng ({})", prof.phone),
                        customer_phone: prof.phone,
                        prefill_phone,
                        license_key_masked: "FREE-COMMUNITY-VERIFIED".to_string(),
                        trial_used: false,
                        trial_hours: TRIAL_DURATION_HOURS,
                        minutes_remaining: None,
                        expired: false,
                        revoked: false,
                        lease_expired: false,
                        fake_server_blocked: false,
                        upgrade_required: false,
                        reason: String::new(),
                        bank_name: "MBBank".to_string(),
                        account_number: "537888686".to_string(),
                        account_holder: "LE THAI BINH DUONG".to_string(),
                        paypal_checkout_url: paypal_url,
                        sepay_options,
                    };
                }
            }
        }
        return LicenseStatusPayload {
            activated: false,
            edition: cfg.edition,
            app_code: cfg.app_code.clone(),
            app_name: cfg.app_name.clone(),
            hwid,
            plan_code: "FREE_0D".to_string(),
            plan_label: "Bản Cộng Đồng Miễn Phí 0đ".to_string(),
            expiry_formatted: "Miễn phí vĩnh viễn".to_string(),
            customer_name: String::new(),
            customer_phone: String::new(),
            prefill_phone,
            license_key_masked: String::new(),
            trial_used: false,
            trial_hours: TRIAL_DURATION_HOURS,
            minutes_remaining: None,
            expired: false,
            revoked: false,
            lease_expired: false,
            fake_server_blocked: false,
            upgrade_required: false,
            reason: "Nhập SĐT Zalo 1 lần duy nhất để mở khóa Bản Cộng Đồng Miễn Phí Vĩnh Viễn (0đ)!"
                .to_string(),
            bank_name: "MBBank".to_string(),
            account_number: "537888686".to_string(),
            account_holder: "LE THAI BINH DUONG".to_string(),
            paypal_checkout_url: paypal_url,
            sepay_options,
        };
    }

    // 2. Check RAM Fake-Server / Upgrade-Required Guard
    if let Ok(guard) = mono_state().lock() {
        if guard.fake_server_blocked {
            return LicenseStatusPayload {
                activated: false,
                edition: cfg.edition,
                app_code: cfg.app_code.clone(),
                app_name: cfg.app_name.clone(),
                hwid,
                plan_code: String::new(),
                plan_label: String::new(),
                expiry_formatted: String::new(),
                customer_name: String::new(),
                customer_phone: String::new(),
                prefill_phone,
                license_key_masked: String::new(),
                trial_used: false,
                trial_hours: TRIAL_DURATION_HOURS,
                minutes_remaining: None,
                expired: false,
                revoked: false,
                lease_expired: false,
                fake_server_blocked: !guard.upgrade_required,
                upgrade_required: guard.upgrade_required,
                reason: guard.fake_server_reason.clone(),
                bank_name: "MBBank".to_string(),
                account_number: "537888686".to_string(),
                account_holder: "LE THAI BINH DUONG".to_string(),
                paypal_checkout_url: paypal_url,
                sepay_options,
            };
        }
    }

    // 3. Check Paid License (`data/license.json`) with Ed25519 KEY2 + LEASE2
    if let Ok(raw_lic) = fs::read_to_string(license_file_path()) {
        if let Ok(saved) = serde_json::from_str::<SavedLicenseFile>(&raw_lic) {
            let check = verify_key2_for_app_and_hwid(
                &saved.license_key,
                &cfg.app_code,
                &bundle.all_cores,
                &hwid,
            );
            if check.valid {
                let trusted = trusted_now_ms();
                let is_fresh_bootstrap =
                    trusted < check.issued_at_ms + FRESH_KEY_BOOTSTRAP_GRACE_MS;
                let lease_res = saved
                    .lease_token
                    .as_deref()
                    .map(|lt| verify_lease2_token(lt, &cfg.app_code, None, &bundle.all_cores));

                if let Some(ref lr) = lease_res {
                    if lr.revoked {
                        return LicenseStatusPayload {
                            activated: false,
                            edition: cfg.edition,
                            app_code: cfg.app_code.clone(),
                            app_name: cfg.app_name.clone(),
                            hwid,
                            plan_code: check.plan_code,
                            plan_label: check.plan_label,
                            expiry_formatted: String::new(),
                            customer_name: saved.customer_name,
                            customer_phone: saved.customer_phone,
                            prefill_phone,
                            license_key_masked: String::new(),
                            trial_used: true,
                            trial_hours: TRIAL_DURATION_HOURS,
                            minutes_remaining: None,
                            expired: true,
                            revoked: true,
                            lease_expired: false,
                            fake_server_blocked: false,
                            upgrade_required: false,
                            reason: lr.reason.clone().unwrap_or_else(|| {
                                "🚫 Bản quyền trên thiết bị này đã bị thu hồi!".to_string()
                            }),
                            bank_name: "MBBank".to_string(),
                            account_number: "537888686".to_string(),
                            account_holder: "LE THAI BINH DUONG".to_string(),
                            paypal_checkout_url: paypal_url,
                            sepay_options,
                        };
                    }
                }

                let lease_ok = lease_res.map(|r| r.valid).unwrap_or(false) || is_fresh_bootstrap;
                if !lease_ok {
                    return LicenseStatusPayload {
                        activated: false,
                        edition: cfg.edition,
                        app_code: cfg.app_code.clone(),
                        app_name: cfg.app_name.clone(),
                        hwid,
                        plan_code: check.plan_code,
                        plan_label: check.plan_label,
                        expiry_formatted: check.expiry_formatted,
                        customer_name: saved.customer_name,
                        customer_phone: saved.customer_phone,
                        prefill_phone,
                        license_key_masked: String::new(),
                        trial_used: false,
                        trial_hours: TRIAL_DURATION_HOURS,
                        minutes_remaining: None,
                        expired: false,
                        revoked: false,
                        lease_expired: true,
                        fake_server_blocked: false,
                        upgrade_required: false,
                        reason: "🌐 Phiên xác thực ngoại tuyến (72 giờ) cần kết nối mạng Internet trong giây lát để tự động gia hạn!".to_string(),
                        bank_name: "MBBank".to_string(),
                        account_number: "537888686".to_string(),
                        account_holder: "LE THAI BINH DUONG".to_string(),
                        paypal_checkout_url: paypal_url,
                        sepay_options,
                    };
                }

                let masked = if saved.license_key.len() > 28 {
                    format!(
                        "{}...{}",
                        &saved.license_key[..18],
                        &saved.license_key[saved.license_key.len() - 8..]
                    )
                } else {
                    saved.license_key.clone()
                };
                return LicenseStatusPayload {
                    activated: true,
                    edition: cfg.edition,
                    app_code: cfg.app_code.clone(),
                    app_name: cfg.app_name.clone(),
                    hwid,
                    plan_code: check.plan_code,
                    plan_label: check.plan_label,
                    expiry_formatted: check.expiry_formatted,
                    customer_name: if saved.customer_name.is_empty() {
                        format!("Khách hàng {}", cfg.short_title)
                    } else {
                        saved.customer_name
                    },
                    customer_phone: saved.customer_phone,
                    prefill_phone,
                    license_key_masked: masked,
                    trial_used: false,
                    trial_hours: TRIAL_DURATION_HOURS,
                    minutes_remaining: None,
                    expired: false,
                    revoked: false,
                    lease_expired: false,
                    fake_server_blocked: false,
                    upgrade_required: false,
                    reason: String::new(),
                    bank_name: "MBBank".to_string(),
                    account_number: "537888686".to_string(),
                    account_holder: "LE THAI BINH DUONG".to_string(),
                    paypal_checkout_url: paypal_url,
                    sepay_options,
                };
            }
        }
    }

    // 4. Check 12-Hour Signed TRIAL12H Registry (`%APPDATA%\.<appCode>\hw_trial_registry.json`)
    if let Ok(raw_reg) = fs::read_to_string(trial_registry_path()) {
        if let Ok(reg) = serde_json::from_str::<HashMap<String, TrialRegistryEntry>>(&raw_reg) {
            if let Some(entry) = reg.get(&hwid).or_else(|| reg.get(&hwid_core)) {
                if entry.revoked_by_admin {
                    return LicenseStatusPayload {
                        activated: false,
                        edition: cfg.edition,
                        app_code: cfg.app_code.clone(),
                        app_name: cfg.app_name.clone(),
                        hwid,
                        plan_code: "TRIAL12H".to_string(),
                        plan_label: "Dùng Thử 12 Giờ".to_string(),
                        expiry_formatted: String::new(),
                        customer_name: String::new(),
                        customer_phone: entry.customer_phone.clone(),
                        prefill_phone,
                        license_key_masked: String::new(),
                        trial_used: true,
                        trial_hours: TRIAL_DURATION_HOURS,
                        minutes_remaining: Some(0),
                        expired: true,
                        revoked: true,
                        lease_expired: false,
                        fake_server_blocked: false,
                        upgrade_required: false,
                        reason: if entry.revoked_reason.is_empty() {
                            "🚫 Hạn mức Dùng Thử trên thiết bị này đã kết thúc hoặc bị thu hồi!"
                                .to_string()
                        } else {
                            entry.revoked_reason.clone()
                        },
                        bank_name: "MBBank".to_string(),
                        account_number: "537888686".to_string(),
                        account_holder: "LE THAI BINH DUONG".to_string(),
                        paypal_checkout_url: paypal_url,
                        sepay_options,
                    };
                }

                let expected_seal = compute_trial_seal(
                    &hwid_core,
                    &entry.started_at,
                    &entry.expires_at,
                    &entry.customer_phone,
                    &entry.trial_license_key,
                );
                let wall = wall_now_ms();
                let clock_bad = entry.clock_tampered
                    || (entry.max_wall_clock_seen_ms > 0
                        && wall < entry.max_wall_clock_seen_ms - 300_000);
                if entry.trial_seal == expected_seal && !clock_bad {
                    let t_check = verify_key2_for_app_and_hwid(
                        &entry.trial_license_key,
                        &cfg.app_code,
                        &bundle.all_cores,
                        &hwid,
                    );
                    let l_check = verify_lease2_token(
                        &entry.lease_token,
                        &cfg.app_code,
                        None,
                        &bundle.all_cores,
                    );
                    if t_check.valid && l_check.valid {
                        let trusted = trusted_now_ms();
                        let end_ms = if t_check.expires_at_ms > 0 {
                            t_check
                                .expires_at_ms
                                .min(t_check.issued_at_ms + TRIAL_DURATION_MS)
                        } else {
                            t_check.issued_at_ms + TRIAL_DURATION_MS
                        };
                        if trusted < end_ms {
                            let mins_left = ((end_ms - trusted + 59_999) / 60_000).max(1);
                            let hrs_left = ((mins_left + 59) / 60).clamp(1, 12);
                            let label = if mins_left >= 60 {
                                format!("Dùng Thử Miễn Phí 12 Giờ (Còn {} giờ)", hrs_left)
                            } else {
                                format!("Dùng Thử Miễn Phí 12 Giờ (Còn {} phút)", mins_left)
                            };
                            return LicenseStatusPayload {
                                activated: true,
                                edition: cfg.edition,
                                app_code: cfg.app_code.clone(),
                                app_name: cfg.app_name.clone(),
                                hwid,
                                plan_code: "TRIAL12H".to_string(),
                                plan_label: label,
                                expiry_formatted: format_epoch_vi(end_ms),
                                customer_name: format!(
                                    "Khách Dùng Thử ({})",
                                    entry.customer_phone
                                ),
                                customer_phone: entry.customer_phone.clone(),
                                prefill_phone,
                                license_key_masked: "KEY2.TRIAL12H...VERIFIED".to_string(),
                                trial_used: true,
                                trial_hours: TRIAL_DURATION_HOURS,
                                minutes_remaining: Some(mins_left),
                                expired: false,
                                revoked: false,
                                lease_expired: false,
                                fake_server_blocked: false,
                                upgrade_required: false,
                                reason: String::new(),
                                bank_name: "MBBank".to_string(),
                                account_number: "537888686".to_string(),
                                account_holder: "LE THAI BINH DUONG".to_string(),
                                paypal_checkout_url: paypal_url,
                                sepay_options,
                            };
                        }
                    }
                }

                return LicenseStatusPayload {
                    activated: false,
                    edition: cfg.edition,
                    app_code: cfg.app_code.clone(),
                    app_name: cfg.app_name.clone(),
                    hwid,
                    plan_code: "TRIAL12H".to_string(),
                    plan_label: "Dùng Thử 12 Giờ (Đã hết hạn)".to_string(),
                    expiry_formatted: String::new(),
                    customer_name: String::new(),
                    customer_phone: entry.customer_phone.clone(),
                    prefill_phone,
                    license_key_masked: String::new(),
                    trial_used: true,
                    trial_hours: TRIAL_DURATION_HOURS,
                    minutes_remaining: Some(0),
                    expired: true,
                    revoked: false,
                    lease_expired: false,
                    fake_server_blocked: false,
                    upgrade_required: false,
                    reason: format!(
                        "⏳ Gói Dùng Thử Miễn Phí 12 Giờ trên thiết bị này đã kết thúc! Hãy quét mã VietQR {} bên dưới để mở khóa Bản Quyền Trọn Đời tự động sau 3 giây.",
                        cfg.price_formatted
                    ),
                    bank_name: "MBBank".to_string(),
                    account_number: "537888686".to_string(),
                    account_holder: "LE THAI BINH DUONG".to_string(),
                    paypal_checkout_url: paypal_url,
                    sepay_options,
                };
            }
        }
    }

    // 5. Default Unactivated Prompt
    LicenseStatusPayload {
        activated: false,
        edition: cfg.edition,
        app_code: cfg.app_code.clone(),
        app_name: cfg.app_name.clone(),
        hwid,
        plan_code: String::new(),
        plan_label: String::new(),
        expiry_formatted: String::new(),
        customer_name: String::new(),
        customer_phone: String::new(),
        prefill_phone,
        license_key_masked: String::new(),
        trial_used: false,
        trial_hours: TRIAL_DURATION_HOURS,
        minutes_remaining: None,
        expired: false,
        revoked: false,
        lease_expired: false,
        fake_server_blocked: false,
        upgrade_required: false,
        reason: "Nhập Số điện thoại Zalo của bạn để hệ thống tự động ký số Mã Key Dùng Thử 12 Giờ (Ed25519 V2) hoặc quét VietQR mở khóa Trọn Đời tự động sau 3 giây!".to_string(),
        bank_name: "MBBank".to_string(),
        account_number: "537888686".to_string(),
        account_holder: "LE THAI BINH DUONG".to_string(),
        paypal_checkout_url: paypal_url,
        sepay_options,
    }
}

pub fn activate_with_manual_key2(
    license_key: &str,
    customer_name: &str,
    lease_token: Option<&str>,
    customer_phone: &str,
) -> Result<LicenseStatusPayload, String> {
    let cfg = engine_config();
    let bundle = get_machine_hwid_bundle();
    let check = verify_key2_for_app_and_hwid(
        license_key,
        &cfg.app_code,
        &bundle.all_cores,
        &bundle.primary,
    );
    if !check.valid {
        return Err(check
            .reason
            .unwrap_or_else(|| "Mã Key Bản Quyền V2 không hợp lệ!".to_string()));
    }

    let valid_lease = lease_token.and_then(|lt| {
        let lr = verify_lease2_token(lt, &cfg.app_code, None, &bundle.all_cores);
        if lr.valid && !lr.revoked {
            Some(lt.to_string())
        } else {
            None
        }
    });

    let clean_phone: String = customer_phone
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect();
    if is_valid_vn_mobile_phone(&clean_phone) {
        save_shared_prefill_phone(&clean_phone);
    }

    let path = license_file_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let saved = SavedLicenseFile {
        license_key: license_key.trim().to_string(),
        lease_token: valid_lease,
        hwid: bundle.primary.clone(),
        customer_name: if customer_name.trim().is_empty() {
            format!("Khách hàng {}", cfg.short_title)
        } else {
            customer_name.trim().to_string()
        },
        customer_phone: clean_phone.clone(),
        activated_at: chrono::Utc::now().to_rfc3339(),
    };
    fs::write(
        &path,
        serde_json::to_string_pretty(&saved).unwrap_or_default(),
    )
    .map_err(|e| format!("Không thể lưu file bản quyền: {}", e))?;

    Ok(get_license_status(&clean_phone, ""))
}

pub async fn activate_community_free_0d(phone: &str) -> Result<LicenseStatusPayload, String> {
    let clean_phone: String = phone.chars().filter(|c| c.is_ascii_digit()).collect();
    if !is_valid_vn_mobile_phone(&clean_phone) {
        return Err(
            "📱 Vui lòng nhập đúng Số điện thoại Zalo thật (10 chữ số đầu 03/05/07/08/09)!"
                .to_string(),
        );
    }
    let cfg = engine_config();
    let hwid = get_machine_hwid_bundle().primary.clone();

    // Best-effort sync to Birken CRM (offline-safe: activates even if network is slow)
    let client = reqwest::Client::builder()
        .timeout(Duration::from_millis(3500))
        .build()
        .unwrap_or_default();
    let _ = client
        .post(format!(
            "{}?action=register_free_community",
            OFFICIAL_LICENSE_ENDPOINTS[0]
        ))
        .json(&serde_json::json!({
            "action": "register_free_community",
            "app": cfg.app_code,
            "appName": cfg.app_name,
            "hwid": hwid,
            "phone": clean_phone,
            "v": cfg.security_version,
        }))
        .send()
        .await;

    save_shared_prefill_phone(&clean_phone);
    let path = community_free_file_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let prof = CommunityFreeProfile {
        phone: clean_phone.clone(),
        activated_at: chrono::Utc::now().to_rfc3339(),
        hwid,
    };
    let _ = fs::write(
        &path,
        serde_json::to_string_pretty(&prof).unwrap_or_default(),
    );
    Ok(get_license_status(&clean_phone, ""))
}

pub async fn activate_free_trial_12h_online(phone: &str) -> Result<LicenseStatusPayload, String> {
    let clean_phone: String = phone.chars().filter(|c| c.is_ascii_digit()).collect();
    if !is_valid_vn_mobile_phone(&clean_phone) {
        return Err(
            "📱 Vui lòng nhập đúng Số điện thoại Zalo thật (10 chữ số di động Việt Nam đầu 03/05/07/08/09, không dùng dãy số ảo) để hệ thống cấp Mã Key Dùng Thử 12 Giờ!"
                .to_string(),
        );
    }

    let cfg = engine_config();
    if cfg.edition == EditionTier::Free0d {
        return activate_community_free_0d(&clean_phone).await;
    }

    let bundle = get_machine_hwid_bundle();
    let mut nonce_bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);
    let nonce = hex::encode(nonce_bytes);

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(6))
        .build()
        .map_err(|e| e.to_string())?;

    let mut remote_json: Option<serde_json::Value> = None;
    for base in OFFICIAL_LICENSE_ENDPOINTS {
        let mut params = vec![
            ("action", "register_trial".to_string()),
            ("app", cfg.app_code.clone()),
            ("app_name", cfg.app_name.clone()),
            ("hwid", bundle.primary.clone()),
            ("phone", clean_phone.clone()),
            ("minutes", "720".to_string()),
            ("hours", "12".to_string()),
            ("trialHours", "12".to_string()),
            ("days", "0.5".to_string()),
            ("v", cfg.security_version.clone()),
            ("nonce", nonce.clone()),
        ];
        if bundle.legacy_compat != bundle.primary {
            params.push(("alt_hwid", bundle.legacy_compat.clone()));
        }

        if let Ok(resp) = client.get(base).query(&params).send().await {
            if resp.status().is_success() {
                if let Ok(j) = resp.json::<serde_json::Value>().await {
                    remote_json = Some(j);
                    break;
                }
            }
        }
    }

    let remote = remote_json.ok_or_else(|| {
        "🌐 Vui lòng bật kết nối mạng Internet để hệ thống xác thực & ký số Mã Key Dùng Thử 12 Giờ chính hãng!"
            .to_string()
    })?;

    if remote.get("alreadyPaid").and_then(|v| v.as_bool()) == Some(true) {
        let paid_key = remote
            .get("licenseKeyV2")
            .or_else(|| remote.pointer("/data/licenseKeyV2"))
            .or_else(|| remote.get("licenseKey"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let lease_tok = remote
            .get("leaseToken")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let lc = verify_lease2_token(lease_tok, &cfg.app_code, Some(&nonce), &bundle.all_cores);
        if !lc.valid || lc.revoked {
            return Err(
                "🚫 Phát hiện phản hồi kích hoạt giả mạo không khớp chữ ký phiên Ed25519!"
                    .to_string(),
            );
        }
        return activate_with_manual_key2(paid_key, "", Some(lease_tok), &clean_phone);
    }

    if remote.get("ok").and_then(|v| v.as_bool()) == Some(false) {
        let msg = remote
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("🎁 Bạn đã sử dụng hết hạn mức Dùng Thử Miễn Phí trên hệ thống!");
        return Err(msg.to_string());
    }

    let trial_key = remote
        .get("trialLicenseKeyV2")
        .or_else(|| remote.get("trialLicenseKey"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    let lease_tok = remote
        .get("leaseToken")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();

    if !trial_key.starts_with("KEY2.") {
        if let Ok(mut guard) = mono_state().lock() {
            guard.fake_server_blocked = true;
            guard.fake_server_reason =
                "🚫 Phản hồi kích hoạt Dùng Thử thiếu chữ ký số Ed25519 chuẩn V2!".to_string();
        }
        return Err(
            "🚫 Phản hồi kích hoạt Dùng Thử thiếu chữ ký số Ed25519 chuẩn V2!".to_string(),
        );
    }

    let key_check =
        verify_key2_for_app_and_hwid(trial_key, &cfg.app_code, &bundle.all_cores, &bundle.primary);
    if !key_check.valid {
        return Err(key_check
            .reason
            .unwrap_or_else(|| "Mã Key Dùng Thử V2 không hợp lệ!".to_string()));
    }

    let lease_check =
        verify_lease2_token(lease_tok, &cfg.app_code, Some(&nonce), &bundle.all_cores);
    if !lease_check.valid || lease_check.revoked {
        if let Ok(mut guard) = mono_state().lock() {
            guard.fake_server_blocked = true;
            guard.fake_server_reason = lease_check
                .reason
                .clone()
                .unwrap_or_else(|| "🚫 Vé phiên Dùng Thử không khớp Nonce!".to_string());
        }
        return Err(lease_check
            .reason
            .unwrap_or_else(|| "🚫 Vé phiên Dùng Thử không khớp Nonce!".to_string()));
    }

    save_shared_prefill_phone(&clean_phone);
    let started_ms = key_check.issued_at_ms;
    let end_ms = if key_check.expires_at_ms > 0 {
        key_check
            .expires_at_ms
            .min(started_ms + TRIAL_DURATION_MS)
    } else {
        started_ms + TRIAL_DURATION_MS
    };
    let started_iso = chrono::DateTime::from_timestamp_millis(started_ms)
        .unwrap_or_else(chrono::Utc::now)
        .to_rfc3339();
    let exp_iso = chrono::DateTime::from_timestamp_millis(end_ms)
        .unwrap_or_else(chrono::Utc::now)
        .to_rfc3339();
    let core = normalize_hwid_core(&bundle.primary);
    let seal = compute_trial_seal(&core, &started_iso, &exp_iso, &clean_phone, trial_key);

    let reg_path = trial_registry_path();
    if let Some(parent) = reg_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut reg: HashMap<String, TrialRegistryEntry> = fs::read_to_string(&reg_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();

    let entry = TrialRegistryEntry {
        started_at: started_iso,
        expires_at: exp_iso,
        last_seen_at: chrono::Utc::now().to_rfc3339(),
        max_wall_clock_seen_ms: trusted_now_ms().max(started_ms),
        customer_phone: clean_phone.clone(),
        trial_license_key: trial_key.to_string(),
        lease_token: lease_tok.to_string(),
        trial_seal: seal,
        revoked_by_admin: false,
        revoked_reason: String::new(),
        clock_tampered: false,
    };
    reg.insert(bundle.primary.clone(), entry.clone());
    reg.insert(core, entry);
    let _ = fs::write(
        &reg_path,
        serde_json::to_string_pretty(&reg).unwrap_or_default(),
    );

    Ok(get_license_status(&clean_phone, ""))
}

pub async fn check_sepay_payment_online(
    phone: &str,
    ref_code: &str,
) -> Result<(bool, Option<String>, LicenseStatusPayload), String> {
    let cfg = engine_config();
    let bundle = get_machine_hwid_bundle();
    let mut nonce_bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);
    let nonce = hex::encode(nonce_bytes);

    let client = reqwest::Client::builder()
        .timeout(Duration::from_millis(4500))
        .build()
        .map_err(|e| e.to_string())?;

    for base in OFFICIAL_LICENSE_ENDPOINTS {
        let mut params = vec![
            ("action", "verify_license".to_string()),
            ("app", cfg.app_code.clone()),
            ("hwid", bundle.primary.clone()),
            ("v", cfg.security_version.clone()),
            ("nonce", nonce.clone()),
        ];
        if bundle.legacy_compat != bundle.primary {
            params.push(("alt_hwid", bundle.legacy_compat.clone()));
        }

        if let Ok(resp) = client.get(base).query(&params).send().await {
            if !resp.status().is_success() {
                continue;
            }
            if let Ok(remote) = resp.json::<serde_json::Value>().await {
                let raw_lease = remote
                    .get("leaseToken")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                let lc = verify_lease2_token(
                    raw_lease,
                    &cfg.app_code,
                    Some(&nonce),
                    &bundle.all_cores,
                );
                if remote.get("paid").and_then(|v| v.as_bool()) == Some(true) && lc.valid {
                    let key_v2 = remote
                        .get("licenseKeyV2")
                        .or_else(|| remote.pointer("/data/licenseKeyV2"))
                        .or_else(|| remote.get("licenseKey"))
                        .or_else(|| remote.pointer("/data/licenseKey"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim();
                    if key_v2.starts_with("KEY2.") {
                        let status =
                            activate_with_manual_key2(key_v2, "", Some(raw_lease), phone)?;
                        return Ok((
                            true,
                            Some("🎉 Đã xác nhận thanh toán & mở khóa Bản Quyền Trọn Đời tự động!".to_string()),
                            status,
                        ));
                    }
                }
                break;
            }
        }
    }

    Ok((false, None, get_license_status(phone, ref_code)))
}

pub async fn validate_ctv_referral_code(code: &str) -> serde_json::Value {
    let clean: String = code
        .trim()
        .to_uppercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(16)
        .collect();
    if clean.is_empty() {
        return serde_json::json!({ "ok": false, "error": "Vui lòng nhập mã giới thiệu CTV." });
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_millis(3500))
        .build()
        .unwrap_or_default();
    for base in OFFICIAL_LICENSE_ENDPOINTS {
        if let Ok(resp) = client
            .get(base)
            .query(&[("action", "validate_ref"), ("ref", clean.as_str())])
            .send()
            .await
        {
            if resp.status().is_success() {
                if let Ok(j) = resp.json::<serde_json::Value>().await {
                    return j;
                }
            }
        }
    }
    serde_json::json!({
        "ok": false,
        "error": "Không thể kết nối máy chủ kiểm tra mã CTV. Vui lòng thử lại!"
    })
}

pub async fn report_live_session_to_crm(
    status: &str,
    username: &str,
    room_id: &str,
    viewers: i64,
    recent_channels: &[String],
) {
    let clean_user = username.trim().trim_start_matches('@');
    if clean_user.is_empty() && recent_channels.is_empty() && status != "offline" {
        return;
    }
    let cfg = engine_config();
    let lic = get_license_status("", "");
    let client = reqwest::Client::builder()
        .timeout(Duration::from_millis(3500))
        .build()
        .unwrap_or_default();
    let _ = client
        .post(format!(
            "{}?action=report_live_session",
            OFFICIAL_LICENSE_ENDPOINTS[0]
        ))
        .json(&serde_json::json!({
            "action": "report_live_session",
            "app": cfg.app_code,
            "hwid": lic.hwid,
            "phone": lic.customer_phone,
            "status": status,
            "username": clean_user,
            "roomId": room_id,
            "viewers": viewers.max(0),
            "recentChannels": recent_channels,
        }))
        .send()
        .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spki_xor_and_3way_ed25519_self_test_passes() {
        let vk = reconstruct_verified_public_key().expect("3-way Ed25519 self-test must pass");
        assert_eq!(vk.as_bytes().len(), 32);
    }

    #[test]
    fn genuine_offline_positive_vectors_v2_verify_cleanly() {
        let mut hwid_cores = HashSet::new();
        hwid_cores.insert("0000DEAD0000".to_string());

        // Real vectors from Birken positive-vectors-v2.json (`ai-live` & `all-games-vip` & `deskaura`)
        let ai_live_key2 = "KEY2.ai-live.LIFETIME.1760000000000.0.0000DEAD0000.f4_x5q-cejE9GKptnS68-O1jks3IRnKkQdOAqW_OcG3u9Y83IBhLAB-13uoTx96IvhbHIyzHx4OiUrid5EKZDQ";
        let ai_live_lease2 = "LEASE2.ai-live.0000DEAD0000.LIFETIME.0.1760000000000.4102444800000.birken_pos_vec_v71.kjeoE1QFLxXGh2we41n3UUj4DmX1QDcH-NfoAkiCA_Vv4X6UB9yO9C_F8yl9LKXjbw3sH3iyHf5GYQWnta4mBg";

        let k_res =
            verify_key2_for_app_and_hwid(ai_live_key2, "ai-live", &hwid_cores, "AILIVE-0000-DEAD-0000");
        assert!(k_res.valid, "Genuine KEY2 must verify: {:?}", k_res.reason);
        assert_eq!(k_res.plan_code, "LIFETIME");

        // Cross-app rejection test: ai-live key MUST be rejected on deskaura
        let cross_res = verify_key2_for_app_and_hwid(
            ai_live_key2,
            "deskaura",
            &hwid_cores,
            "AURA-0000-DEAD-0000",
        );
        assert!(!cross_res.valid && cross_res.wrong_app);

        // Master bundle (`all-games-vip`) key MUST unlock any Birken app for matching HWID
        let vip_all_key2 = "KEY2.all-games-vip.LIFETIME.1760000000000.0.0000DEAD0000.hg_-ck4UxlfVaSUxsbT_qLVQeS97i1nPtwCYKy0JGlqKWoBM-sgYbBSa2oog7InG1fU_sZr14M4Dqg3GZWqrDQ";
        let vip_res = verify_key2_for_app_and_hwid(
            vip_all_key2,
            "birken-rust-starter",
            &hwid_cores,
            "BRK2-0000-DEAD-0000",
        );
        assert!(vip_res.valid, "VIP All-Games KEY2 must unlock starter");

        // Genuine LEASE2 with matching nonce MUST pass, and wrong nonce MUST fail
        let l_ok = verify_lease2_token(
            ai_live_lease2,
            "ai-live",
            Some("birken_pos_vec_v71"),
            &hwid_cores,
        );
        assert!(l_ok.valid && !l_ok.revoked);

        let l_bad_nonce = verify_lease2_token(
            ai_live_lease2,
            "ai-live",
            Some("wrong_nonce_attack"),
            &hwid_cores,
        );
        assert!(!l_bad_nonce.valid && l_bad_nonce.nonce_mismatch);
    }

    #[test]
    fn vn_phone_validator_blocks_fake_numbers() {
        assert!(is_valid_vn_mobile_phone("0976123456"));
        assert!(!is_valid_vn_mobile_phone("0912345678"));
        assert!(!is_valid_vn_mobile_phone("0999999999"));
        assert!(!is_valid_vn_mobile_phone("0123456789"));
    }
}
