//! The Settings window: a black glass sheet that draws its own title bar.

use tauri::window::{Effect, EffectsBuilder};
use tauri::{AppHandle, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use windows::core::{s, w};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};

pub const LABEL: &str = "settings";

/// Blur what is behind the window and leave the tint to the page. The documented
/// Acrylic adds a gray haze and turns solid while another window is in front.
/// This older call does neither, but Microsoft never documented it. Returns
/// whether Windows took it.
fn clear_glass(hwnd: HWND) -> bool {
    #[repr(C)]
    struct AccentPolicy {
        state: u32,
        flags: u32,
        /// 0xAABBGGRR. Alpha 0 turns the blur off.
        tint: u32,
        animation: u32,
    }
    #[repr(C)]
    struct Attribute {
        id: u32,
        data: *mut AccentPolicy,
        size: usize,
    }
    type SetWindowCompositionAttribute = unsafe extern "system" fn(HWND, *mut Attribute) -> i32;
    const WCA_ACCENT_POLICY: u32 = 19;
    const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;

    let mut policy = AccentPolicy { state: ACCENT_ENABLE_ACRYLICBLURBEHIND, flags: 0, tint: 0x0100_0000, animation: 0 };
    let mut attribute = Attribute { id: WCA_ACCENT_POLICY, data: &mut policy, size: std::mem::size_of::<AccentPolicy>() };
    unsafe {
        let Some(set) = GetModuleHandleW(w!("user32.dll")).ok().and_then(|m| GetProcAddress(m, s!("SetWindowCompositionAttribute"))) else {
            return false;
        };
        let set: SetWindowCompositionAttribute = std::mem::transmute(set);
        set(hwnd, &mut attribute) != 0
    }
}

pub fn build(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html".into()))
        .title("Quill")
        .theme(Some(tauri::Theme::Dark))
        .inner_size(900.0, 660.0)
        .min_inner_size(740.0, 520.0)
        .resizable(true)
        .center()
        .decorations(false)
        .transparent(true)
        .build()?;
    if !clear_glass(HWND(window.hwnd()?.0)) {
        window.set_effects(EffectsBuilder::new().effect(Effect::Acrylic).build())?;
    }
    Ok(window)
}
