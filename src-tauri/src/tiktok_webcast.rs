//! Native Rust TikTok LIVE Webcast Connector with 3-Layer Anti-429 Standard.
//! - Layer 1: 28-Param Direct `api-live/user/room/` Pre-Check & `roomId` Resolver (0 Euler quota burned on offline/typos).
//! - Layer 2: 4-Second Connect Cooldown + Native Binary WebSocket (`tokio-tungstenite`) + `im_enter_room` + `10s` `hb` + `ack` + Gzip `flate2` + Streak Gift Delta Deduplication + Adaptive Multi-Field User ID Extraction.
//! - Layer 3: Cross-Game Shared `BirkenShared/euler-sign-key.json` & `BirkenShared/recent-tiktok-channels.json` (compatible with both string & `{ username }` formats!).

use crate::config::{app_data_dir, birken_shared_dir};
use crate::license_v2::{report_live_session_to_crm, wall_now_ms};
use crate::tiktok_proto::*;
use flate2::read::GzDecoder;
use futures_util::{SinkExt, StreamExt};
use prost::Message;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{broadcast, watch, Mutex};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::protocol::Message as WsMessage;

pub const CONNECT_COOLDOWN_MS: i64 = 4_000;
static ANON_USER_SEQ: AtomicU64 = AtomicU64::new(1);

const DEFAULT_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveStats {
    pub is_connected: bool,
    pub is_connecting: bool,
    pub username: String,
    pub room_id: String,
    pub viewer_count: i64,
    pub total_likes: i64,
    pub total_gifts: i64,
    pub total_chats: i64,
    pub has_sign_api_key: bool,
    pub active_stages: usize,
    pub eco_gpu_saver: bool,
    pub error_code: Option<String>,
    pub error: Option<String>,
}

impl Default for LiveStats {
    fn default() -> Self {
        Self {
            is_connected: false,
            is_connecting: false,
            username: String::new(),
            room_id: String::new(),
            viewer_count: 0,
            total_likes: 0,
            total_gifts: 0,
            total_chats: 0,
            has_sign_api_key: !load_euler_sign_key().is_empty(),
            active_stages: 0,
            eco_gpu_saver: false,
            error_code: None,
            error: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SseFrame {
    pub event: String,
    pub data_json: String,
}

pub fn is_allowed_tiktok_avatar_host(host: &str) -> bool {
    let h = host.to_ascii_lowercase();
    let suffixes = [
        "tiktokcdn.com",
        "ibyteimg.com",
        "ibytedtos.com",
        "byteimg.com",
        "muscdn.com",
        "tiktokv.com",
        "akamaized.net",
    ];
    if suffixes
        .iter()
        .any(|s| h == *s || h.ends_with(&format!(".{}", s)))
    {
        return true;
    }
    // Also match regional `tiktokcdn-us.com`, `tiktokcdn-eu.com`, etc.
    if let Some(idx) = h.find("tiktokcdn-") {
        let sub = &h[idx..];
        if sub.ends_with(".com") && sub.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.') {
            return true;
        }
    }
    false
}

/// Adaptive Multi-Field User Extractor — NEVER collapses distinct viewers into static `'viewer'`!
pub fn extract_user_identity(user: Option<&User>) -> (String, String, String) {
    if let Some(u) = user {
        let uid = if !u.display_id.trim().is_empty() {
            u.display_id.trim().to_string()
        } else if !u.special_id.trim().is_empty() {
            u.special_id.trim().to_string()
        } else if u.id != 0 {
            u.id.to_string()
        } else if !u.sec_uid.trim().is_empty() {
            let s = u.sec_uid.trim();
            format!("sec_{}", &s[..s.len().min(16)])
        } else if !u.nickname.trim().is_empty() {
            format!("nick_{}", sanitize_nickname(&u.nickname))
        } else {
            format!("anon_{}", ANON_USER_SEQ.fetch_add(1, Ordering::Relaxed))
        };

        let nick = if !u.nickname.trim().is_empty() {
            sanitize_nickname(&u.nickname)
        } else {
            sanitize_nickname(&uid)
        };

        let raw_avatar = u
            .avatar_thumb
            .as_ref()
            .or(u.avatar_medium.as_ref())
            .or(u.avatar_large.as_ref())
            .and_then(|img| {
                img.url_list
                    .iter()
                    .find(|url| !url.to_ascii_lowercase().contains(".heic"))
                    .or_else(|| img.url_list.first())
            })
            .cloned()
            .unwrap_or_default();

        let proxied_avatar = proxy_tiktok_cdn_url(&raw_avatar);
        (uid, nick, proxied_avatar)
    } else {
        let seq = ANON_USER_SEQ.fetch_add(1, Ordering::Relaxed);
        (format!("anon_{}", seq), format!("Khán giả #{}", seq), String::new())
    }
}

pub fn proxy_tiktok_cdn_url(raw_url: &str) -> String {
    if raw_url.is_empty() {
        return String::new();
    }
    if let Ok(parsed) = url::Url::parse(raw_url) {
        if parsed.scheme() == "https" {
            if let Some(host) = parsed.host_str() {
                if is_allowed_tiktok_avatar_host(host) {
                    return format!("/api/avatar-proxy?url={}", urlencoding::encode(raw_url));
                }
            }
        }
    }
    String::new()
}

pub fn sanitize_nickname(raw: &str) -> String {
    let trimmed: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .take(28)
        .collect::<String>()
        .trim()
        .to_string();
    if trimmed.is_empty() {
        "Khán giả".to_string()
    } else {
        trimmed
    }
}

pub fn load_euler_sign_key() -> String {
    let shared_path = birken_shared_dir().join("euler-sign-key.json");
    let local_path = app_data_dir().join("data").join("euler-sign-key.json");
    for p in [shared_path, local_path] {
        if let Ok(raw) = fs::read_to_string(&p) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
                if let Some(k) = v
                    .get("signApiKey")
                    .or_else(|| v.get("apiKey"))
                    .and_then(|x| x.as_str())
                {
                    let clean = k.trim();
                    if !clean.is_empty() {
                        return clean.to_string();
                    }
                }
            }
        }
    }
    String::new()
}

