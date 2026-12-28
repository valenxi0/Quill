//! Commands the Settings and overlay windows call.

use std::sync::Arc;

use quill_core::engines::{AssetId, EngineId};
use quill_core::history::HistoryEntry;
use quill_core::settings::{CleanupLevel, Hotkey, PillStyle, Settings, ShortcutSlot};
use quill_core::state::Phase;
use quill_core::stats::{Insights, Stats};
use quill_core::text::vocabulary::{apply_by_sound, parse_list_for_app, protect_snippets, EntryKind, Piece, VocabEntry};
use tauri::{AppHandle, State};

use crate::app::{self, notify, Quill, UiState};
use crate::platform::target::{open_apps, KnownApp};

type Q<'a> = State<'a, Arc<Quill>>;

#[tauri::command]
pub fn get_state(q: Q) -> UiState {
    q.ui_state()
}

#[tauri::command]
pub fn set_settings(app: AppHandle, q: Q, settings: Settings) {
    q.apply_settings(&app, settings);
}

#[tauri::command]
pub fn download_asset(app: AppHandle, q: Q, id: AssetId) {
    let models = q.models.clone();
    tauri::async_runtime::spawn(async move {
        models.download(id).await;
        notify(&app);
    });
}

#[tauri::command]
pub fn download_engine(app: AppHandle, q: Q, engine: EngineId) {
    let models = q.models.clone();
    tauri::async_runtime::spawn(async move {
        for id in models.missing(engine) {
            models.clone().download(id).await;
            if !models.is_ready(id) {
                break;
            }
        }
        notify(&app);
    });
}

#[tauri::command]
pub fn cancel_download(q: Q, engine: EngineId) {
    for id in engine.info().assets {
        q.models.cancel(*id);
    }
}

#[tauri::command]
pub fn remove_engine(app: AppHandle, q: Q, engine: EngineId) -> Result<(), String> {
    for id in engine.info().assets {
        q.engines.release(*id);
        q.models.remove(*id).map_err(|e| e.to_string())?;
    }
    notify(&app);
    Ok(())
}

#[tauri::command]
pub fn load_engine(q: Q) {
    q.controller.warm_selected();
}

/// Whether this run of Quill is on the CPU because a GPU start crashed.
#[tauri::command]
pub fn gpu_fallback() -> bool {
    crate::engines::gpu::fallback()
}

/// Forget the GPU crash and restart, so the engines start on the GPU again.
#[tauri::command]
pub fn retry_gpu(app: AppHandle, q: Q) -> Result<(), String> {
    let downloading = quill_core::models::ASSETS.iter().any(|a| q.models.state(a.id).is_busy());
    if q.controller.phase().is_busy() || downloading || q.updates.installing() {
        return Err("Wait for the current dictation, download, or update to finish.".into());
    }
    crate::engines::gpu::retry().map_err(|e| e.to_string())?;
    // Through the event loop, so plugins (single instance) let go before the
    // new process starts.
    app.request_restart();
    Ok(())
}

#[tauri::command]
pub fn begin_hotkey_capture(app: AppHandle, q: Q, slot: ShortcutSlot) {
    *q.capture_error.lock() = None;
    app::begin_capture(&q, slot);
    notify(&app);
}

#[tauri::command]
pub fn cancel_hotkey_capture(app: AppHandle, q: Q) {
    *q.capture_error.lock() = None;
    app::end_capture(&q);
    notify(&app);
}

/// Back to the default shortcut; for the no-cleanup one, none.
#[tauri::command]
pub fn reset_hotkey(app: AppHandle, q: Q, slot: ShortcutSlot) {
    let mut s = q.stores.settings.get();
    match slot {
        ShortcutSlot::Sketch => s.sketch.hotkey = quill_core::settings::SketchSettings::default_hotkey(),
        ShortcutSlot::Raw => s.voice_dictation.raw_hotkey = None,
        ShortcutSlot::Dictate => s.voice_dictation.hotkey = Hotkey::default(),
    }
    q.apply_settings(&app, s);
}

/// The Sketch bar's buttons: "pen", "undo", "cancel", "finish".
#[tauri::command]
pub fn sketch_action(q: Q, action: String) {
    let controller = q.controller.clone();
    // Finishing renders and pastes; never on the window's thread.
    std::thread::spawn(move || controller.sketch_action(&action));
}

/// What a Sketch window shows when it loads mid-Sketch.
#[tauri::command]
pub fn sketch_state(q: Q) -> Option<crate::sketch::SketchView> {
    q.controller.sketch_view()
}

#[tauri::command]
pub fn open_microphone_settings() {
    open_uri("ms-settings:privacy-microphone");
}

