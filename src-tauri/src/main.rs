#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod license_v2;
mod server;
mod tiktok_proto;
mod tiktok_webcast;
mod tts_engine;
mod vieneu_manager;

use crate::config::engine_config;
use crate::server::{start_embedded_axum_server, AppServerState};
use std::sync::Arc;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};

const TRAY_ICON_PNG: &[u8] = include_bytes!("../icons/32x32.png");

fn resolve_target_port() -> u16 {
    std::env::var("PORT")
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or_else(|| engine_config().default_port)
}

fn main() {
    // Prevent WebView2 background window freeze (`0x8007139F`) & enable seamless WebAudio playback
    std::env::set_var(
        "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
        "--disable-features=CalculateNativeWinOcclusion --autoplay-policy=no-user-gesture-required",
    );

    let is_headless = std::env::args().any(|a| a == "--headless-server");
    let port = resolve_target_port();

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("Failed to initialize Tokio runtime");

    if is_headless {
        rt.block_on(async move {
            match start_embedded_axum_server(port).await {
                Ok((_state, addr)) => {
                    println!(
                        "[BIRKEN-RUST-ENGINE-V2] Headless Axum server listening at http://{} (Stage: http://lvh.me:{}/?view=stage)",
                        addr,
                        addr.port()
                    );
                    let _ = tokio::signal::ctrl_c().await;
                }
                Err(e) => {
                    eprintln!("[BIRKEN-RUST-ENGINE-V2] Startup error: {}", e);
                    std::process::exit(1);
                }
            }
        });
        return;
    }

    // Bind embedded Axum server BEFORE Tauri window opens so `http://127.0.0.1:<PORT>` is ready at t = 0ms
    let (server_state, bound_addr): (Arc<AppServerState>, _) = match rt.block_on(start_embedded_axum_server(port)) {
        Ok(res) => res,
        Err(_port_busy) => {
            // Port is already bound by an active instance — open/focus via browser fallback or let single-instance focus window
            let _ = open::that(format!("http://127.0.0.1:{}", port));
            return;
        }
    };

    let actual_port = bound_addr.port();
    let cfg = engine_config();
    let app_title = format!(
        "{} v{} — Tauri v2 + VieNeu 48kHz (Port {})",
        cfg.app_name, cfg.version, actual_port
    );
    let state_for_close = Arc::clone(&server_state);

    // Keep Tokio runtime alive for the entire Tauri lifecycle
    let _rt_guard = rt.enter();

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.show();
                let _ = win.unminimize();
                let _ = win.set_focus();
            }
        }))
        .setup(move |app| {
            let dashboard_url: url::Url = format!("http://127.0.0.1:{}", actual_port)
                .parse()
                .expect("Valid loopback URL");

            let win = WebviewWindowBuilder::new(app, "main", WebviewUrl::External(dashboard_url))
                .title(&app_title)
                .inner_size(1380.0, 860.0)
                .min_inner_size(1040.0, 680.0)
                .center()
                .build()?;

            // Intercept window [X] close while broadcasting LIVE or serving OBS Stage -> minimize to System Tray!
            let win_clone = win.clone();
            let close_state = Arc::clone(&state_for_close);
            win.on_window_event(move |event| {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    let st = close_state.webcast.stats.blocking_lock();
                    let keep_alive_in_tray = st.is_connected || st.is_connecting || st.active_stages > 0;
                    drop(st);
                    if keep_alive_in_tray {
                        api.prevent_close();
                        let _ = win_clone.hide();
                    }
                }
            });

            // Build Native System Tray Guardian
            let show_item = MenuItem::with_id(
                app,
                "show_admin",
                "🎛️ Mở Bàn Điều Khiển Admin",
                true,
                None::<&str>,
            )?;
            let stage_item = MenuItem::with_id(
                app,
                "open_stage",
                format!("🎬 Mở Sân Khấu 9:16 (lvh.me:{})", actual_port),
                true,
                None::<&str>,
            )?;
            let guide_item = MenuItem::with_id(
                app,
                "open_guide",
                "📖 Hướng Dẫn Sử Dụng A–Z",
                true,
                None::<&str>,
            )?;
            let quit_item = MenuItem::with_id(
                app,
                "quit_app",
                "🛑 Thoát Hẳn & Tắt Máy Chủ",
                true,
                None::<&str>,
            )?;

            let tray_menu = Menu::with_items(
                app,
                &[&show_item, &stage_item, &guide_item, &quit_item],
            )?;

            let tray_icon = Image::from_bytes(TRAY_ICON_PNG)?;
            TrayIconBuilder::new()
                .icon(tray_icon)
                .tooltip(&app_title)
                .menu(&tray_menu)
                .on_menu_event(move |app_handle, event| match event.id.as_ref() {
                    "show_admin" => {
                        if let Some(w) = app_handle.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.unminimize();
                            let _ = w.set_focus();
                        }
                    }
                    "open_stage" => {
                        let _ = open::that(format!("http://lvh.me:{}/?view=stage", actual_port));
                    }
                    "open_guide" => {
                        let _ = open::that(format!("http://127.0.0.1:{}/huong-dan", actual_port));
                    }
                    "quit_app" => {
                        app_handle.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        if let Some(w) = tray.app_handle().get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.unminimize();
                            let _ = w.set_focus();
                        }
                    }
                })
                .build(app)?;

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("Error while running Birken Rust LIVE Engine V2");
}