pub fn save_euler_sign_key(key: &str) -> Result<(), String> {
    let clean = key.trim();
    let shared_dir = birken_shared_dir();
    let _ = fs::create_dir_all(&shared_dir);
    let payload = serde_json::json!({
        "signApiKey": clean,
        "updatedAt": chrono::Utc::now().to_rfc3339(),
    });
    let json_str = serde_json::to_string_pretty(&payload).unwrap_or_default();
    fs::write(shared_dir.join("euler-sign-key.json"), &json_str)
        .map_err(|e| format!("Không thể lưu Euler Sign Key: {}", e))?;
    let local_dir = app_data_dir().join("data");
    let _ = fs::create_dir_all(&local_dir);
    let _ = fs::write(local_dir.join("euler-sign-key.json"), &json_str);
    Ok(())
}

/// Compatible with BOTH `["user1", "user2"]` AND `[{ "username": "user1", "lastConnectedAt": "..." }]`
/// across all Birken games (`LIVE-DUAGHE`, `Thái Ảnh Pixel`, etc.) — zero `@[object object]` bug!
pub fn load_recent_channels() -> Vec<String> {
    let shared_file = birken_shared_dir().join("recent-tiktok-channels.json");
    let local_file = app_data_dir().join("data").join("recent-channels.json");
    let mut merged = Vec::new();

    for file in [shared_file, local_file] {
        if let Ok(raw) = fs::read_to_string(&file) {
            if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&raw) {
                let arr_opt = parsed
                    .as_array()
                    .or_else(|| parsed.get("channels").and_then(|c| c.as_array()));
                if let Some(arr) = arr_opt {
                    for item in arr {
                        let raw_val = if let Some(s) = item.as_str() {
                            s
                        } else if let Some(obj) = item.as_object() {
                            obj.get("username")
                                .or_else(|| obj.get("channel"))
                                .and_then(|x| x.as_str())
                                .unwrap_or("")
                        } else {
                            ""
                        };
                        let clean = raw_val
                            .trim()
                            .trim_start_matches('@')
                            .to_ascii_lowercase();
                        if !clean.is_empty()
                            && !clean.contains("[object")
                            && !merged.contains(&clean)
                        {
                            merged.push(clean);
                        }
                    }
                }
            }
        }
    }
    merged.truncate(8);
    merged
}

pub fn save_verified_recent_channel(clean_user: &str) {
    let mut list = load_recent_channels();
    list.retain(|u| u != clean_user);
    list.insert(0, clean_user.to_string());
    list.truncate(8);

    let shared_dir = birken_shared_dir();
    let _ = fs::create_dir_all(&shared_dir);
    let now_iso = chrono::Utc::now().to_rfc3339();
    // Save rich `{ username, lastConnectedAt }` objects so both object-expecting and string-expecting games work!
    let rich_entries: Vec<serde_json::Value> = list
        .iter()
        .map(|u| serde_json::json!({ "username": u, "lastConnectedAt": now_iso }))
        .collect();
    let _ = fs::write(
        shared_dir.join("recent-tiktok-channels.json"),
        serde_json::to_string_pretty(&rich_entries).unwrap_or_default(),
    );

    let local_dir = app_data_dir().join("data");
    let _ = fs::create_dir_all(&local_dir);
    let _ = fs::write(
        local_dir.join("recent-channels.json"),
        serde_json::to_string_pretty(&list).unwrap_or_default(),
    );
}