/// The Dictation page's microphone list, and which mic a recording would use.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Microphones {
    devices: Vec<quill_core::microphone::InputDevice>,
    /// The mic a recording opens now.
    using: Option<String>,
    /// The saved mic, when it isn't connected.
    missing: Option<String>,
    /// The Bluetooth default Quill skips.
    avoided: Option<String>,
}

/// Takes the choice being shown, so the answer never trails a save.
#[tauri::command(async)]
pub fn get_microphones(input_device: Option<quill_core::settings::SavedDevice>, avoid_bluetooth: bool) -> Microphones {
    let (devices, defaults) = crate::platform::audio_devices::inputs();
    let defaults: Vec<&str> = defaults.iter().map(String::as_str).collect();
    let choice = quill_core::microphone::choose(&devices, &defaults, input_device.as_ref(), avoid_bluetooth);
    Microphones { devices, using: choice.name, missing: choice.missing, avoided: choice.avoided }
}

fn open_uri(uri: &str) {
    let _ = std::process::Command::new("explorer.exe").arg(uri).spawn();
}

#[tauri::command]
pub fn open_releases() {
    open_uri(crate::updates::RELEASES_URL);
}

#[tauri::command]
pub fn copy_text(text: String) -> bool {
    crate::platform::paste::set_clipboard_text(&text)
}

/// A history entry cleaned again.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Redone {
    text: String,
    /// Why cleanup kept some or all of the words as heard.
    cleanup_note: Option<String>,
}

/// Clean a history entry's raw transcript again in another style, and copy
/// the result.
#[tauri::command(async)]
pub fn redo_history(q: Q, id: uuid::Uuid, level: CleanupLevel) -> Result<Redone, String> {
    let entry = q
        .stores
        .history
        .read(|h| h.entries.iter().find(|e| e.id == id).cloned())
        .ok_or("This entry has expired.")?;
    let (text, cleanup_note) = q.controller.redo(&entry.raw, level, &entry.app_exe, entry.context)?;
    if !crate::platform::paste::set_clipboard_text(&text) {
        return Err("The clipboard is busy. Try again.".into());
    }
    Ok(Redone { text, cleanup_note })
}

/// A history entry as Settings lists it.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listed {
    #[serde(flatten)]
    entry: HistoryEntry,
    has_recording: bool,
}

/// The newest records matching `query` (all of them when empty), at most
/// `limit` (20 by default, 200 at most).
#[tauri::command]
pub fn get_history(q: Q, query: Option<String>, limit: Option<usize>) -> Vec<Listed> {
    app::purge_history(&q);
    let found = q.stores.history.read(|h| h.search(query.as_deref().unwrap_or(""), limit.unwrap_or(20)));
    found.into_iter().map(|entry| Listed { has_recording: crate::recordings::exists(entry.id), entry }).collect()
}

/// A history entry's audio, as a WAV file.
#[tauri::command(async)]
pub fn get_recording(id: uuid::Uuid) -> Result<tauri::ipc::Response, String> {
    crate::recordings::for_playback(id).map(tauri::ipc::Response::new).map_err(|_| "This recording is gone.".into())
}

/// How many recordings turning them off would delete.
#[tauri::command]
pub fn count_recordings(q: Q) -> usize {
    q.stores.history.read(|h| h.entries.iter().filter(|e| crate::recordings::exists(e.id)).count())
}

/// How many records keeping them for `keep` would delete now, so the
/// Settings page can ask first.
#[tauri::command]
pub fn count_expiring_history(q: Q, keep: quill_core::history::Retention) -> usize {
    q.stores.history.read(|h| h.expiring(chrono::Utc::now(), keep))
}

#[tauri::command]
pub fn clear_history(app: AppHandle, q: Q) {
    q.stores.history.update(|h| h.clear());
    crate::recordings::sweep(&q.stores);
    notify(&app);
}

/// An icon for an app Quill only knows by file name: from an open window,
/// else from wherever the app is installed.
fn icon_for(exe: &str, open: &[KnownApp]) -> Option<String> {
    open.iter()
        .find(|a| a.exe.eq_ignore_ascii_case(exe))
        .and_then(|a| a.icon.clone())
        .or_else(|| crate::platform::apps::find_exe(exe).and_then(|path| crate::platform::icons::file_icon(&path)))
}

/// Look up the icons that are missing, and keep them in the stats so they
/// are looked up once.
fn fill_icons<'a>(q: &Q, open: &[KnownApp], apps: impl Iterator<Item = (&'a str, &'a mut Option<String>)>) {
    let mut found = Vec::new();
    for (exe, icon) in apps.filter(|(_, icon)| icon.is_none()) {
        *icon = icon_for(exe, open);
        found.extend(icon.clone().map(|i| (exe.to_lowercase(), i)));
    }
    if found.is_empty() {
        return;
    }
    q.stores.stats.update(|s| {
        for month in s.months.values_mut() {
            for (exe, icon) in &found {
                if let Some(app) = month.get_mut(exe) {
                    app.icon = Some(icon.clone());
                }
            }
        }
    });
}

