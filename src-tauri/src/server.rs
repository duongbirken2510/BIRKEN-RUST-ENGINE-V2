//! Embedded Rust `Axum` Loopback Server (`127.0.0.1:<PORT>`).
//! - Serves `http://lvh.me:<PORT>/?view=stage` (`1080x1920` 60 FPS OBS / TikTok LIVE Studio Browser Source)
//!   and `http://127.0.0.1:<PORT>` (`100vh` Admin Cockpit) directly from RAM via `rust-embed`.
//! - Enforces Loopback-only binding, `Host`/`Origin` CSRF guard, Strict CSP, `MAX_SSE_CLIENTS = 24`,
//!   Dual-View `0% GPU` Eco Saver & 3-Layer Audio Handover, Immortal Avatar Disk Cache, and HTTP `409` Live Broadcast Lock.

use crate::config::{app_data_dir, engine_config};
use crate::license_v2::*;
use crate::tiktok_webcast::*;
use crate::tts_engine::synthesize_unified_tts;
use crate::vieneu_manager::*;
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Multipart, Path as AxumPath, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, Request, StatusCode};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use rust_embed::RustEmbed;
use serde::{Deserialize, Serialize};
use sha1::{Digest as Sha1Digest, Sha1};
use std::collections::HashMap;
use std::convert::Infallible;
use std::fs;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::{broadcast, Mutex};
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt as _;

pub const MAX_SSE_CLIENTS: usize = 24;

const STRICT_CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob: https://qr.sepay.vn https://api.vietqr.io; media-src 'self' data: blob:; connect-src 'self'; frame-src 'self' http://lvh.me:* http://127.0.0.1:* http://localhost:*; object-src 'none'; base-uri 'self'";

#[derive(RustEmbed)]
#[folder = "../dist"]
struct EmbeddedDist;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameSettings {
    pub stage_title: String,
    pub stage_subtitle: String,
    pub theme_id: String,
    pub gift_bar_mode: String, // "off" | "auto6s" | "cycle" | "on"
    pub heart_boost_target: u32,
    pub follow_spawn_enabled: bool,
    pub mascot_enabled: bool,
}