pub fn format_friendly_tiktok_error(
    raw_err: &str,
    clean_user: &str,
    sign_key: &str,
) -> (String, bool, String) {
    let masked = if !sign_key.is_empty() {
        raw_err.replace(sign_key, "[key]")
    } else {
        raw_err.to_string()
    };
    let lower = masked.to_ascii_lowercase();

    if lower.contains("status 401") || lower.contains("anonymous access is not available") {
        return (
            "Mạng hiện tại (đang bật VPN / WARP 1.1.1.1 hoặc VPS) bị chặn kết nối ẩn danh (Mã 401). Hãy tắt 1.1.1.1 / VPN hoặc dán EulerStream API Key miễn phí vào ô \"🔑 Khóa Vượt 429/VPN\"!"
                .to_string(),
            true,
            "vpn_401".to_string(),
        );
    }
    if (lower.contains("status 403")
        || lower.contains("invalid api key")
        || lower.contains("unauthorized"))
        && !sign_key.is_empty()
    {
        return (
            "Mã EulerStream API Key đang gắn không hợp lệ hoặc đã hết hạn (Mã 403). Vui lòng xóa khóa cũ hoặc dán mã mới."
                .to_string(),
            true,
            "invalid_key".to_string(),
        );
    }
    if lower.contains("429")
        || lower.contains("too many connections")
        || lower.contains("rate_limit")
        || lower.contains("rate limit")
    {
        let msg = if !sign_key.is_empty() {
            format!(
                "Khóa EulerStream hiện tại đã chạm giới hạn kết nối mới trong giờ cho @{} (Mã 429). Vui lòng đợi ít phút hoặc đổi khóa mới.",
                clean_user
            )
        } else {
            format!(
                "Máy chủ ký miễn phí đang giới hạn số lần bấm kết nối mới trong giờ cho kênh @{} (Mã 429). Xử lý ngay trong 20 giây: tạo mã EulerStream API Key miễn phí 0đ dán vào ô \"🔑 Khóa Vượt 429/VPN\" bên dưới!",
                clean_user
            )
        };
        return (msg, true, "rate_limit".to_string());
    }
    if lower.contains("offline")
        || lower.contains("not live")
        || lower.contains("chưa bật phát live")
        || lower.contains("không tìm thấy tài khoản")
    {
        return (masked, true, "offline".to_string());
    }

    let clean_line: String = masked
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(240)
        .collect();
    (
        if clean_line.is_empty() {
            format!("Không thể kết nối tới phòng LIVE @{}.", clean_user)
        } else {
            clean_line
        },
        false,
        "other".to_string(),
    )
}

/// Layer 1 Anti-429: 28-Param Direct TikTok Room Resolver & Offline Pre-Check.
/// Rejects offline/non-existent channels immediately with ZERO EulerStream quota burned!
pub async fn precheck_and_resolve_tiktok_room_id(clean_user: &str) -> Result<String, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(4))
        .build()
        .map_err(|e| e.to_string())?;

    let browser_ver = DEFAULT_UA.trim_start_matches("Mozilla/");
    let params = [
        ("aid", "1988"),
        ("app_language", "vi-VN"),
        ("app_name", "tiktok_web"),
        ("browser_language", "vi"),
        ("browser_name", "Mozilla"),
        ("browser_online", "true"),
        ("browser_platform", "Win32"),
        ("browser_version", browser_ver),
        ("cookie_enabled", "true"),
        ("device_platform", "web_pc"),
        ("focus_state", "true"),
        ("from_page", "user"),
        ("history_len", "4"),
        ("is_fullscreen", "false"),
        ("is_page_visible", "true"),
        ("os", "windows"),
        ("priority_region", "VN"),
        ("referer", "https://www.tiktok.com/"),
        ("region", "VN"),
        ("screen_height", "1080"),
        ("screen_width", "1920"),
        ("sourceType", "54"),
        ("tz_name", "Asia/Saigon"),
        ("uniqueId", clean_user),
        ("webcast_language", "vi-VN"),
    ];

    let resp = match client
        .get("https://www.tiktok.com/api-live/user/room/")
        .query(&params)
        .header("User-Agent", DEFAULT_UA)
        .header("Accept", "application/json")
        .header(
            "Referer",
            format!("https://www.tiktok.com/@{}/live", clean_user),
        )
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => r,
        _ => return Ok(String::new()),
    };

    let json: serde_json::Value = match resp.json().await {
        Ok(j) => j,
        Err(_) => return Ok(String::new()),
    };

    let sc = json
        .get("statusCode")
        .or_else(|| json.get("status_code"))
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    if sc == 10221 {
        return Err(format!(
            "Không tìm thấy tài khoản TikTok @{}. Vui lòng kiểm tra lại đúng ID kênh!",
            clean_user
        ));
    }

    let user_status = json
        .pointer("/data/user/status")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let room_status = json
        .pointer("/data/liveRoom/status")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    if user_status == 4 || room_status == 4 {
        return Err(format!(
            "Kênh @{} hiện chưa bật phát LIVE trên TikTok. Hãy lên sóng LIVE trước rồi bấm Kết nối!",
            clean_user
        ));
    }

    let room_id = json
        .pointer("/data/user/roomId")
        .or_else(|| json.pointer("/data/liveRoom/roomId"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();

    if !room_id.is_empty() && room_id.chars().all(|c| c.is_ascii_digit()) {
        Ok(room_id)
    } else {
        Ok(String::new())
    }
}

fn parse_euler_set_cookie_header(raw_cookie_header: &str) -> String {
    let mut cookies: HashMap<String, String> = HashMap::new();
    cookies.insert("tt-target-idc".to_string(), "useast1a".to_string());

    for segment in raw_cookie_header.split(',') {
        let first_pair = segment.split(';').next().unwrap_or("").trim();
        if let Some(eq_idx) = first_pair.find('=') {
            let k = first_pair[..eq_idx].trim();
            let v = first_pair[eq_idx + 1..].trim();
            if !k.is_empty()
                && !v.is_empty()
                && !k.eq_ignore_ascii_case("expires")
                && !k.eq_ignore_ascii_case("path")
                && !k.eq_ignore_ascii_case("domain")
            {
                cookies.insert(k.to_string(), v.to_string());
            }
        }
    }

    cookies
        .into_iter()
        .map(|(k, v)| format!("{}={}", k, v))
        .collect::<Vec<_>>()
        .join("; ")
}

async fn fetch_signed_websocket_from_euler(
    room_id: Option<&str>,
    unique_id: Option<&str>,
    sign_key: &str,
) -> Result<(ProtoMessageFetchResult, String, String), String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;

    let mut req = client
        .get("https://tiktok.eulerstream.com/webcast/fetch")
        .header("User-Agent", "tiktok-live-connector/2.1.0 win32");

    if !sign_key.is_empty() {
        req = req
            .header("x-api-key", sign_key)
            .query(&[("apiKey", sign_key)]);
    }

    let mut q: Vec<(&str, &str)> = vec![
        ("client", "ttlive-node"),
        ("user_agent", DEFAULT_UA),
        ("client_enter", "true"),
        ("platform", "web"),
    ];
    if let Some(rid) = room_id.filter(|s| !s.is_empty()) {
        q.push(("room_id", rid));
    } else if let Some(uid) = unique_id.filter(|s| !s.is_empty()) {
        q.push(("unique_id", uid));
    } else {
        return Err("Thiếu roomId hoặc uniqueId để kết nối phòng LIVE.".to_string());
    }

    let resp = req
        .query(&q)
        .send()
        .await
        .map_err(|e| format!("Không thể kết nối máy chủ ký Webcast: {}", e))?;

    let status = resp.status().as_u16();
    let headers = resp.headers().clone();
    let body = resp
        .bytes()
        .await
        .map_err(|e| format!("Lỗi đọc phản hồi Webcast: {}", e))?;

    if status == 429 {
        let txt = String::from_utf8_lossy(&body);
        return Err(format!("status 429 Too many connections: {}", txt));
    }
    if status != 200 {
        let txt = String::from_utf8_lossy(&body);
        return Err(format!("status {} {}", status, txt));
    }

    let raw_set_cookie = headers
        .get("x-set-tt-cookie")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if raw_set_cookie.is_empty() {
        return Err("Không nhận được phiên cookie từ máy chủ ký Webcast.".to_string());
    }

    let resolved_room_id = headers
        .get("x-room-id")
        .and_then(|v| v.to_str().ok())
        .or(room_id)
        .unwrap_or("")
        .to_string();

    let cookie_str = parse_euler_set_cookie_header(raw_set_cookie);
    let fetch_res = ProtoMessageFetchResult::decode(body.as_ref())
        .map_err(|e| format!("Lỗi giải mã ProtoMessageFetchResult: {}", e))?;

    if fetch_res.ws_url.is_empty() || fetch_res.cursor.is_empty() {
        return Err("Phòng LIVE chưa sẵn sàng hoặc đã tắt sóng (offline).".to_string());
    }

    Ok((fetch_res, cookie_str, resolved_room_id))
}