#[tauri::command(async)]
pub fn get_insights(q: Q) -> Insights {
    let mut insights = q.stores.stats.read(|s| s.insights(chrono::Local::now().date_naive()));
    if insights.apps.iter().all(|a| a.icon.is_some()) {
        return insights;
    }
    fill_icons(&q, &open_apps(), insights.apps.iter_mut().map(|a| (a.exe.as_str(), &mut a.icon)));
    insights
}

#[tauri::command(async)]
pub fn get_known_apps(q: Q) -> Vec<KnownApp> {
    let mut apps = std::collections::BTreeMap::new();
    q.stores.stats.read(|s| {
        for month in s.months.values() {
            for (exe, app) in month {
                apps.insert(exe.to_lowercase(), KnownApp { exe: exe.to_lowercase(), name: app.name.clone(), icon: app.icon.clone() });
            }
        }
    });
    q.stores.history.read(|h| {
        for app in &h.entries {
            apps.entry(app.app_exe.to_lowercase()).or_insert(KnownApp { exe: app.app_exe.to_lowercase(), name: app.app_name.clone(), icon: None });
        }
    });
    let open = open_apps();
    for app in &open {
        let known = apps.get(&app.exe).and_then(|a| a.icon.clone());
        let mut app = app.clone();
        app.icon = app.icon.or(known);
        apps.insert(app.exe.clone(), app);
    }
    apps.remove("");
    fill_icons(&q, &open, apps.values_mut().map(|a| (a.exe.as_str(), &mut a.icon)));
    let mut apps: Vec<_> = apps.into_values().collect();
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

#[tauri::command]
pub fn reset_insights(app: AppHandle, q: Q) {
    q.stores.stats.update(|s| *s = Stats::default());
    notify(&app);
}

#[tauri::command]
pub fn parse_vocabulary_list(q: Q, text: String, app_exe: Option<String>) -> Vec<VocabEntry> {
    let existing = q.stores.settings.read(|s| s.voice_dictation.vocabulary.clone());
    parse_list_for_app(&text, &existing, app_exe.as_deref())
}

/// Preview an entry applied to sample text (the editor's Test field).
#[tauri::command]
pub fn test_vocabulary_entry(entry: VocabEntry, sample: String) -> String {
    let entries = [VocabEntry { is_enabled: true, ..entry }];
    match entries[0].kind {
        EntryKind::Vocabulary => apply_by_sound(&sample, &entries, &crate::platform::spelling::is_word).text,
        EntryKind::Snippet => {
            let pieces: Vec<String> = protect_snippets(&sample, &entries)
                .into_iter()
                .map(|p| match p {
                    Piece::Speech(s) => s,
                    Piece::Break(n) => "\n".repeat(n),
                    Piece::Snippet { text, .. } => text,
                })
                .collect();
            quill_core::text::finish::join(&pieces)
        }
    }
}

#[tauri::command]
pub fn accept_suggestion(app: AppHandle, q: Q, from: String, to: String, app_exe: Option<String>) {
    let mut s = q.stores.settings.get();
    let mut entry = VocabEntry::new(EntryKind::Vocabulary, from.clone(), to.clone());
    entry.app_exe = app_exe.clone();
    s.voice_dictation.vocabulary.push(entry);
    q.apply_settings(&app, s);
    q.stores.corrections.update(|c| c.dismiss_for_app(&from, &to, app_exe.as_deref()));
    notify(&app);
}

#[tauri::command]
pub fn dismiss_suggestion(app: AppHandle, q: Q, from: String, to: String, app_exe: Option<String>) {
    q.stores.corrections.update(|c| c.dismiss_for_app(&from, &to, app_exe.as_deref()));
    notify(&app);
}

#[tauri::command]
pub fn forget_corrections(app: AppHandle, q: Q) {
    q.stores.corrections.update(|c| c.forget_all());
    notify(&app);
}

#[tauri::command]
pub fn hide_overlay(app: AppHandle, q: Q) {
    crate::overlay::set_interactive(&app, false);
    // A failed update reports back late; a dictation may be on the pill by then.
    if q.controller.phase() == Phase::Idle {
        crate::overlay::hide(&app);
    }
}

#[tauri::command]
pub fn animations_enabled() -> bool {
    crate::platform::system::animations_enabled()
}

#[tauri::command]
pub fn pill_style(q: Q) -> PillStyle {
    q.stores.settings.read(|s| s.voice_dictation.pill_style)
}

#[tauri::command]
pub async fn check_for_updates(app: AppHandle) -> Result<Option<crate::updates::UpdateInfo>, String> {
    crate::updates::check(&app).await
}

#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    crate::updates::install(&app).await
}