impl Default for GameSettings {
    fn default() -> Self {
        Self {
            stage_title: "ĐẤU TRƯỜNG TƯƠNG TÁC 3D".to_string(),
            stage_subtitle: "Thả Tim • Bình Luận • Follow Lên Sân Khấu!".to_string(),
            theme_id: "cyber_arena".to_string(),
            gift_bar_mode: "auto6s".to_string(),
            heart_boost_target: 100,
            follow_spawn_enabled: true,
            mascot_enabled: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioSettings {
    pub master_muted: bool,
    pub admin_preview_audio: bool,
    pub tts_enabled: bool,
    pub sfx_enabled: bool,
    pub bgm_enabled: bool,
    pub tts_voice: String,   // e.g. "edge-hoaimy", "edge-namminh", "google-vi", "vieneu:Binh", "vieneu:host_..."
    pub tts_emotion: String, // "auto", "expressive", "vui", "gap_gap", "ke_chuyen"
    pub tts_speed: f32,
    pub tts_volume: f32,
    pub sfx_volume: f32,
    pub bgm_volume: f32,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            master_muted: false,
            admin_preview_audio: false,
            tts_enabled: true,
            sfx_enabled: true,
            bgm_enabled: true,
            tts_voice: "edge-hoaimy".to_string(),
            tts_emotion: "auto".to_string(),
            tts_speed: 1.05,
            tts_volume: 0.95,
            sfx_volume: 0.75,
            bgm_volume: 0.25,
        }
    }
}

pub struct AppServerState {
    pub port: u16,
    pub sse_tx: Arc<broadcast::Sender<SseFrame>>,
    pub webcast: Arc<TikTokWebcastManager>,
    pub settings: Mutex<GameSettings>,
    pub audio: Mutex<AudioSettings>,
    pub active_sse_total: AtomicUsize,
    pub stage_clients: Mutex<Vec<(u64, String)>>,
    pub client_seq: AtomicU64,
}

fn load_json_or_default<T: for<'de> Deserialize<'de> + Default>(subpath: &str) -> T {
    let p = app_data_dir().join("data").join(subpath);
    fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_json_atomic<T: Serialize>(subpath: &str, data: &T) {
    let dir = app_data_dir().join("data");
    let _ = fs::create_dir_all(&dir);
    let target = dir.join(subpath);
    let tmp = dir.join(format!("{}.tmp", subpath));
    if let Ok(json) = serde_json::to_string_pretty(data) {
        if fs::write(&tmp, json).is_ok() {
            let _ = fs::rename(&tmp, &target);
        }
    }
}

impl AppServerState {
    pub fn new(port: u16) -> Arc<Self> {
        let (tx, _) = broadcast::channel::<SseFrame>(256);
        let sse_tx = Arc::new(tx.clone());
        let webcast = TikTokWebcastManager::new(tx);

        Arc::new(Self {
            port,
            sse_tx,
            webcast,
            settings: Mutex::new(load_json_or_default("settings.json")),
            audio: Mutex::new(load_json_or_default("audio.json")),
            active_sse_total: AtomicUsize::new(0),
            stage_clients: Mutex::new(Vec::new()),
            client_seq: AtomicU64::new(1),
        })
    }

    pub async fn sync_stage_ownership(&self) {
        let stages = self.stage_clients.lock().await;
        let mut unique_stage_ids: Vec<String> = Vec::new();
        for (_, sid) in stages.iter() {
            if !unique_stage_ids.contains(sid) {
                unique_stage_ids.push(sid.clone());
            }
        }
        drop(stages);

        let active_count = unique_stage_ids.len();
        let owner_stage_id = unique_stage_ids.first().cloned().unwrap_or_default();

        {
            let mut st = self.webcast.stats.lock().await;
            st.active_stages = active_count;
            st.eco_gpu_saver = active_count > 0;
        }
        self.webcast.emit_stats().await;
        self.webcast.emit_event(
            "speaker",
            &serde_json::json!({
                "ownerStageId": owner_stage_id,
                "activeStages": active_count,
            }),
        );
    }

    pub async fn is_broadcast_live_locked(&self) -> bool {
        let st = self.webcast.stats.lock().await;
        st.is_connected || st.is_connecting
    }
}

fn is_allowed_loopback_host(host_raw: &str) -> bool {
    let host_only = host_raw
        .split(':')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    host_only == "localhost"
        || host_only == "127.0.0.1"
        || host_only == "lvh.me"
        || host_only.ends_with(".lvh.me")
}

/// Gate 6.1: Loopback Host/Origin CSRF Middleware + Security Headers
async fn loopback_security_middleware(req: Request<Body>, next: Next) -> Response {
    if let Some(host_val) = req.headers().get(header::HOST).and_then(|v| v.to_str().ok()) {
        if !is_allowed_loopback_host(host_val) {
            return (
                StatusCode::FORBIDDEN,
                "Forbidden Host (Loopback Only Guard)",
            )
                .into_response();
        }
    }

    let method = req.method().clone();
    if matches!(method, Method::POST | Method::PUT | Method::DELETE | Method::PATCH) {
        if let Some(origin) = req
            .headers()
            .get(header::ORIGIN)
            .and_then(|v| v.to_str().ok())
        {
            let origin_ok = if origin == "tauri://localhost" || origin == "http://tauri.localhost" {
                true
            } else if let Ok(parsed) = url::Url::parse(origin) {
                parsed
                    .host_str()
                    .map(is_allowed_loopback_host)
                    .unwrap_or(false)
            } else {
                false
            };
            if !origin_ok {
                return (
                    StatusCode::FORBIDDEN,
                    Json(serde_json::json!({
                        "ok": false,
                        "error": "CSRF Origin Blocked: Chỉ cho phép gọi API từ Bàn điều khiển nội bộ."
                    })),
                )
                    .into_response();
            }
        }
    }

    let mut res = next.run(req).await;
    let headers = res.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    res
}

pub fn build_router(state: Arc<AppServerState>) -> Router {
    Router::new()
        .route("/api/health", get(api_health))
        .route("/api/state", get(api_initial_state))
        .route("/api/events", get(api_sse_events))
        .route("/api/settings", post(api_save_settings))
        .route("/api/audio", post(api_save_audio))
        .route("/api/avatar-proxy", get(api_avatar_proxy))
        .route("/api/live/connect", post(api_live_connect))
        .route("/api/live/disconnect", post(api_live_disconnect))
        .route("/api/tiktok/sign-key", post(api_save_sign_key))
        .route("/api/sim/event", post(api_sim_event))
        .route("/api/tts", get(api_tts_synthesize))
        .route("/api/tts/vieneu/status", get(api_vieneu_status))
        .route("/api/tts/vieneu/install", post(api_vieneu_install))
        .route(
            "/api/tts/vieneu/clone",
            post(api_vieneu_clone).layer(DefaultBodyLimit::max(12 * 1024 * 1024)),
        )
        .route("/api/tts/vieneu/voices/:id", delete(api_vieneu_delete_voice))
        .route("/api/license/status", get(api_license_status))
        .route("/api/license/trial", post(api_license_trial))
        .route("/api/license/activate-key", post(api_license_activate_key))
        .route("/api/license/check-sepay", post(api_license_check_sepay))
        .route("/api/license/validate-ref", get(api_license_validate_ref))
        .route("/api/update/check", get(api_update_check))
        .route("/huong-dan", get(page_user_guide))
        .fallback(serve_embedded_frontend)
        .layer(middleware::from_fn(loopback_security_middleware))
        .with_state(state)
}

pub async fn start_embedded_axum_server(
    port: u16,
) -> Result<(Arc<AppServerState>, SocketAddr), String> {
    let bind_addr = SocketAddr::from(([127, 0, 0, 1], port));
    let listener = TcpListener::bind(bind_addr)
        .await
        .map_err(|e| format!("Cổng {} đang bận hoặc không thể khởi tạo: {}", port, e))?;
    let local_addr = listener.local_addr().unwrap_or(bind_addr);

    let state = AppServerState::new(local_addr.port());
    let router = build_router(Arc::clone(&state));

    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });

