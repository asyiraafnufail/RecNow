pub mod commands;
pub mod config;
pub mod logging;
pub mod recorder;
pub mod state;
#[cfg(windows)]
pub mod win;

use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Manager, WindowEvent};

use crate::config::effective_output_dir;
use crate::state::AppState;

fn setup_tray(app: &tauri::App) -> tauri::Result<()> {
    let show_item = MenuItemBuilder::with_id("show", "Show / Hide RecNow").build(app)?;
    let rec_item = MenuItemBuilder::with_id("record", "Start / Stop Recording").build(app)?;
    let pause_item = MenuItemBuilder::with_id("pause", "Pause / Resume").build(app)?;
    let folder_item = MenuItemBuilder::with_id("folder", "Open Output Folder").build(app)?;
    let quit_item = MenuItemBuilder::with_id("quit", "Quit").build(app)?;

    let menu = MenuBuilder::new(app)
        .items(&[&show_item, &rec_item, &pause_item, &folder_item, &quit_item])
        .build()?;

    let mut builder = TrayIconBuilder::with_id("recnow-tray")
        .tooltip("RecNow")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => {
                if let Some(w) = app.get_webview_window("main") {
                    if w.is_visible().unwrap_or(false) {
                        let _ = w.hide();
                    } else {
                        let _ = w.show();
                        let _ = w.unminimize();
                        let _ = w.set_focus();
                    }
                }
            }
            "record" => {
                let _ = recorder::toggle_record(app);
            }
            "pause" => {
                let _ = recorder::toggle_pause(app);
            }
            "folder" => {
                let cfg = app
                    .state::<AppState>()
                    .config
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone();
                let dir = effective_output_dir(&cfg);
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::process::Command::new("explorer").arg(&dir).spawn();
            }
            "quit" => {
                let state = app.state::<AppState>();
                state.stop_preview();
                state.stop_idle_audio();
                let _ = recorder::stop_recording(app);
                app.exit(0);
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
                let app = tray.app_handle();
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.show();
                    let _ = w.unminimize();
                    let _ = w.set_focus();
                }
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    let _ = builder.build(app)?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    logging::init_logging();

    tauri::Builder::default()
        .manage(AppState::new())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(|app| {
            recorder::apply_window_native_styles(app.handle());
            let _ = setup_tray(app);
            let cfg = app
                .state::<AppState>()
                .config
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            recorder::register_hotkeys(app.handle(), &cfg);
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    let state = window.state::<AppState>();
                    let close_to_tray = state
                        .config
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .close_to_tray;
                    if state.is_busy() || close_to_tray {
                        api.prevent_close();
                        let _ = window.hide();
                    } else {
                        state.stop_preview();
                        state.stop_idle_audio();
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_sources,
            commands::get_config,
            commands::save_config,
            commands::get_status,
            commands::start_preview,
            commands::stop_preview,
            commands::start_audio_monitor,
            commands::stop_audio_monitor,
            commands::get_audio_levels,
            commands::open_region_selector,
            commands::confirm_region,
            commands::cancel_region,
            commands::start_recording,
            commands::stop_recording,
            commands::toggle_pause,
            commands::cancel_countdown,
            commands::reset_finished,
            commands::open_output_folder,
            commands::open_log_folder,
            commands::play_file,
            commands::reveal_file,
            commands::delete_file,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
