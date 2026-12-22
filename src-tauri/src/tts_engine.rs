//! Dual-Tier Unified TTS Engine (`tts_engine.rs`)
//! - Tier 1 (Zero-Download Instant Out-of-the-Box): Native Rust Microsoft Edge Neural TTS (`vi-VN-HoaiMyNeural` / `vi-VN-NamMinhNeural`)
//!   <-> Google Translate TTS (`client=gtx` / `client=tw-ob`) mutual fallback + SSD Persistent Disk Cache (`0ms` replay).
//! - Tier 2 (48 kHz Offline Studio + Cloned Streamer Voice): Routes `vieneu:<voiceId>` to `VieNeu-TTS-Rust`,
//!   falling back automatically to Tier 1 Cloud TTS if the offline pack is not installed yet so LIVE streams never go silent!

use crate::config::app_data_dir;
use crate::vieneu_manager::synthesize_vieneu_speech;
use futures_util::{SinkExt, StreamExt};
use sha1::{Digest as Sha1Digest, Sha1};
use sha2::Sha256;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::protocol::Message as WsMessage;

const EDGE_TRUSTED_CLIENT_TOKEN: &str = "6A5AA1D4EAFF4E9FB37E23D68491D6F4";
const EDGE_CHROMIUM_FULL_VER: &str = "130.0.2849.68";
const EDGE_WIN_EPOCH_SEC: u64 = 11_644_473_600;

fn tts_cache_dir() -> PathBuf {
    let dir = app_data_dir().join("data").join("tts-disk-cache");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn cache_key_sha1(prefix: &str, voice: &str, speed: f32, emotion: &str, text: &str) -> String {
    let mut h = Sha1::new();
    h.update(format!("{}|{}|{:.2}|{}|{}", prefix, voice, speed, emotion, text).as_bytes());
    hex::encode(h.finalize())
}

fn generate_sec_ms_gec() -> String {
    let unix_sec = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or(Duration::ZERO)
        .as_secs();
    let mut ticks = unix_sec + EDGE_WIN_EPOCH_SEC;
    ticks -= ticks % 300;
    let ticks_100ns = (ticks as u128) * 10_000_000;
    let str_to_hash = format!("{}{}", ticks_100ns, EDGE_TRUSTED_CLIENT_TOKEN);
    let mut hasher = Sha256::new();
    sha2::Digest::update(&mut hasher, str_to_hash.as_bytes());
    hex::encode_upper(sha2::Digest::finalize(hasher))
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

async fn synthesize_edge_neural_mp3(text: &str, voice_short: &str, speed: f32) -> Result<Vec<u8>, String> {
    let voice_name = match voice_short {
        "edge-namminh" | "namminh" | "male" => "vi-VN-NamMinhNeural",
        _ => "vi-VN-HoaiMyNeural",
    };
    let rate_pct = ((speed.clamp(0.7, 1.45) - 1.0) * 100.0).round() as i32;
    let rate_str = if rate_pct >= 0 {
        format!("+{}%", rate_pct)
    } else {
        format!("{}%", rate_pct)
    };

    let req_id = hex::encode(rand::random::<[u8; 16]>());
    let sec_gec = generate_sec_ms_gec();
    let url = format!(
        "wss://speech.platform.bing.com/consumer/speech/synthesize/readaloud/edge/v1?TrustedClientToken={}&Sec-MS-GEC={}&Sec-MS-GEC-Version=1-{}&ConnectionId={}",
        EDGE_TRUSTED_CLIENT_TOKEN, sec_gec, EDGE_CHROMIUM_FULL_VER, req_id
    );

    let mut req = url.into_client_request().map_err(|e| e.to_string())?;
    let ua = format!(
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Safari/537.36 Edg/{}",
        EDGE_CHROMIUM_FULL_VER
    );
    req.headers_mut()
        .insert("User-Agent", HeaderValue::from_str(&ua).unwrap());
    req.headers_mut().insert(
        "Origin",
        HeaderValue::from_static("chrome-extension://jdiccldimpdaibmpdkjnbmckianbfold"),
    );

    let connect_fut = tokio_tungstenite::connect_async(req);
    let (ws_stream, _) = tokio::time::timeout(Duration::from_millis(3200), connect_fut)
        .await
        .map_err(|_| "Edge TTS connect timeout".to_string())?
        .map_err(|e| e.to_string())?;

    let (mut write, mut read) = ws_stream.split();

    let config_msg = "Content-Type:application/json; charset=utf-8\r\nPath:speech.config\r\n\r\n{\"context\":{\"synthesis\":{\"audio\":{\"metadataoptions\":{\"sentenceBoundaryEnabled\":\"false\",\"wordBoundaryEnabled\":\"false\"},\"outputFormat\":\"audio-24khz-48kbitrate-mono-mp3\"}}}}";
    write
        .send(WsMessage::Text(config_msg.into()))
        .await
        .map_err(|e| e.to_string())?;

    let ssml = format!(
        "<speak version='1.0' xmlns='http://www.w3.org/2001/10/synthesis' xml:lang='vi-VN'><voice name='{}'><prosody pitch='+0Hz' rate='{}' volume='+0%'>{}</prosody></voice></speak>",
        voice_name,
        rate_str,
        xml_escape(text)
    );
    let ssml_frame = format!(
        "X-RequestId:{}\r\nContent-Type:application/ssml+xml\r\nPath:ssml\r\n\r\n{}",
        req_id, ssml
    );
    write
        .send(WsMessage::Text(ssml_frame.into()))
        .await
        .map_err(|e| e.to_string())?;

    let mut mp3_bytes = Vec::with_capacity(16_384);
    let read_loop = async {
        while let Some(Ok(msg)) = read.next().await {
            match msg {
                WsMessage::Binary(bin) => {
                    if bin.len() > 2 {
                        let header_len = u16::from_be_bytes([bin[0], bin[1]]) as usize;
                        let audio_start = 2 + header_len;
                        if audio_start < bin.len() {
                            mp3_bytes.extend_from_slice(&bin[audio_start..]);
                        }
                    }
                }
                WsMessage::Text(txt) => {
                    if txt.contains("Path:turn.end") {
                        break;
                    }
                }
                WsMessage::Close(_) => break,
                _ => {}
            }
        }
    };

    let _ = tokio::time::timeout(Duration::from_millis(4500), read_loop).await;
    if mp3_bytes.len() < 256 {
        return Err("Edge TTS trả dữ liệu rỗng".to_string());
    }
    Ok(mp3_bytes)
}

async fn synthesize_google_fallback_mp3(text: &str) -> Result<Vec<u8>, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_millis(3800))
        .build()
        .map_err(|e| e.to_string())?;

    let endpoints = [
        (
            "https://translate.googleapis.com/translate_tts",
            "gtx",
        ),
        (
            "https://translate.google.com/translate_tts",
            "tw-ob",
        ),
    ];

    for (base, client_id) in endpoints {
        if let Ok(resp) = client
            .get(base)
            .query(&[
                ("ie", "UTF-8"),
                ("tl", "vi"),
                ("client", client_id),
                ("q", text),
            ])
            .header(
                "User-Agent",
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36",
            )
            .send()
            .await
        {
            if !resp.status().is_success() {
                continue;
            }
            if let Ok(bytes) = resp.bytes().await {
                if bytes.len() > 256
                    && !bytes.starts_with(b"<html")
                    && !bytes.starts_with(b"<!DOC")
                    && !bytes.starts_with(b"<HTML")
                {
                    return Ok(bytes.to_vec());
                }
            }
        }
    }
    Err("Không thể tải âm thanh Cloud TTS từ Edge và Google.".to_string())
}