    Ok((state, local_addr))
}

async fn api_health(State(state): State<Arc<AppServerState>>) -> Json<serde_json::Value> {
    let cfg = engine_config();
    Json(serde_json::json!({
        "ok": true,
        "rustNative": true,
        "appCode": cfg.app_code,
        "appName": cfg.app_name,
        "version": cfg.version,
        "edition": cfg.edition,
        "port": state.port,
    }))
}

async fn api_initial_state(State(state): State<Arc<AppServerState>>) -> Json<serde_json::Value> {
    let cfg = engine_config();
    let settings = state.settings.lock().await.clone();
    let audio = state.audio.lock().await.clone();
    let stats = state.webcast.stats.lock().await.clone();
    let license = get_license_status("", "");
    let vieneu = get_vieneu_status().await;
    let recent_channels = load_recent_channels();

    Json(serde_json::json!({
        "ok": true,
        "port": state.port,
        "stageUrl": format!("http://lvh.me:{}/?view=stage", state.port),
        "config": cfg,
        "settings": settings,
        "audio": audio,
        "stats": stats,
        "license": license,
        "vieneu": vieneu,
        "recentChannels": recent_channels,
    }))
}

struct SseDropGuard {
    state: Arc<AppServerState>,
    client_id: u64,
    is_stage: bool,
}

impl Drop for SseDropGuard {
    fn drop(&mut self) {
        self.state.active_sse_total.fetch_sub(1, Ordering::Relaxed);
        if self.is_stage {
            let st = Arc::clone(&self.state);
            let cid = self.client_id;
            tokio::spawn(async move {
                st.stage_clients.lock().await.retain(|(id, _)| *id != cid);
                st.sync_stage_ownership().await;
            });
        }
    }
}

async fn api_sse_events(
    State(state): State<Arc<AppServerState>>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let cur = state.active_sse_total.load(Ordering::Relaxed);
    if cur >= MAX_SSE_CLIENTS {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            "Đã vượt ngưỡng 24 kết nối SSE đồng thời.",
        )
            .into_response();
    }
    state.active_sse_total.fetch_add(1, Ordering::Relaxed);

    let cid = state.client_seq.fetch_add(1, Ordering::Relaxed);
    let stage_id = q
        .get("stage")
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let is_stage = !stage_id.is_empty();

    if is_stage {
        state
            .stage_clients
            .lock()
            .await
            .push((cid, stage_id.clone()));
        state.sync_stage_ownership().await;
    }

    let rx = state.sse_tx.subscribe();
    let guard = SseDropGuard {
        state: Arc::clone(&state),
        client_id: cid,
        is_stage,
    };

    let settings_json = serde_json::to_string(&*state.settings.lock().await).unwrap_or_default();
    let audio_json = serde_json::to_string(&*state.audio.lock().await).unwrap_or_default();
    let stats_json = serde_json::to_string(&*state.webcast.stats.lock().await).unwrap_or_default();
    let lic_json = serde_json::to_string(&get_license_status("", "")).unwrap_or_default();

    let initial_events = vec![
        Ok::<Event, Infallible>(Event::default().event("settings").data(settings_json)),
        Ok(Event::default().event("audio").data(audio_json)),
        Ok(Event::default().event("stats").data(stats_json)),
        Ok(Event::default().event("license").data(lic_json)),
    ];

    let live_stream = BroadcastStream::new(rx).filter_map(move |msg_res| {
        let _keep_alive = &guard;
        match msg_res {
            Ok(frame) => Some(Ok::<Event, Infallible>(
                Event::default().event(frame.event).data(frame.data_json),
            )),
            Err(_) => None,
        }
    });

    let combined = tokio_stream::iter(initial_events).chain(live_stream);
    Sse::new(combined)
        .keep_alive(
            KeepAlive::new()
                .interval(Duration::from_secs(18))
                .text("ping"),
        )
        .into_response()
}

