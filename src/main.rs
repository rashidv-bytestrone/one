mod app;
mod config;
mod launcher;

use cpui::{Bitmap, Options};

use crate::app::{OneBytestroneApp, build_themes};

pub const LOGO_PNG: &[u8] = include_bytes!("../assets/logo.png");
pub const DOCK_ICON_PNG: &[u8] = include_bytes!("../assets/dock_icon.png");

fn main() -> Result<(), cpui::Error> {
    let logo = Bitmap::from_png(LOGO_PNG).ok();
    let dock_icon = Bitmap::from_png(DOCK_ICON_PNG).ok().or_else(|| logo.clone());
    let (light, dark) = build_themes();
    let mut options = Options::new("OneApp")
        .app_id("com.bytestrone.oneapp")
        .size(920, 600)
        .min_size(680, 440)
        .centered()
        .integrated_title_bar(true)
        .themes(light, dark);

    if let Some(icon) = dock_icon {
        options = options.icon(icon);
    }

    cpui::run(options, OneBytestroneApp::new(logo))
}
