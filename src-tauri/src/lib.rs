//! Quill for Windows: local push-to-talk dictation.

mod app;
mod audio;
pub mod bench;
mod commands;
mod controller;
mod engines;
mod floating;
mod launch;
mod models;
mod overlay;
pub mod paths;
mod platform;
mod recordings;
mod settings_window;
mod shell;
mod sketch;
mod sketch_store;
mod sketch_windows;
mod stores;
mod tray;
mod updates;
mod vad;

use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use tauri::{Manager, RunEvent};
use tauri_plugin_autostart::MacosLauncher;

use app::{Quill, TauriShell};
use controller::Controller;
use engines::EngineHost;
use models::ModelManager;
use stores::Stores;

pub fn run() {
    let args: Vec<String> = std::env::args().collect();
    let first_run = !paths::settings_file().exists();

    tauri::Builder::default()
        // A second launch forwards its args here: a launcher command, or open Settings.
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            match launch::command_from_args(&argv) {
                Some(cmd) => {
                    if let Some(q) = app.try_state::<Arc<Quill>>() {
                        q.controller.command(cmd);
                    }
                }
                None if !launch::is_autostart(&argv) => app::open_settings(app),
                None => {},
            }
        }))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec!["--autostart"])))
        .setup(move |tauri_app| {
            let handle = tauri_app.handle().clone();
            platform::system::raise_priority();
            platform::other_audio::restore_pending();

            let stores = Arc::new(Stores::open());
            let cleanup = Arc::downgrade(&stores);
            std::thread::spawn(move || {
                while let Some(stores) = cleanup.upgrade() {
                    sketch_store::purge(stores.settings.read(|s| s.sketch.retention));
                    drop(stores);
                    std::thread::sleep(Duration::from_secs(5 * 60));
                }
            });
            if first_run {
                // Persist defaults so the file exists from the first launch.
                stores.settings.update(|_| ());
            }
            let notify_handle = handle.clone();
            let models = ModelManager::new(paths::models_dir(), move || app::notify(&notify_handle));
            let threads = platform::system::inference_threads();
            let engines = EngineHost::new(models.clone(), threads);
            log::info!("inference threads: {threads}");

            let settings = stores.settings.get();
            let (hook, hook_error) = match platform::hotkey::HotkeyHook::install(settings.voice_dictation.hotkey) {
                Ok((hook, rx)) => {
                    hook.set_suspended(!settings.enabled);
                    hook.set_sketch_hotkey(app::sketch_hotkey(&settings));
                    hook.set_raw_hotkey(settings.usable_raw_hotkey());
                    app::spawn_hook_consumer(handle.clone(), rx);
                    (Some(hook), None)
                }
                Err(e) => (None, Some(format!("The global shortcut is unavailable: {e}"))),
            };
            platform::clicks::start();

            let preferred_languages = platform::system::preferred_languages();
            let controller = Controller::new(
                stores.clone(),
                engines.clone(),
                models.clone(),
                hook,
                Arc::new(TauriShell { app: handle.clone() }),
                quill_core::text::numbers::default_itn(),
                preferred_languages.clone(),
            );
            let quill = Arc::new(Quill {
                controller: controller.clone(),
                models: models.clone(),
                engines,
                stores: stores.clone(),
                hook,
                hook_error,
                capturing: Mutex::new(None),
                capture_error: Mutex::new(None),
                buttons: Mutex::new(None),
                preferred_languages,
                updates: updates::Updates::default(),
            });
            tauri_app.manage(quill.clone());
            quill.sync_buttons();

            // Warm once right after a download, so any first-run compile
            // happens while the user is still in Settings.
            let warm = controller.clone();
            models.set_on_installed(move |asset| {
                let engine = warm.stores.settings.read(|s| s.voice_dictation.engine);
                if engine.info().assets.contains(&asset) {
                    warm.warm_selected();
                }
            });

            let engines = quill.engines.clone();
            models.set_before_replace(move |asset| engines.release(asset));

            overlay::create(&handle)?;
            tray::create(&handle, &quill)?;

            {
                use tauri_plugin_deep_link::DeepLinkExt;
                if let Err(e) = handle.deep_link().register_all() {
                    log::warn!("could not register quill://: {e}");
                }
            }
            // Refresh stale development or previous-install paths on every release launch.
            app::set_autostart(&handle, settings.launch_at_login);
            spawn_history_purge(quill.clone(), handle.clone());
            // Debug builds never self-update.
            if !cfg!(debug_assertions) {
                updates::spawn_checker(handle.clone());
            }

            if settings.enabled && settings.onboarded {
                controller.warm_selected();
            }
            controller.spawn_model_keeper();

            match launch::command_from_args(&args) {
                Some(cmd) => controller.command(cmd),
                // Until setup is finished, Settings opens even at login. So it
                // does once with news: the updater restarts Quill with the
                // arguments it was started with.
                None if !launch::is_autostart(&args) || !settings.onboarded || settings.has_news(updates::NEWS) => {
                    app::open_settings(&handle)
                }
                None => {}
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_state,
            commands::set_settings,
            commands::download_asset,
            commands::download_engine,
            commands::cancel_download,
            commands::remove_engine,
            commands::load_engine,
            commands::gpu_fallback,
            commands::retry_gpu,
            commands::begin_hotkey_capture,
            commands::cancel_hotkey_capture,
            commands::reset_hotkey,
            commands::sketch_action,
            commands::sketch_state,
            commands::open_microphone_settings,
            commands::get_microphones,
            commands::copy_text,
            commands::redo_history,
            commands::get_history,
            commands::count_expiring_history,
            commands::clear_history,
            commands::get_recording,
            commands::count_recordings,
            commands::get_insights,
            commands::get_known_apps,
            commands::reset_insights,
            commands::parse_vocabulary_list,
            commands::test_vocabulary_entry,
            commands::accept_suggestion,
            commands::dismiss_suggestion,
            commands::forget_corrections,
            commands::hide_overlay,
            commands::animations_enabled,
            commands::pill_style,
            commands::check_for_updates,
            commands::install_update,
            commands::open_releases,
        ])
        .on_window_event(|window, event| {
            // Leaving Settings while capturing a shortcut ends the capture, so
            // keys typed in other apps are never swallowed.
            if window.label() == settings_window::LABEL {
                if matches!(event, tauri::WindowEvent::Destroyed | tauri::WindowEvent::Focused(false)) {
                    if let Some(q) = window.app_handle().try_state::<Arc<Quill>>() {
                        if q.capture_slot().is_some() {
                            app::end_capture(&q);
                            app::notify(window.app_handle());
                        }
                    }
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building Quill")
        .run(|_app, event| match event {
            // Keep running in the tray when the last window closes.
            RunEvent::ExitRequested { api, code: None, .. } => api.prevent_exit(),
            RunEvent::Exit => before_exit(),
            _ => {}
        });
}

pub(crate) fn before_exit() {
    platform::paste::flush_pending_restore();
    platform::other_audio::restore_all();
    platform::mute_key::release();
    engines::gpu::release_on_exit();
}

/// Purge history and its recordings on launch and whenever the next record
/// expires.
fn spawn_history_purge(quill: Arc<Quill>, app: tauri::AppHandle) {
    std::thread::spawn(move || loop {
        if app::purge_history(&quill) {
            app::notify(&app);
        }
        recordings::sweep(&quill.stores);
        let keep = quill.stores.settings.read(|s| s.voice_dictation.history_retention);
        let next = quill.stores.history.read(|h| h.next_expiry(keep));
        let wait = next
            .map(|t| (t - chrono::Utc::now()).to_std().unwrap_or(Duration::ZERO) + Duration::from_secs(1))
            .unwrap_or(Duration::from_secs(3600))
            .min(Duration::from_secs(300));
        std::thread::sleep(wait);
    });
}

#[cfg(test)]
mod preview_contract {
    use std::collections::BTreeSet;

    const PREVIEW: &str = include_str!("../../src/lib/devMock.ts");

    #[test]
    fn frontend_and_preview_cover_registered_commands() {
        let registry = include_str!("lib.rs").split_once("tauri::generate_handler![").unwrap().1;
        let registered: BTreeSet<_> = registry.split_once(']').unwrap().0.split(',')
            .filter_map(|name| name.trim().strip_prefix("commands::")).collect();
        let api = include_str!("../../src/lib/api.ts");
        let calls: BTreeSet<_> = api.split("invoke<").skip(1)
            .map(|call| call.split('"').nth(1).expect("expected a literal command")).collect();
        let mocked: BTreeSet<_> = PREVIEW.split_once("switch (cmd)").unwrap().1.lines()
            .filter_map(|line| line.trim().strip_prefix("case "))
            .map(|case| case.split('"').nth(1).expect("expected a literal case")).collect();
        assert!(!registered.is_empty());
        assert_eq!(registered, calls);
        assert_eq!(calls, mocked);
    }

    #[test]
    fn preview_defaults_match_native_settings_before_demo_overrides() {
        let literal = PREVIEW.split_once("const baseSettings: Settings = ").unwrap().1.split_once(';').unwrap().0;
        let preview: serde_json::Value = serde_json::from_str(literal).unwrap();
        let native = serde_json::to_value(quill_core::settings::Settings::default()).unwrap();
        assert_eq!(preview, native);
    }
}