async fn api_save_settings(
    State(state): State<Arc<AppServerState>>,
    Json(next_settings): Json<GameSettings>,
) -> Json<serde_json::Value> {
    save_json_atomic("settings.json", &next_settings);
    *state.settings.lock().await = next_settings.clone();
    state.webcast.emit_event("settings", &next_settings);
    Json(serde_json::json!({ "ok": true, "settings": next_settings }))
}

async fn api_save_audio(
    State(state): State<Arc<AppServerState>>,
    Json(next_audio): Json<AudioSettings>,
) -> Json<serde_json::Value> {
    save_json_atomic("audio.json", &next_audio);
    *state.audio.lock().await = next_audio.clone();
    state.webcast.emit_event("audio", &next_audio);
    Json(serde_json::json!({ "ok": true, "audio": next_audio }))
}

/// Gate 6.2: Hi-Res Immortal Persistent Avatar Disk Cache (`<= 2.5 MB`, HTTPS TikTok CDN Whitelist, rejects `.heic`)
async fn api_avatar_proxy(Query(q): Query<HashMap<String, String>>) -> Response {
    let Some(raw_url) = q.get("url").map(|s| s.trim()).filter(|s| !s.is_empty()) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let Ok(parsed) = url::Url::parse(raw_url) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if parsed.scheme() != "https" {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(host) = parsed.host_str() else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !is_allowed_tiktok_avatar_host(host) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if parsed.path().to_ascii_lowercase().ends_with(".heic") {
        return StatusCode::UNSUPPORTED_MEDIA_TYPE.into_response();
    }

    let mut sha = Sha1::new();
    sha.update(parsed.path().as_bytes());
    let key = hex::encode(sha.finalize());

    let dir = app_data_dir().join("data").join("avatar-cache");
    let _ = fs::create_dir_all(&dir);
    let img_path = dir.join(format!("{}.img", key));
    let mime_path = dir.join(format!("{}.mime", key));

    if let Ok(cached) = fs::read(&img_path) {
        let mime = fs::read_to_string(&mime_path)
            .unwrap_or_else(|_| "image/jpeg".to_string())
            .trim()
            .to_string();
        return (
            [
                (header::CONTENT_TYPE, mime),
                (
                    header::CACHE_CONTROL,
                    "public, max-age=604800".to_string(),
                ),
            ],
            cached,
        )
            .into_response();
    }

    let Ok(client) = reqwest::Client::builder()
        .timeout(Duration::from_secs(4))
        .build()
    else {
        return StatusCode::BAD_GATEWAY.into_response();
    };
    let Ok(resp) = client
        .get(raw_url)
        .header("User-Agent", "Mozilla/5.0")
        .send()
        .await
    else {
        return StatusCode::BAD_GATEWAY.into_response();
    };
    if !resp.status().is_success() {
        return StatusCode::BAD_GATEWAY.into_response();
    }
    let mime = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("image/jpeg")
        .to_ascii_lowercase();
    if !mime.starts_with("image/") || mime.contains("heic") {
        return StatusCode::UNSUPPORTED_MEDIA_TYPE.into_response();
    }
    let Ok(bytes) = resp.bytes().await else {
        return StatusCode::BAD_GATEWAY.into_response();
    };
    if bytes.len() < 64 || bytes.len() > 2_500_000 {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    }

    let _ = fs::write(&img_path, &bytes);
    let _ = fs::write(&mime_path, &mime);

    (
        [
            (header::CONTENT_TYPE, mime),
            (
                header::CACHE_CONTROL,
                "public, max-age=604800".to_string(),
            ),
        ],
        bytes.to_vec(),
    )
        .into_response()
}

#[derive(Deserialize)]
struct ConnectBody {
    username: String,
    #[serde(default)]
    allow_dev_preview: bool,
}

async fn api_live_connect(
    State(state): State<Arc<AppServerState>>,
    Json(body): Json<ConnectBody>,
) -> Response {
    let lic = get_license_status("", "");
    let dev_bypass = cfg!(debug_assertions) && body.allow_dev_preview;
    if !lic.activated && !dev_bypass {
        return (
            StatusCode::PAYMENT_REQUIRED,
            Json(serde_json::json!({
                "ok": false,
                "error": "🔒 Vui lòng kích hoạt Dùng Thử 12 Giờ (SĐT Zalo) hoặc mở khóa Bản Quyền Trọn Đời trước khi kết nối phòng TikTok LIVE!",
                "license": lic,
            })),
        )
            .into_response();
    }

    match state.webcast.connect_room(&body.username).await {
        Ok(()) => Json(serde_json::json!({ "ok": true })).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "ok": false, "error": e })),
        )
            .into_response(),
    }
}

