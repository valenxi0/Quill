//! The Settings window: a black glass sheet that draws its own title bar.

use tauri::utils::config::WindowEffectsConfig;
use tauri::window::{Effect, EffectsBuilder};
use tauri::{AppHandle, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub const LABEL: &str = "settings";

/// Windows blurs what is behind the window and the page tints it black. With
/// "Transparency effects" off, the page is solid instead (see `styles.css`).
fn glass() -> WindowEffectsConfig {
    EffectsBuilder::new().effect(Effect::Acrylic).build()
}

pub fn build(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("index.html".into()))
        .title("Quill")
        .theme(Some(tauri::Theme::Dark))
        .inner_size(900.0, 660.0)
        .min_inner_size(740.0, 520.0)
        .resizable(true)
        .center()
        .decorations(false)
        .transparent(true)
        .effects(glass())
        .build()
}
