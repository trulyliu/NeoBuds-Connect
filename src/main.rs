mod artwork;
mod bluetooth;
mod protocol;
mod tray;
mod ui;

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui;
use ui::{EarbudApp, Page};

fn parse_args() -> (Option<PathBuf>, Page) {
    let mut args = std::env::args().skip(1);
    let mut screenshot = None;
    let mut initial_page = Page::Home;

    while let Some(arg) = args.next() {
        if arg == "--screenshot" {
            if let Some(p) = args.next() {
                screenshot = Some(PathBuf::from(p));
            }
        } else if let Some(p) = arg.strip_prefix("--screenshot=") {
            screenshot = Some(PathBuf::from(p));
        } else if arg == "--tab" {
            if let Some(t) = args.next() {
                initial_page = parse_page(&t);
            }
        } else if let Some(t) = arg.strip_prefix("--tab=") {
            initial_page = parse_page(t);
        }
    }

    (screenshot, initial_page)
}

fn parse_page(s: &str) -> Page {
    match s.to_ascii_lowercase().as_str() {
        "controls" | "touch" => Page::Controls,
        "codec" | "hd" => Page::Codec,
        "device" | "bt" | "bluetooth" => Page::Device,
        _ => Page::Home,
    }
}

fn configure_chinese_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    // Try system Simplified Chinese fonts (Noto Sans CJK SC index 2 first, then fallbacks)
    let candidates: &[(&str, u32)] = &[
        ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 2),
        ("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", 2),
        ("/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf", 0),
        ("/usr/share/fonts/truetype/wqy/wqy-microhei.ttc", 0),
        ("/usr/share/fonts/truetype/arphic/uming.ttc", 0),
    ];

    for &(path, index) in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            let mut font_data = egui::FontData::from_owned(bytes);
            font_data.index = index;
            fonts.font_data.insert("cjk_sans".to_owned(), Arc::new(font_data));
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "cjk_sans".to_owned());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("cjk_sans".to_owned());
            break;
        }
    }

    ctx.set_fonts(fonts);
}

fn configure_dark_visuals(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = egui::Color32::from_rgb(26, 26, 26);
    visuals.panel_fill = egui::Color32::from_rgb(26, 26, 26);
    visuals.extreme_bg_color = egui::Color32::from_rgb(18, 18, 20);
    visuals.widgets.noninteractive.fg_stroke.color = egui::Color32::from_rgb(238, 238, 240);
    ctx.set_visuals(visuals);
}

fn main() -> eframe::Result<()> {
    let (screenshot_path, initial_page) = parse_args();
    let is_screenshot = screenshot_path.is_some();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("NeoBuds Evo 耳机控制台")
        .with_inner_size([430.0, 840.0])
        .with_min_inner_size([380.0, 680.0]);

    if is_screenshot {
        viewport = viewport.with_active(false);
        #[cfg(target_os = "windows")]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }

    let mut options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    // On Linux desktops (including KDE Plasma Wayland with XWayland), winit's Wayland
    // backend treats `set_visible(false)` as a no-op and does not report minimized state.
    // Preferring X11 when DISPLAY is available enables true hide/restore to the system tray
    // and reliable minimize-to-tray behavior.
    #[cfg(target_os = "linux")]
    if std::env::var_os("DISPLAY").is_some() {
        use winit::platform::x11::EventLoopBuilderExtX11;
        options.event_loop_builder = Some(Box::new(|builder| {
            builder.with_x11();
        }));
    }

    eframe::run_native(
        "NeoBuds Evo PC Control",
        options,
        Box::new(move |cc| {
            configure_chinese_fonts(&cc.egui_ctx);
            configure_dark_visuals(&cc.egui_ctx);
            Ok(Box::new(EarbudApp::new(cc, initial_page, screenshot_path)))
        }),
    )
}