async fn api_live_disconnect(State(state): State<Arc<AppServerState>>) -> Json<serde_json::Value> {
    state.webcast.disconnect().await;
    Json(serde_json::json!({ "ok": true }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SignKeyBody {
    sign_api_key: String,
}

async fn api_save_sign_key(
    State(state): State<Arc<AppServerState>>,
    Json(body): Json<SignKeyBody>,
) -> Response {
    if let Err(e) = save_euler_sign_key(&body.sign_api_key) {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "ok": false, "error": e })),
        )
            .into_response();
    }
    let has_key = !body.sign_api_key.trim().is_empty();
    state.webcast.stats.lock().await.has_sign_api_key = has_key;
    state.webcast.emit_stats().await;
    Json(serde_json::json!({
        "ok": true,
        "hasSignApiKey": has_key,
    }))
    .into_response()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SimEventBody {
    kind: String, // "chat" | "follow" | "like" | "gift"
    #[serde(default)]
    nickname: String,
    #[serde(default)]
    comment: String,
    #[serde(default)]
    coins: i64,
    #[serde(default)]
    gift_name: String,
}

/// Gate 6.6: HTTP 409 Live Broadcast Anti-Spoofing Lock
async fn api_sim_event(
    State(state): State<Arc<AppServerState>>,
    Json(body): Json<SimEventBody>,
) -> Response {
    if state.is_broadcast_live_locked().await {
        return (
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "ok": false,
                "error": "🔒 Đang phát sóng TikTok LIVE thật: Mọi nút giả lập thử nghiệm đã tự động khóa chống giả mạo (HTTP 409)!"
            })),
        )
            .into_response();
    }

    let now = wall_now_ms();
    let nick = if body.nickname.trim().is_empty() {
        "Khán Giả Demo".to_string()
    } else {
        sanitize_nickname(&body.nickname)
    };
    let uid = format!("sim_{}", now % 100_000);

    match body.kind.as_str() {
        "follow" => {
            state.webcast.emit_event(
                "follow",
                &serde_json::json!({
                    "userId": uid,
                    "nickname": nick,
                    "avatar": "",
                    "kind": "follow",
                    "ts": now,
                }),
            );
        }
        "like" => {
            let total = {
                let mut st = state.webcast.stats.lock().await;
                st.total_likes += 25;
                st.total_likes
            };
            state.webcast.emit_stats().await;
            state.webcast.emit_event(
                "like",
                &serde_json::json!({
                    "userId": uid,
                    "nickname": nick,
                    "avatar": "",
                    "likeCount": 25,
                    "totalLikes": total,
                    "kind": "like",
                    "ts": now,
                }),
            );
        }
        "gift" => {
            let coins = body.coins.max(1);
            {
                let mut st = state.webcast.stats.lock().await;
                st.total_gifts += coins;
            }
            state.webcast.emit_stats().await;
            state.webcast.emit_event(
                "gift",
                &serde_json::json!({
                    "id": format!("sim_gift_{}", now),
                    "userId": uid,
                    "nickname": nick,
                    "avatar": "",
                    "giftId": coins,
                    "giftName": if body.gift_name.is_empty() { format!("Quà {} Xu", coins) } else { body.gift_name },
                    "giftIcon": "",
                    "unitCoins": coins,
                    "repeatCount": 1,
                    "totalCoins": coins,
                    "ts": now,
                }),
            );
        }
        _ => {
            {
                let mut st = state.webcast.stats.lock().await;
                st.total_chats += 1;
            }
            state.webcast.emit_stats().await;
            state.webcast.emit_event(
                "chat",
                &serde_json::json!({
                    "id": format!("sim_chat_{}", now),
                    "userId": uid,
                    "nickname": nick,
                    "avatar": "",
                    "comment": if body.comment.trim().is_empty() { "Chào MC Rust 48kHz siêu mượt!".to_string() } else { body.comment.trim().chars().take(120).collect() },
                    "ts": now,
                }),
            );
        }
    }

    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn api_tts_synthesize(
    State(state): State<Arc<AppServerState>>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let text = q.get("text").map(|s| s.as_str()).unwrap_or("");
    let saved_audio = state.audio.lock().await.clone();
    let voice = q
        .get("voice")
        .filter(|s| !s.is_empty())
        .map(|s| s.as_str())
        .unwrap_or(&saved_audio.tts_voice);
    let emotion = q
        .get("emotion")
        .filter(|s| !s.is_empty())
        .map(|s| s.as_str())
        .unwrap_or(&saved_audio.tts_emotion);
    let speed: f32 = q
        .get("speed")
        .and_then(|s| s.parse().ok())
        .unwrap_or(saved_audio.tts_speed);

    match synthesize_unified_tts(text, voice, speed, emotion).await {
        Ok((bytes, mime, engine_used)) => (
            [
                (header::CONTENT_TYPE, HeaderValue::from_static(mime)),
                (
                    header::CACHE_CONTROL,
                    HeaderValue::from_static("public, max-age=86400"),
                ),
                (
                    header::HeaderName::from_static("x-tts-engine"),
                    HeaderValue::from_static(engine_used),
                ),
            ],
            bytes,
        )
            .into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(serde_json::json!({ "ok": false, "error": e })),
        )
            .into_response(),
    }
}

