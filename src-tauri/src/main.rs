#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod notify;
mod sleep_guard;
mod state;
mod worker;

use std::sync::atomic::Ordering;

use tauri::{Manager, RunEvent, WindowEvent};

use crate::state::{AppState, data_dir, lock};

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let dir = data_dir(&app.path().home_dir()?);
            std::fs::create_dir_all(&dir)?;
            let (state, warning) = AppState::load(dir);
            app.manage(state);

            notify::ensure_permission(app.handle());
            if let Some(msg) = warning {
                eprintln!("backup-manager: warning: {msg}");
                notify::show(app.handle(), "Backup Manager settings reset", &msg);
            }

            tauri::async_runtime::spawn(worker::run(app.handle().clone()));
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                // Closing hides the window; the app keeps running in the Dock.
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_config,
            commands::get_templates,
            commands::get_queue,
            commands::inspect_destination,
            commands::save_project,
            commands::remove_project,
            commands::set_active,
            commands::run_now,
            commands::cancel_run,
            commands::preview,
            commands::get_history,
            commands::save_settings,
            commands::open_in_finder,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Backup Manager")
        .run(|app, event| match event {
            RunEvent::Reopen { .. } => {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.show();
                    let _ = w.set_focus();
                }
            }
            RunEvent::ExitRequested { api, .. } => {
                let Some(state) = app.try_state::<AppState>() else {
                    return;
                };
                // Same lock the worker holds when finishing a run, so a run cannot
                // finish unnoticed between this check and setting `quitting`.
                let q = lock(&state.queue);
                if q.running().is_some() {
                    api.prevent_exit();
                    state.quitting.store(true, Ordering::SeqCst);
                    if let Some(flag) = lock(&state.cancel).as_ref() {
                        flag.store(true, Ordering::SeqCst);
                    }
                }
            }
            _ => {}
        });
}