pub struct TikTokWebcastManager {
    pub stats: Arc<Mutex<LiveStats>>,
    pub sse_tx: broadcast::Sender<SseFrame>,
    cancel_tx: Mutex<Option<watch::Sender<bool>>>,
    last_manual_connect_ms: Mutex<i64>,
}

impl TikTokWebcastManager {
    pub fn new(sse_tx: broadcast::Sender<SseFrame>) -> Arc<Self> {
        Arc::new(Self {
            stats: Arc::new(Mutex::new(LiveStats::default())),
            sse_tx,
            cancel_tx: Mutex::new(None),
            last_manual_connect_ms: Mutex::new(0),
        })
    }

    pub async fn emit_stats(&self) {
        let st = self.stats.lock().await.clone();
        if let Ok(json) = serde_json::to_string(&st) {
            let _ = self.sse_tx.send(SseFrame {
                event: "stats".to_string(),
                data_json: json,
            });
        }
    }

    pub fn emit_event<T: Serialize>(&self, event: &str, payload: &T) {
        if let Ok(json) = serde_json::to_string(payload) {
            let _ = self.sse_tx.send(SseFrame {
                event: event.to_string(),
                data_json: json,
            });
        }
    }

    pub async fn disconnect(&self) {
        if let Some(tx) = self.cancel_tx.lock().await.take() {
            let _ = tx.send(true);
        }
        let prev_user = {
            let mut st = self.stats.lock().await;
            let u = st.username.clone();
            st.is_connected = false;
            st.is_connecting = false;
            u
        };
        self.emit_stats().await;
        if !prev_user.is_empty() {
            tokio::spawn(async move {
                report_live_session_to_crm("offline", &prev_user, "", 0, &[]).await;
            });
        }
    }

