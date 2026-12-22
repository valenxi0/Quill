//! What the pill and the Sketch windows share: transparent, always on top,
//! and never taking focus, or the paste lands in the wrong place.

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, ShowWindow, GWL_EXSTYLE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};

/// Create a hidden window of `width` by `height` logical pixels.
pub fn build(app: &AppHandle, label: &str, page: &str, title: &str, (width, height): (f64, f64)) -> tauri::Result<WebviewWindow> {
    let window = WebviewWindowBuilder::new(app, label, WebviewUrl::App(page.into()))
        .title(title)
        .inner_size(width, height)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .focusable(false)
        .visible(false)
        .build()?;
    keep_inactive(HWND(window.hwnd()?.0));
    Ok(window)
}

/// No-activate, tool window, topmost. Re-applied on every show in case the
/// window layer reset them.
pub fn keep_inactive(hwnd: HWND) {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let next = ex | (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST).0 as isize;
        if next != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
            let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
        }
    }
}

pub fn hwnd(app: &AppHandle, label: &str) -> Option<HWND> {
    Some(HWND(app.get_webview_window(label)?.hwnd().ok()?.0))
}

/// Let clicks reach the window, or pass through to what is under it.
pub fn set_clickable(app: &AppHandle, label: &str, clickable: bool) {
    let Some(window) = app.get_webview_window(label) else { return };
    let _ = window.set_ignore_cursor_events(!clickable);
    if let Ok(h) = window.hwnd() {
        keep_inactive(HWND(h.0));
    }
}

pub fn hide(app: &AppHandle, label: &str) {
    if let Some(h) = hwnd(app, label) {
        unsafe {
            let _ = ShowWindow(h, SW_HIDE);
        }
    }
}
