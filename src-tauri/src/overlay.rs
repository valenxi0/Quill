//! The status overlay window (section 5.3): a small always-on-top pill at the
//! bottom centre of the monitor holding the foreground window. It must never
//! take focus, or the paste lands in the wrong place.

use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::Arc;
use std::time::Duration;

use quill_core::corrections::CorrectionPair;
use quill_core::state::Phase;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOWNOACTIVATE,
};

use crate::app::Quill;
use crate::floating;
use crate::updates::UpdateInfo;

pub const LABEL: &str = "overlay";
/// Logical size of the overlay window; the pill is drawn inside it. Wide
/// enough for the waveform plus a line of live words.
const WIDTH: f64 = 440.0;
pub const HEIGHT: f64 = 72.0;
/// Gap above the taskbar, in logical pixels.
pub const MARGIN: f64 = 24.0;

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    floating::build(app, LABEL, "overlay.html", "Quill", (WIDTH, HEIGHT))?;
    // Click-through (layered + transparent), managed by the window layer.
    floating::set_clickable(app, LABEL, false);
    Ok(())
}

/// Show without activating, at the bottom centre of the foreground monitor.
pub fn show(app: &AppHandle) {
    let Some(h) = floating::hwnd(app, LABEL) else { return };
    floating::keep_inactive(h);
    crate::platform::screen::restore_transparency(h);
    let Some(window) = app.get_webview_window(LABEL) else { return };
    let scale = window.scale_factor().unwrap_or(1.0);
    unsafe {
        let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            let work: RECT = info.rcWork;
            let w = (WIDTH * scale) as i32;
            let hgt = (HEIGHT * scale) as i32;
            let x = work.left + (work.right - work.left - w) / 2;
            let y = work.bottom - hgt - (MARGIN * scale) as i32;
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), x, y, w, hgt, SWP_NOACTIVATE);
        }
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
    }
}

pub fn hide(app: &AppHandle) {
    floating::hide(app, LABEL);
}

/// Click-through everywhere, except while a prompt offers its buttons.
pub fn set_interactive(app: &AppHandle, interactive: bool) {
    floating::set_clickable(app, LABEL, interactive);
}

/// Something the pill offers between dictations.
#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Prompt {
    Suggestion { pair: CorrectionPair },
    Update { info: UpdateInfo },
}

/// Counts prompts, so a timer only dismisses its own.
static PROMPTS: AtomicU64 = AtomicU64::new(0);

/// Show `prompt` for `hold`. False while a dictation or an update install is
/// using the pill.
pub fn offer(app: &AppHandle, prompt: Prompt, hold: Duration) -> bool {
    fn is_free(app: &AppHandle) -> bool {
        let q = app.state::<Arc<Quill>>();
        q.controller.phase() == Phase::Idle && !q.updates.installing()
    }
    if !is_free(app) {
        return false;
    }
    let number = PROMPTS.fetch_add(1, SeqCst) + 1;
    let _ = app.emit_to(LABEL, "prompt", prompt);
    set_interactive(app, true);
    show(app);
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(hold);
        if PROMPTS.load(SeqCst) == number && is_free(&app) {
            let _ = app.emit_to(LABEL, "prompt-dismissed", ());
            set_interactive(&app, false);
            hide(&app);
        }
    });
    true
}
