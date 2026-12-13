//! The Sketch windows: a transparent ink layer over one monitor and a small
//! bar with the controls. Both are created on first use, then hidden and
//! reused. Neither takes focus, and both are left out of screenshots.

use parking_lot::Mutex;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, GetWindowRect, SetWindowLongPtrW, SetWindowPos, ShowWindow, GWL_EXSTYLE, HWND_TOPMOST, SWP_NOACTIVATE, SW_HIDE,
    SW_SHOWNOACTIVATE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};

use crate::platform::screen::{self, Monitor};
use crate::sketch::{bar_rect, SketchView};

pub const INK: &str = "sketch-ink";
pub const BAR: &str = "sketch-bar";

/// Where the user last dragged the bar, as a physical rect, kept while Quill runs.
static BAR_SPOT: Mutex<Option<(i32, i32, i32, i32)>> = Mutex::new(None);

fn hwnd(app: &AppHandle, label: &str) -> Option<HWND> {
    let w = app.get_webview_window(label)?;
    Some(HWND(w.hwnd().ok()?.0))
}

pub fn own_hwnds(app: &AppHandle) -> Vec<isize> {
    [INK, BAR].iter().filter_map(|l| hwnd(app, l)).map(|h| h.0 as isize).collect()
}

fn no_activate(h: HWND) {
    unsafe {
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        let next = ex | (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST).0 as isize;
        if next != ex {
            SetWindowLongPtrW(h, GWL_EXSTYLE, next);
        }
    }
}

fn ensure(app: &AppHandle, label: &str, mode: &str) -> tauri::Result<()> {
    if app.get_webview_window(label).is_some() {
        return Ok(());
    }
    let window = WebviewWindowBuilder::new(app, label, WebviewUrl::App(format!("sketch.html?mode={mode}").into()))
        .title("Quill Sketch")
        .inner_size(400.0, 100.0)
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
    let h = HWND(window.hwnd()?.0);
    no_activate(h);
    if label == INK {
        window.set_ignore_cursor_events(true)?;
    }
    Ok(())
}

/// Create both windows ahead of time, so the first Sketch opens at once.
pub fn create(app: &AppHandle) -> tauri::Result<()> {
    ensure(app, INK, "ink")?;
    ensure(app, BAR, "bar")
}

fn place(h: HWND, (left, top, right, bottom): (i32, i32, i32, i32)) {
    screen::restore_transparency(h);
    screen::renew_capture_exclusion(h);
    unsafe {
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), left, top, right - left, bottom - top, SWP_NOACTIVATE);
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
    }
}

/// The bar's rect on screen now, in physical pixels.
pub fn bar_rect_now(app: &AppHandle) -> Option<(i32, i32, i32, i32)> {
    let h = hwnd(app, BAR)?;
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r) }.ok()?;
    Some((r.left, r.top, r.right, r.bottom))
}

/// Where the bar goes on `m`: the last dragged spot when it is fully on that
/// monitor at the same size, otherwise the default above the pill.
fn bar_spot(m: &Monitor) -> (i32, i32, i32, i32) {
    let home = bar_rect(m);
    match *BAR_SPOT.lock() {
        Some(spot @ (l, t, r, b))
            if r - l == home.2 - home.0
                && b - t == home.3 - home.1
                && l >= m.left
                && t >= m.top
                && r <= m.left + m.width
                && b <= m.top + m.height =>
        {
            spot
        }
        _ => home,
    }
}

/// The dictation pill stays out of Sketch screenshots, and only those: the
/// rest of the time it shows in the user's own screenshots and recordings.
fn pill_capturable(app: &AppHandle, capturable: bool) {
    if let Some(h) = crate::overlay::own_hwnd(app) {
        screen::set_capturable(HWND(h as *mut _), capturable);
    }
}

pub fn show(app: &AppHandle, m: &Monitor, view: &SketchView) {
    if let Err(e) = create(app) {
        log::warn!("sketch windows: {e}");
        return;
    }
    pill_capturable(app, false);
    let _ = app.emit_to(INK, "sketch-start", m.scale);
    let _ = app.emit_to(BAR, "sketch-view", view);
    if let Some(w) = app.get_webview_window(INK) {
        let _ = w.set_ignore_cursor_events(true);
    }
    // The bar goes on top of the ink, so it stays clickable while Draw is on.
    if let Some(h) = hwnd(app, INK) {
        no_activate(h);
        place(h, (m.left, m.top, m.left + m.width, m.top + m.height));
    }
    if let Some(h) = hwnd(app, BAR) {
        no_activate(h);
        place(h, bar_spot(m));
    }
}