    pub async fn connect_room(self: &Arc<Self>, raw_username: &str) -> Result<(), String> {
        let clean_user = raw_username
            .trim()
            .trim_start_matches('@')
            .split(['/', '?', '#', ' '])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if clean_user.is_empty() {
            return Err("Vui lòng nhập @username kênh TikTok đang LIVE.".to_string());
        }

        // Layer 2 Anti-429: 4-Second Manual Connect Cooldown
        {
            let st = self.stats.lock().await;
            if st.is_connecting {
                return Err("Đang xử lý kết nối phòng LIVE, vui lòng chờ vài giây...".to_string());
            }
            let now = wall_now_ms();
            let mut last = self.last_manual_connect_ms.lock().await;
            if now - *last < CONNECT_COOLDOWN_MS {
                let wait_sec = ((CONNECT_COOLDOWN_MS - (now - *last) + 999) / 1000).max(1);
                return Err(format!(
                    "Vui lòng đợi {} giây trước khi bấm Kết nối lại để tránh bị giới hạn lượt (429).",
                    wait_sec
                ));
            }
            *last = now;
        }

        // Cancel any previous socket cleanly
        if let Some(tx) = self.cancel_tx.lock().await.take() {
            let _ = tx.send(true);
        }

        let sign_key = load_euler_sign_key();
        {
            let mut st = self.stats.lock().await;
            st.is_connecting = true;
            st.is_connected = false;
            st.username = clean_user.clone();
            st.has_sign_api_key = !sign_key.is_empty();
            st.error = None;
            st.error_code = None;
        }
        self.emit_stats().await;

        // Layer 1 Anti-429: Direct 28-Param Pre-Check & RoomId Resolver
        let pre_room_id = match precheck_and_resolve_tiktok_room_id(&clean_user).await {
            Ok(rid) => rid,
            Err(e) => {
                let (msg, _, code) = format_friendly_tiktok_error(&e, &clean_user, &sign_key);
                let mut st = self.stats.lock().await;
                st.is_connecting = false;
                st.is_connected = false;
                st.error = Some(msg.clone());
                st.error_code = Some(code);
                drop(st);
                self.emit_stats().await;
                return Err(msg);
            }
        };

        let (cancel_tx, cancel_rx) = watch::channel(false);
        *self.cancel_tx.lock().await = Some(cancel_tx);

        let mgr = Arc::clone(self);
        tokio::spawn(async move {
            mgr.run_connection_supervisor(clean_user, pre_room_id, cancel_rx)
                .await;
        });

        Ok(())
    }

    async fn run_connection_supervisor(
        self: Arc<Self>,
        clean_user: String,
        initial_room_id: String,
        mut cancel_rx: watch::Receiver<bool>,
    ) {
        let mut attempt: u32 = 0;
        let mut current_room_id = initial_room_id;

        loop {
            if *cancel_rx.borrow() {
                break;
            }
            let sign_key = load_euler_sign_key();
            if current_room_id.is_empty() {
                if let Ok(rid) = precheck_and_resolve_tiktok_room_id(&clean_user).await {
                    current_room_id = rid;
                }
            }

            let fetch_outcome = fetch_signed_websocket_from_euler(
                if current_room_id.is_empty() {
                    None
                } else {
                    Some(current_room_id.as_str())
                },
                if current_room_id.is_empty() {
                    Some(clean_user.as_str())
                } else {
                    None
                },
                &sign_key,
            )
            .await;

            let (fetch_res, cookie_header, resolved_rid) = match fetch_outcome {
                Ok(t) => t,
                Err(raw_err) => {
                    let (msg, fatal, code) =
                        format_friendly_tiktok_error(&raw_err, &clean_user, &sign_key);
                    {
                        let mut st = self.stats.lock().await;
                        st.is_connecting = false;
                        st.is_connected = false;
                        st.error = Some(msg);
                        st.error_code = Some(code);
                    }
                    self.emit_stats().await;
                    if fatal || *cancel_rx.borrow() {
                        break;
                    }
                    let delay_ms = (5_000f64 * 1.6f64.powi(attempt as i32)).min(60_000.0) as u64;
                    attempt = attempt.saturating_add(1);
                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_millis(delay_ms)) => continue,
                        _ = cancel_rx.changed() => break,
                    }
                }
            };

            if !resolved_rid.is_empty() {
                current_room_id = resolved_rid;
            }

            let stream_ended = self
                .drive_websocket_session(
                    &clean_user,
                    &current_room_id,
                    fetch_res,
                    &cookie_header,
                    &mut cancel_rx,
                )
                .await;

            {
                let mut st = self.stats.lock().await;
                st.is_connected = false;
                st.is_connecting = false;
                if stream_ended {
                    st.error = Some("Phiên LIVE trên TikTok đã kết thúc.".to_string());
                }
            }
            self.emit_stats().await;

            if stream_ended || *cancel_rx.borrow() {
                let u = clean_user.clone();
                tokio::spawn(async move {
                    report_live_session_to_crm("offline", &u, "", 0, &[]).await;
                });
                break;
            }