async fn api_vieneu_status() -> Json<VieNeuStatus> {
    Json(get_vieneu_status().await)
}

async fn api_vieneu_install(State(state): State<Arc<AppServerState>>) -> Response {
    if state.is_broadcast_live_locked().await {
        return (
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "ok": false,
                "error": "🔒 Đang phát sóng LIVE: Không tải gói dung lượng lớn khi đang lên sóng để bảo vệ băng thông OBS (HTTP 409)!"
            })),
        )
            .into_response();
    }
    match start_one_click_vieneu_install(Arc::clone(&state.sse_tx)).await {
        Ok(()) => Json(serde_json::json!({ "ok": true })).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "ok": false, "error": e })),
        )
            .into_response(),
    }
}

async fn api_vieneu_clone(
    State(state): State<Arc<AppServerState>>,
    mut multipart: Multipart,
) -> Response {
    if state.is_broadcast_live_locked().await {
        return (
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "ok": false,
                "error": "🔒 Vui lòng thực hiện thu âm Nhân Bản Giọng trước hoặc sau phiên phát sóng LIVE (HTTP 409)!"
            })),
        )
            .into_response();
    }

    let mut voice_id = String::new();
    let mut name = String::new();
    let mut transcript = String::new();
    let mut wav_bytes: Vec<u8> = Vec::new();

    while let Ok(Some(field)) = multipart.next_field().await {
        let fname = field.name().unwrap_or("").to_string();
        match fname.as_str() {
            "id" | "voiceId" => {
                voice_id = field.text().await.unwrap_or_default();
            }
            "name" => {
                name = field.text().await.unwrap_or_default();
            }
            "transcript" => {
                transcript = field.text().await.unwrap_or_default();
            }
            "audio" | "file" => {
                if let Ok(b) = field.bytes().await {
                    wav_bytes = b.to_vec();
                }
            }
            _ => {}
        }
    }

    if wav_bytes.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "ok": false,
                "error": "Chưa nhận được file âm thanh mẫu (.wav 48kHz)."
            })),
        )
            .into_response();
    }

    match clone_host_voice_wav(&voice_id, &name, &transcript, wav_bytes).await {
        Ok(res) => {
            // Auto-select the newly cloned voice in AudioSettings!
            {
                let mut aud = state.audio.lock().await;
                aud.tts_voice = format!("vieneu:{}", res.voice_id);
                save_json_atomic("audio.json", &*aud);
                state.webcast.emit_event("audio", &*aud);
            }
            let vieneu = get_vieneu_status().await;
            state.webcast.emit_event("vieneuStatus", &vieneu);
            Json(serde_json::json!({
                "ok": true,
                "result": res,
                "vieneu": vieneu,
            }))
            .into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "ok": false, "error": e })),
        )
            .into_response(),
    }
}

async fn api_vieneu_delete_voice(
    State(state): State<Arc<AppServerState>>,
    AxumPath(id): AxumPath<String>,
) -> Response {
    match delete_cloned_voice(&id).await {
        Ok(()) => {
            let vieneu = get_vieneu_status().await;
            state.webcast.emit_event("vieneuStatus", &vieneu);
            Json(serde_json::json!({ "ok": true, "vieneu": vieneu })).into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "ok": false, "error": e })),
        )
            .into_response(),
    }
}

async fn api_license_status(Query(q): Query<HashMap<String, String>>) -> Json<LicenseStatusPayload> {
    let phone = q.get("phone").map(|s| s.as_str()).unwrap_or("");
    let ref_code = q.get("ref").map(|s| s.as_str()).unwrap_or("");
    Json(get_license_status(phone, ref_code))
}

#[derive(Deserialize)]
struct TrialBody {
    phone: String,
}