/// With Draw on, the ink layer takes the clicks (and shows a crosshair), so
/// dragging draws instead of reaching the app underneath.
pub fn set_pen(app: &AppHandle, on: bool) {
    if let Some(w) = app.get_webview_window(INK) {
        let _ = w.set_ignore_cursor_events(!on);
    }
    if let Some(h) = hwnd(app, INK) {
        no_activate(h);
    }
    let _ = app.emit_to(INK, "sketch-pen", on);
}

pub fn hide(app: &AppHandle) {
    if let Some(rect) = bar_rect_now(app) {
        *BAR_SPOT.lock() = Some(rect);
    }
    pill_capturable(app, true);
    let _ = app.emit_to(INK, "sketch-end", ());
    if let Some(w) = app.get_webview_window(INK) {
        let _ = w.set_ignore_cursor_events(true);
    }
    // The ink fades out first.
    let app = app.clone();
    std::thread::spawn(move || {
        if let Some(h) = hwnd(&app, BAR) {
            unsafe {
                let _ = ShowWindow(h, SW_HIDE);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(380));
        if let Some(h) = hwnd(&app, INK) {
            unsafe {
                let _ = ShowWindow(h, SW_HIDE);
            }
        }
    });
}

#[test]
#[ignore = "requires an unlocked Windows desktop with DWM"]
fn showing_sketch_restores_transparency() {
    use windows::core::w;
    use windows::Win32::Graphics::Dwm::DwmFlush;
    use windows::Win32::Graphics::Gdi::UpdateWindow;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GetWindowDisplayAffinity, IsWindowVisible, SetWindowDisplayAffinity,
        WDA_EXCLUDEFROMCAPTURE, WDA_MONITOR, WDA_NONE, WINDOW_STYLE, WS_POPUP,
    };

    const SS_BLACKRECT: WINDOW_STYLE = WINDOW_STYLE(4);
    const SS_WHITERECT: WINDOW_STYLE = WINDOW_STYLE(6);
    let popup = |style| unsafe {
        CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("STATIC"), None, WS_POPUP | style,
            100, 100, 80, 80, None, None, None, None,
        ).unwrap()
    };
    let area = Monitor { left: 140, top: 140, width: 1, height: 1, work: (0, 0, 1, 1), scale: 1.0 };
    let sample = |h| unsafe {
        assert!(IsWindowVisible(h).as_bool());
        let _ = UpdateWindow(h);
        DwmFlush().unwrap();
        DwmFlush().unwrap();
        screen::capture(&area).unwrap().rgba
    };

    // A fresh opaque popup has no DWM transparency, like a reused window after DWM restarts.
    let background = popup(SS_WHITERECT);
    let ink = popup(SS_BLACKRECT);
    unsafe {
        let _ = ShowWindow(background, SW_SHOWNOACTIVATE);
        let desktop = sample(background);
        let _ = ShowWindow(ink, SW_SHOWNOACTIVATE);
        SetWindowDisplayAffinity(ink, WDA_MONITOR).unwrap();
        let opaque = sample(ink);
        let _ = ShowWindow(ink, SW_HIDE);
        place(ink, (100, 100, 180, 180));
        let mut affinity = 0;
        let captured = sample(ink);
        GetWindowDisplayAffinity(ink, &mut affinity).unwrap();
        SetWindowDisplayAffinity(ink, WDA_NONE).unwrap();
        let shown = sample(ink);
        DestroyWindow(ink).unwrap();
        DestroyWindow(background).unwrap();
        assert_ne!(opaque, desktop, "the test window must cover the background first");
        assert_eq!(affinity, WDA_EXCLUDEFROMCAPTURE.0, "Sketch must renew capture exclusion");
        assert_eq!(captured, desktop, "the desktop must appear in Sketch screenshots");
        assert_eq!(shown, desktop, "the desktop must show through Sketch");
    }
}