            attempt = attempt.saturating_add(1);
            let delay_ms = (5_000f64 * 1.6f64.powi(attempt as i32)).min(45_000.0) as u64;
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_millis(delay_ms)) => {},
                _ = cancel_rx.changed() => break,
            }
        }
    }

    async fn drive_websocket_session(
        &self,
        clean_user: &str,
        room_id: &str,
        initial_fetch: ProtoMessageFetchResult,
        cookie_header: &str,
        cancel_rx: &mut watch::Receiver<bool>,
    ) -> bool {
        let browser_ver = DEFAULT_UA.trim_start_matches("Mozilla/");
        let mut ws_query: Vec<(String, String)> = vec![
            ("version_code".into(), "180800".into()),
            ("aid".into(), "1988".into()),
            ("app_language".into(), "en".into()),
            ("app_name".into(), "tiktok_web".into()),
            ("browser_platform".into(), "Win32".into()),
            ("browser_language".into(), "en-DE".into()),
            ("browser_name".into(), "Mozilla".into()),
            ("browser_version".into(), browser_ver.into()),
            ("browser_online".into(), "true".into()),
            ("cookie_enabled".into(), "true".into()),
            ("tz_name".into(), "Europe/Berlin".into()),
            ("device_platform".into(), "web".into()),
            ("identity".into(), "audience".into()),
            ("live_id".into(), "12".into()),
            ("webcast_language".into(), "en".into()),
            ("ws_direct".into(), "0".into()),
            ("sup_ws_ds_opt".into(), "1".into()),
            ("update_version_code".into(), "2.0.0".into()),
            ("did_rule".into(), "3".into()),
            ("screen_height".into(), "1080".into()),
            ("screen_width".into(), "1920".into()),
            ("heartbeat_duration".into(), "0".into()),
            ("resp_content_type".into(), "protobuf".into()),
            ("history_comment_count".into(), "6".into()),
            ("client_enter".into(), "1".into()),
            ("last_rtt".into(), "135".into()),
            ("compress".into(), "gzip".into()),
            ("room_id".into(), room_id.into()),
            ("internal_ext".into(), initial_fetch.internal_ext.clone()),
            ("cursor".into(), initial_fetch.cursor.clone()),
        ];

        for (k, v) in &initial_fetch.ws_params {
            if !v.is_empty() {
                if let Some(existing) = ws_query.iter_mut().find(|(ek, _)| ek == k) {
                    existing.1 = v.clone();
                } else {
                    ws_query.push((k.clone(), v.clone()));
                }
            }
        }

        let encoded_qs = ws_query
            .iter()
            .map(|(k, v)| format!("{}={}", urlencoding::encode(k), urlencoding::encode(v)))
            .collect::<Vec<_>>()
            .join("&");
        let sep = if initial_fetch.ws_url.contains('?') {
            "&"
        } else {
            "?"
        };
        let full_ws_url = format!(
            "{}{}{}&&version_code=270000",
            initial_fetch.ws_url, sep, encoded_qs
        )
        .replace("&&", "&");

        let mut request = match full_ws_url.into_client_request() {
            Ok(r) => r,
            Err(_) => return false,
        };
        if let Ok(hv) = HeaderValue::from_str(DEFAULT_UA) {
            request.headers_mut().insert("User-Agent", hv);
        }
        if let Ok(hv) = HeaderValue::from_str("https://www.tiktok.com") {
            request.headers_mut().insert("Origin", hv);
        }
        if let Ok(hv) = HeaderValue::from_str(cookie_header) {
            request.headers_mut().insert("Cookie", hv);
        }

        let (ws_stream, _) = match tokio_tungstenite::connect_async(request).await {
            Ok(pair) => pair,
            Err(_) => return false,
        };
        let (mut ws_write, mut ws_read) = ws_stream.split();

        let room_id_i64: i64 = room_id.parse().unwrap_or(0);
        let room_id_u64: u64 = room_id.parse().unwrap_or(0);

        // Send `im_enter_room` immediately upon opening WebSocket
        let enter_msg = WebcastImEnterRoomMessage {
            room_id: room_id_i64,
            room_tag: String::new(),
            live_region: String::new(),
            live_id: 12,
            identity: "audience".to_string(),
            cursor: String::new(),
            account_type: 0,
            enter_unique_id: 0,
            filter_welcome_msg: "0".to_string(),
            is_anchor_continue_keep_msg: false,
        };
        let mut enter_payload = Vec::new();
        let _ = enter_msg.encode(&mut enter_payload);
        let enter_frame = WebcastPushFrame {
            seq_id: 0,
            log_id: 0,
            service: 0,
            method: 0,
            headers: vec![],
            payload_encoding: "pb".to_string(),
            payload_type: "im_enter_room".to_string(),
            payload: enter_payload,
        };
        let mut enter_wire = Vec::new();
        let _ = enter_frame.encode(&mut enter_wire);
        let _ = ws_write.send(WsMessage::Binary(enter_wire.into())).await;

        // Mark connected & persist verified channel to BirkenShared
        {
            let mut st = self.stats.lock().await;
            st.is_connected = true;
            st.is_connecting = false;
            st.username = clean_user.to_string();
            st.room_id = room_id.to_string();
            st.error = None;
            st.error_code = None;
        }
        save_verified_recent_channel(clean_user);
        let recents = load_recent_channels();
        self.emit_stats().await;
        self.emit_event("recentChannels", &recents);

        let u_crm = clean_user.to_string();
        let r_crm = room_id.to_string();
        let rec_crm = recents.clone();
        tokio::spawn(async move {
            report_live_session_to_crm("connected", &u_crm, &r_crm, 0, &rec_crm).await;
        });

        let mut hb_interval = tokio::time::interval(Duration::from_secs(10));
        let mut seq_id: u64 = 1;
        let mut gift_streaks: HashMap<String, i32> = HashMap::new();
        let mut celebrated_followers: HashSet<String> = HashSet::new();
        let mut stream_ended = false;

        loop {
            tokio::select! {
                _ = cancel_rx.changed() => {
                    let _ = ws_write.close().await;
                    break;
                }
                _ = hb_interval.tick() => {
                    let hb = HeartbeatMessage {
                        room_id: room_id_u64,
                        send_packet_seq_id: seq_id,
                    };
                    seq_id = seq_id.saturating_add(1);
                    let mut hb_bytes = Vec::new();
                    let _ = hb.encode(&mut hb_bytes);
                    let frame = WebcastPushFrame {
                        seq_id: 0,
                        log_id: 0,
                        service: 0,
                        method: 0,
                        headers: vec![],
                        payload_encoding: "pb".to_string(),
                        payload_type: "hb".to_string(),
                        payload: hb_bytes,
                    };
                    let mut wire = Vec::new();
                    let _ = frame.encode(&mut wire);
                    if ws_write.send(WsMessage::Binary(wire.into())).await.is_err() {
                        break;
                    }
                }
                incoming = ws_read.next() => {
                    let Some(Ok(msg)) = incoming else { break; };
                    if let WsMessage::Binary(bin) = msg {
                        if let Ok(push_frame) = WebcastPushFrame::decode(bin.as_ref()) {
                            if push_frame.payload_encoding == "pb" && !push_frame.payload.is_empty() {
                                let raw_payload = if push_frame.payload.len() > 3
                                    && push_frame.payload[0] == 0x1f
                                    && push_frame.payload[1] == 0x8b
                                    && push_frame.payload[2] == 0x08
                                {
                                    let mut decoder = GzDecoder::new(push_frame.payload.as_slice());
                                    let mut out = Vec::new();
                                    if decoder.read_to_end(&mut out).is_ok() {
                                        out
                                    } else {
                                        continue;
                                    }
                                } else {
                                    push_frame.payload
                                };

                                if let Ok(fetch_batch) = ProtoMessageFetchResult::decode(raw_payload.as_slice()) {
                                    if fetch_batch.needs_ack && push_frame.log_id != 0 {
                                        let ack_frame = WebcastPushFrame {
                                            seq_id: 0,
                                            log_id: push_frame.log_id,
                                            service: 0,
                                            method: 0,
                                            headers: vec![],
                                            payload_encoding: "pb".to_string(),
                                            payload_type: "ack".to_string(),
                                            payload: fetch_batch.internal_ext.clone().into_bytes(),
                                        };
                                        let mut ack_wire = Vec::new();
                                        let _ = ack_frame.encode(&mut ack_wire);
                                        let _ = ws_write.send(WsMessage::Binary(ack_wire.into())).await;
                                    }

                                    for item in fetch_batch.messages {
                                        if self.dispatch_proto_message(
                                            &item,
                                            &mut gift_streaks,
                                            &mut celebrated_followers,
                                        ).await {
                                            stream_ended = true;
                                            break;
                                        }
                                    }
                                    if stream_ended {
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        stream_ended
    }

    /// Returns `true` if `WebcastControlMessage` signaled stream end (`action == 3`).
    async fn dispatch_proto_message(
        &self,
        item: &BaseProtoMessage,
        gift_streaks: &mut HashMap<String, i32>,
        celebrated_followers: &mut HashSet<String>,
    ) -> bool {
        let now = wall_now_ms();
        match item.method.as_str() {
            "WebcastControlMessage" => {
                if let Ok(ctrl) = WebcastControlMessage::decode(item.payload.as_slice()) {
                    if ctrl.action == 3 {
                        return true;
                    }
                }
            }
            "WebcastRoomUserSeqMessage" => {
                if let Ok(seq) = WebcastRoomUserSeqMessage::decode(item.payload.as_slice()) {
                    let vc = if seq.total > 0 {
                        seq.total
                    } else {
                        seq.total_user
                    };
                    if vc >= 0 {
                        self.stats.lock().await.viewer_count = vc;
                        self.emit_stats().await;
                    }
                }
            }
            "WebcastChatMessage" => {
                if let Ok(chat) = WebcastChatMessage::decode(item.payload.as_slice()) {
                    let text = chat.content.trim();
                    if !text.is_empty() {
                        let (uid, nick, avatar) = extract_user_identity(chat.user.as_ref());
                        let comment: String = text.chars().take(120).collect();
                        {
                            let mut st = self.stats.lock().await;
                            st.total_chats += 1;
                        }
                        self.emit_event(
                            "chat",
                            &serde_json::json!({
                                "id": format!("chat_{}_{}", now, item.msg_id),
                                "userId": uid,
                                "nickname": nick,
                                "avatar": avatar,
                                "comment": comment,
                                "ts": now,
                            }),
                        );
                    }
                }
            }
            "WebcastBarrageMessage" => {
                if let Ok(bar) = WebcastBarrageMessage::decode(item.payload.as_slice()) {
                    let text = bar
                        .content
                        .as_ref()
                        .map(|t| t.default_pattern.trim())
                        .unwrap_or("");
                    if !text.is_empty() {
                        let comment: String = text.chars().take(120).collect();
                        self.emit_event(
                            "chat",
                            &serde_json::json!({
                                "id": format!("bar_{}_{}", now, item.msg_id),
                                "userId": format!("vip_{}", item.msg_id),
                                "nickname": "VIP Barrage",
                                "avatar": "",
                                "comment": comment,
                                "ts": now,
                            }),
                        );
                    }
                }
            }
            "WebcastLikeMessage" => {
                if let Ok(like) = WebcastLikeMessage::decode(item.payload.as_slice()) {
                    let (uid, nick, avatar) = extract_user_identity(like.user.as_ref());
                    let delta = like.count.clamp(1, 50) as i64;
                    let total_likes = {
                        let mut st = self.stats.lock().await;
                        st.total_likes = st.total_likes.max(like.total).max(st.total_likes + delta);
                        st.total_likes
                    };
                    self.emit_event(
                        "like",
                        &serde_json::json!({
                            "userId": uid,
                            "nickname": nick,
                            "avatar": avatar,
                            "likeCount": delta,
                            "totalLikes": total_likes,
                            "kind": "like",
                            "ts": now,
                        }),
                    );
                }
            }
            "WebcastSocialMessage" => {
                if let Ok(soc) = WebcastSocialMessage::decode(item.payload.as_slice()) {
                    let key = soc
                        .common
                        .as_ref()
                        .and_then(|c| c.display_text.as_ref())
                        .map(|t| t.key.to_ascii_lowercase())
                        .unwrap_or_default();
                    let (uid, nick, avatar) = extract_user_identity(soc.user.as_ref());
                    if soc.action == 1 || key.contains("follow") {
                        if !celebrated_followers.contains(&uid) {
                            celebrated_followers.insert(uid.clone());
                            self.emit_event(
                                "follow",
                                &serde_json::json!({
                                    "userId": uid,
                                    "nickname": nick,
                                    "avatar": avatar,
                                    "kind": "follow",
                                    "ts": now,
                                }),
                            );
                        }
                    } else if soc.action == 3 || key.contains("share") {
                        self.emit_event(
                            "share",
                            &serde_json::json!({
                                "userId": uid,
                                "nickname": nick,
                                "avatar": avatar,
                                "kind": "share",
                                "ts": now,
                            }),
                        );
                    }
                }
            }
            "WebcastMemberMessage" => {
                if let Ok(mem) = WebcastMemberMessage::decode(item.payload.as_slice()) {
                    let (uid, nick, avatar) = extract_user_identity(mem.user.as_ref());
                    self.emit_event(
                        "member",
                        &serde_json::json!({
                            "userId": uid,
                            "nickname": nick,
                            "avatar": avatar,
                            "ts": now,
                        }),
                    );
                }
            }
            "WebcastGiftMessage" => {
                if let Ok(gm) = WebcastGiftMessage::decode(item.payload.as_slice()) {
                    let (uid, nick, avatar) = extract_user_identity(gm.user.as_ref());
                    let gift_id = if gm.gift_id != 0 {
                        gm.gift_id
                    } else {
                        gm.gift.as_ref().map(|g| g.id).unwrap_or(0)
                    };
                    let gift_name = gm
                        .gift
                        .as_ref()
                        .map(|g| g.name.clone())
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| format!("Gift #{}", gift_id));
                    let unit_coins = gm
                        .gift
                        .as_ref()
                        .map(|g| g.diamond_count.max(1))
                        .unwrap_or(1);
                    let is_streakable = gm
                        .gift
                        .as_ref()
                        .map(|g| g.gift_type == 1 || g.combo)
                        .unwrap_or(false);
                    let repeat_count = gm.repeat_count.max(gm.combo_count).max(1);
                    let repeat_end = gm.repeat_end != 0;

                    let streak_key = format!("{}:{}:{}", uid, gift_id, gm.group_id);
                    let delta_repeat = if is_streakable {
                        let prev = *gift_streaks.get(&streak_key).unwrap_or(&0);
                        let d = if repeat_count > prev {
                            gift_streaks.insert(streak_key.clone(), repeat_count);
                            repeat_count - prev
                        } else {
                            0
                        };
                        if repeat_end {
                            gift_streaks.remove(&streak_key);
                        }
                        d
                    } else {
                        repeat_count
                    };

                    if delta_repeat > 0 {
                        let total_coins = (unit_coins as i64) * (delta_repeat as i64);
                        {
                            let mut st = self.stats.lock().await;
                            st.total_gifts += total_coins;
                        }
                        let raw_icon = gm
                            .gift
                            .as_ref()
                            .and_then(|g| g.icon.as_ref().or(g.image.as_ref()))
                            .and_then(|img| img.url_list.first())
                            .cloned()
                            .unwrap_or_default();
                        let gift_icon = proxy_tiktok_cdn_url(&raw_icon);

                        self.emit_event(
                            "gift",
                            &serde_json::json!({
                                "id": format!("gift_{}_{}", now, item.msg_id),
                                "userId": uid,
                                "nickname": nick,
                                "avatar": avatar,
                                "giftId": gift_id,
                                "giftName": gift_name,
                                "giftIcon": gift_icon,
                                "unitCoins": unit_coins,
                                "repeatCount": delta_repeat,
                                "totalCoins": total_coins,
                                "ts": now,
                            }),
                        );
                    }
                }
            }
            _ => {}
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adaptive_user_extractor_never_merges_distinct_viewers() {
        let (u1, _, _) = extract_user_identity(None);
        let (u2, _, _) = extract_user_identity(None);
        assert_ne!(u1, u2);
        assert_ne!(u1, "viewer");
    }

    #[test]
    fn friendly_429_error_is_100_percent_vietnamese_and_masks_key() {
        let (msg, fatal, code) = format_friendly_tiktok_error(
            "status 429 rate_limit_account_hour secret_euler_123",
            "onghungyeukoi",
            "secret_euler_123",
        );
        assert!(fatal);
        assert_eq!(code, "rate_limit");
        assert!(!msg.contains("secret_euler_123"));
        assert!(msg.contains("Mã 429"));
    }
}