async fn api_license_trial(
    State(state): State<Arc<AppServerState>>,
    Json(body): Json<TrialBody>,
) -> Response {
    match activate_free_trial_12h_online(&body.phone).await {
        Ok(status) => {
            state.webcast.emit_event("license", &status);
            Json(serde_json::json!({
                "ok": true,
                "message": "🎉 Đã kích hoạt thành công!",
                "license": status,
            }))
            .into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "ok": false,
                "error": e,
                "license": get_license_status(&body.phone, ""),
            })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManualKeyBody {
    license_key: String,
    #[serde(default)]
    customer_name: String,
    #[serde(default)]
    customer_phone: String,
}

async fn api_license_activate_key(
    State(state): State<Arc<AppServerState>>,
    Json(body): Json<ManualKeyBody>,
) -> Response {
    match activate_with_manual_key2(
        &body.license_key,
        &body.customer_name,
        None,
        &body.customer_phone,
    ) {
        Ok(status) => {
            state.webcast.emit_event("license", &status);
            Json(serde_json::json!({
                "ok": true,
                "message": format!("🎉 Đã mở khóa {}!", status.plan_label),
                "license": status,
            }))
            .into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "ok": false, "error": e })),
        )
            .into_response(),
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct CheckSepayBody {
    #[serde(default)]
    phone: String,
    #[serde(default)]
    ref_code: String,
}

async fn api_license_check_sepay(
    State(state): State<Arc<AppServerState>>,
    Json(body): Json<CheckSepayBody>,
) -> Response {
    match check_sepay_payment_online(&body.phone, &body.ref_code).await {
        Ok((paid, msg, status)) => {
            if paid {
                state.webcast.emit_event("license", &status);
            }
            Json(serde_json::json!({
                "ok": true,
                "paid": paid,
                "message": msg,
                "license": status,
            }))
            .into_response()
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "ok": false, "error": e })),
        )
            .into_response(),
    }
}

async fn api_license_validate_ref(
    Query(q): Query<HashMap<String, String>>,
) -> Json<serde_json::Value> {
    let code = q.get("code").map(|s| s.as_str()).unwrap_or("");
    Json(validate_ctv_referral_code(code).await)
}

async fn api_update_check() -> Json<serde_json::Value> {
    let cfg = engine_config();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(4))
        .build()
        .unwrap_or_default();
    let url =
        "https://raw.githubusercontent.com/duongbirken2510/birken-releases/main/versions.json";

    if let Ok(resp) = client.get(url).send().await {
        if let Ok(json) = resp.json::<serde_json::Value>().await {
            if let Some(app_entry) = json
                .get("apps")
                .and_then(|a| a.get(&cfg.app_code))
                .or_else(|| json.get(&cfg.app_code))
            {
                let latest = app_entry
                    .get("latestVersion")
                    .or_else(|| app_entry.get("version"))
                    .and_then(|v| v.as_str())
                    .unwrap_or(&cfg.version);
                return Json(serde_json::json!({
                    "ok": true,
                    "currentVersion": cfg.version,
                    "latestVersion": latest,
                    "hasUpdate": latest != cfg.version,
                    "release": app_entry,
                }));
            }
        }
    }
    Json(serde_json::json!({
        "ok": true,
        "currentVersion": cfg.version,
        "latestVersion": cfg.version,
        "hasUpdate": false,
    }))
}