/// Unified Speech Synthesis Entry Point:
/// Returns `(audio_bytes, content_type_mime, engine_used)`.
pub async fn synthesize_unified_tts(
    raw_text: &str,
    voice: &str,
    speed: f32,
    emotion: &str,
) -> Result<(Vec<u8>, &'static str, &'static str), String> {
    let clean_text: String = raw_text
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(260)
        .collect();
    if clean_text.is_empty() {
        return Err("Nội dung câu thoại trống.".to_string());
    }

    let cache_dir = tts_cache_dir();

    // 1. Tier 2: Local 48 kHz `VieNeu-TTS-Rust` (`voice` == `vieneu:<id>`)
    if let Some(vieneu_voice_id) = voice.strip_prefix("vieneu:") {
        let key = cache_key_sha1("vieneu48k", vieneu_voice_id, speed, emotion, &clean_text);
        let wav_cache = cache_dir.join(format!("{}.wav", key));
        if let Ok(cached) = fs::read(&wav_cache) {
            if cached.len() > 128 {
                return Ok((cached, "audio/wav", "vieneu-disk-cache"));
            }
        }
        if let Ok(wav_bytes) =
            synthesize_vieneu_speech(vieneu_voice_id, &clean_text, speed, Some(emotion)).await
        {
            let _ = fs::write(&wav_cache, &wav_bytes);
            return Ok((wav_bytes, "audio/wav", "vieneu-rust-48khz"));
        }
        // Seamless broadcast-safe fallback to Cloud Neural TTS if VieNeu pack isn't downloaded yet!
    }

    // 2. Tier 1: Cloud Neural Edge <-> Google Mutual Fallback + Persistent SSD Cache
    let cloud_voice = if voice.starts_with("vieneu:") || voice.is_empty() {
        "edge-hoaimy"
    } else {
        voice
    };
    let key = cache_key_sha1("cloud", cloud_voice, speed, "", &clean_text);
    let mp3_cache = cache_dir.join(format!("{}.mp3", key));
    if let Ok(cached) = fs::read(&mp3_cache) {
        if cached.len() > 256 {
            return Ok((cached, "audio/mpeg", "cloud-disk-cache"));
        }
    }

    let (mp3_bytes, engine_tag) = if cloud_voice.starts_with("google") {
        match synthesize_google_fallback_mp3(&clean_text).await {
            Ok(b) => (b, "google-tts"),
            Err(_) => (
                synthesize_edge_neural_mp3(&clean_text, "edge-hoaimy", speed).await?,
                "edge-neural-fallback",
            ),
        }
    } else {
        match synthesize_edge_neural_mp3(&clean_text, cloud_voice, speed).await {
            Ok(b) => (b, "edge-neural"),
            Err(_) => (
                synthesize_google_fallback_mp3(&clean_text).await?,
                "google-tts-fallback",
            ),
        }
    };

    let _ = fs::write(&mp3_cache, &mp3_bytes);
    Ok((mp3_bytes, "audio/mpeg", engine_tag))
}
