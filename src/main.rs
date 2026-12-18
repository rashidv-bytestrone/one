mod app;
mod buddy;
mod config;
mod webview;

use cpui::{Bitmap, Options};

use crate::app::{OneBytestroneApp, build_themes};

pub const LOGO_PNG: &[u8] = include_bytes!("../assets/logo.png");
pub const DOCK_ICON_PNG: &[u8] = include_bytes!("../assets/dock_icon.png");

fn main() -> Result<(), cpui::Error> {
    if std::env::args().any(|arg| arg == "--buddy-preview") {
        if let Err(err) = buddy::run_preview() {
            eprintln!("Buddy preview error: {err}");
            std::process::exit(1);
        }
        return Ok(());
    }

    let logo = Bitmap::from_png(LOGO_PNG).ok();
    let dock_icon = Bitmap::from_png(DOCK_ICON_PNG).ok().or_else(|| logo.clone());
    let (light, dark) = build_themes();
    let mut options = Options::new("OneApp")
        .app_id("com.bytestrone.oneapp")
        .size(1280, 820)
        .min_size(840, 540)
        .centered()
        .integrated_title_bar(true)
        .themes(light, dark);

    if let Some(icon) = dock_icon {
        options = options.icon(icon);
    }

    if std::env::args().any(|arg| arg == "--buddy-demo") {
        if let Err(err) = buddy::overlay::run_demo() {
            eprintln!("Buddy demo error: {err}");
            std::process::exit(1);
        }
        return Ok(());
    }
    let start_in_background = std::env::args().any(|arg| arg == "--background");
    cpui::run_in_background(
        options.clone(),
        OneBytestroneApp::new(logo, options, start_in_background),
    )
}