async fn page_user_guide(State(state): State<Arc<AppServerState>>) -> Response {
    let cfg = engine_config();
    let html = format!(
        r#"<!doctype html>
<html lang="vi">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>Hướng Dẫn Vận Hành A–Z — {app_name}</title>
  <style>
    body{{margin:0;font-family:'Segoe UI',system-ui,sans-serif;background:#090d16;color:#e2e8f0;line-height:1.7}}
    .bar{{position:sticky;top:0;background:#0f172acc;border-bottom:1px solid #f97316;padding:12px 24px;display:flex;justify-content:space-between;align-items:center}}
    .bar a{{color:#fdba74;text-decoration:none;font-weight:700;padding:6px 14px;border:1px solid #f9731666;border-radius:10px;background:#1e293b}}
    .wrap{{max-width:920px;margin:28px auto 60px;padding:28px 36px;background:#111827;border:1px solid #1f2937;border-radius:18px}}
    h1,h2{{color:#fb923c}}
    code{{background:#030712;color:#fde68a;padding:3px 8px;border-radius:6px;font-family:Consolas,monospace}}
    .step{{background:#1e293b66;border-left:3px solid #f97316;padding:12px 16px;border-radius:8px;margin:14px 0}}
  </style>
</head>
<body>
  <div class="bar">
    <strong>🦀 Cẩm Nang Vận Hành A–Z — {app_name} (v{ver} • Native Rust + VieNeu 48kHz)</strong>
    <a href="/">&larr; Về Bàn Điều Khiển</a>
  </div>
  <div class="wrap">
    <h1>1. Kết nối vào TikTok LIVE Studio / OBS (Khung dọc 9:16 60 FPS)</h1>
    <div class="step">
      Thêm nguồn <strong>Liên kết (Link / Browser Source)</strong> với kích thước <code>1080 x 1920</code> và dán URL:<br/>
      <code>http://lvh.me:{port}/?view=stage</code><br/>
      Ngay khi OBS nhận sân khấu, Bàn điều khiển tự động bật chế độ <strong>0% GPU Eco Saver</strong> và bàn giao toàn bộ âm thanh sang OBS để không dội tiếng kép!
    </div>
    <h2>2. Hệ thống Giọng Đọc AI Kép &amp; Nhân Bản Giọng Chủ Kênh 5 Giây (VieNeu-TTS-Rust 48kHz)</h2>
    <div class="step">
      • <strong>Chế độ Tức Thì (0 MB tải thêm):</strong> Mở lên chạy ngay với giọng <em>Edge Neural Hoài My / Nam Minh</em> &amp; bộ nhớ đệm ổ cứng <code>0ms</code>.<br/>
      • <strong>Gói Offline 48kHz &amp; Nhân Bản Giọng 5s:</strong> Vào tab <strong>🎙️ VieNeu 48kHz &amp; Nhân Bản Giọng</strong> &rarr; bấm 1 nút tải gói dùng chung <code>BirkenShared\VieNeu-Rust</code> (chỉ tải 1 lần duy nhất cho cả 30+ game Birken) &rarr; bấm thu âm 5 giây giọng thật của bạn để AI MC dẫn sóng bằng chính chất giọng chủ kênh!
    </div>
    <h2>3. Chống Lỗi Kết Nối 429 &amp; Ẩn Kín Khay Hệ Thống</h2>
    <div class="step">
      • Tích hợp sẵn bộ lọc 3 tầng chống chạm hạn mức 429 (kiểm tra trạng thái LIVE trực tiếp trước khi xin chữ ký WebSocket).<br/>
      • Khi đang phát LIVE, bấm nút <code>X</code> cửa sổ sẽ tự động thu gọn xuống <strong>Khay Hệ Thống (System Tray)</strong> góc phải màn hình để bảo vệ tuyệt đối luồng OBS!
    </div>
  </div>
</body>
</html>"#,
        app_name = cfg.app_name,
        ver = cfg.version,
        port = state.port
    );

    (
        [(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(STRICT_CSP),
        )],
        Html(html),
    )
        .into_response()
}

async fn serve_embedded_frontend(req: Request<Body>) -> Response {
    let raw_path = req.uri().path().trim_start_matches('/');
    let target = if raw_path.is_empty() || raw_path == "activate" {
        "index.html"
    } else {
        raw_path
    };

    if let Some(asset) = EmbeddedDist::get(target) {
        let mime = mime_for_path(target);
        let mut headers = HeaderMap::new();
        headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
        if target.ends_with(".html") {
            headers.insert(
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static(STRICT_CSP),
            );
            headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        } else if target.starts_with("assets/") {
            headers.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=31536000, immutable"),
            );
        }
        return (headers, asset.data.into_owned()).into_response();
    }

    // Check public assets or SPA index.html fallback
    if !target.contains('.') {
        if let Some(index) = EmbeddedDist::get("index.html") {
            let mut headers = HeaderMap::new();
            headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/html; charset=utf-8"),
            );
            headers.insert(
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static(STRICT_CSP),
            );
            return (headers, index.data.into_owned()).into_response();
        }
    }

    (StatusCode::NOT_FOUND, "404 Not Found").into_response()
}

fn mime_for_path(path: &str) -> &'static str {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".html") {
        "text/html; charset=utf-8"
    } else if lower.ends_with(".js") || lower.ends_with(".mjs") {
        "application/javascript; charset=utf-8"
    } else if lower.ends_with(".css") {
        "text/css; charset=utf-8"
    } else if lower.ends_with(".json") {
        "application/json; charset=utf-8"
    } else if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".svg") {
        "image/svg+xml"
    } else if lower.ends_with(".ico") {
        "image/x-icon"
    } else if lower.ends_with(".mp3") {
        "audio/mpeg"
    } else if lower.ends_with(".wav") {
        "audio/wav"
    } else if lower.ends_with(".woff2") {
        "font/woff2"
    } else {
        "application/octet-stream"
    }
}
