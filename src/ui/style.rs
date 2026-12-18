use std::cell::RefCell;

use adw::prelude::*;

use crate::settings::WindowMode;

pub const DEFAULT_SIZE: (i32, i32) = (420, 640);

pub fn font_css(base_pt: f64, scale_pct: u32) -> String {
    let pt = (base_pt * scale_pct as f64 / 100.0 * 10.0).round() / 10.0;
    format!("window, popover, dialog {{ font-size: {pt}pt; }}")
}

thread_local! {
    static FONT_PROVIDER: RefCell<Option<gtk::CssProvider>> = const { RefCell::new(None) };
}

/// The system font size in points, from e.g. "Cantarell 11".
fn system_font_pt() -> f64 {
    gtk::Settings::default()
        .and_then(|s| s.gtk_font_name())
        .and_then(|name| name.rsplit(' ').next()?.parse().ok())
        .unwrap_or(11.0)
}

pub fn apply_font_scale(scale_pct: u32) {
    let Some(display) = gtk::gdk::Display::default() else { return };
    FONT_PROVIDER.with(|cell| {
        let mut cell = cell.borrow_mut();
        let provider = cell.get_or_insert_with(|| {
            let p = gtk::CssProvider::new();
            #[allow(deprecated)]
            gtk::style_context_add_provider_for_display(&display, &p, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
            p
        });
        #[allow(deprecated)]
        provider.load_from_data(&font_css(system_font_pt(), scale_pct));
    });
}

pub fn apply_window_mode(win: &adw::ApplicationWindow, mode: WindowMode) {
    match mode {
        WindowMode::Normal => {
            win.unfullscreen();
            win.unmaximize();
            win.set_default_size(DEFAULT_SIZE.0, DEFAULT_SIZE.1);
        }
        WindowMode::Maximized => {
            win.unfullscreen();
            win.maximize();
        }
        WindowMode::Fullscreen => win.fullscreen(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn font_css_scales() {
        assert!(font_css(11.0, 150).contains("16.5pt"), "{}", font_css(11.0, 150));
        assert!(font_css(11.0, 100).contains("11pt"), "{}", font_css(11.0, 100));
    }
}
