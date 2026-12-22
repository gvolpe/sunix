use std::collections::HashMap;
use std::fs;
use std::time::Duration;

use gtk::{gdk, glib};

use crate::config::SunixConfig;

const CSS: &str = include_str!("../../assets/style.css");

pub(super) enum StyleCss {
    Bundled { use_dux_theme: bool },
    Custom(String),
}

pub(super) fn prepare_style_css(
    config: Result<SunixConfig, String>,
) -> (Result<SunixConfig, String>, StyleCss) {
    match config {
        Ok(config) => {
            let bundled = StyleCss::Bundled {
                use_dux_theme: config.use_dux_theme,
            };
            let Some(path) = config.style_css.as_ref() else {
                return (Ok(config), bundled);
            };
            match fs::read_to_string(path) {
                Ok(css) => (Ok(config), StyleCss::Custom(css)),
                Err(err) => (
                    Err(format!(
                        "failed to read style_css {}: {err}",
                        path.display()
                    )),
                    bundled,
                ),
            }
        }
        Err(message) => (
            Err(message),
            StyleCss::Bundled {
                use_dux_theme: true,
            },
        ),
    }
}

pub(super) fn load_css(style: &StyleCss) {
    let provider = gtk::CssProvider::new();
    let path = glib::user_config_dir().join("gtk-4.0/dank-colors.css");
    let use_dux_theme = matches!(
        style,
        StyleCss::Bundled {
            use_dux_theme: true
        }
    );
    let mut palette = if use_dux_theme {
        read_palette(&path)
    } else {
        String::new()
    };
    let css = match style {
        StyleCss::Bundled { .. } => format!("{CSS}\n{palette}"),
        StyleCss::Custom(css) => css.clone(),
    };
    #[allow(deprecated)]
    provider.load_from_data(&css);

    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }

    if use_dux_theme {
        // Poll the small palette file so atomic replacement, removal, and a
        // palette first generated after startup all work without a shell IPC.
        glib::timeout_add_local(Duration::from_secs(2), move || {
            let next = read_palette(&path);
            if next != palette {
                #[allow(deprecated)]
                provider.load_from_data(&format!("{CSS}\n{next}"));
                palette = next;
            }
            glib::ControlFlow::Continue
        });
    }
}

fn read_palette(path: &std::path::Path) -> String {
    fs::read_to_string(path)
        .ok()
        .and_then(|css| dux_palette(&css))
        .unwrap_or_default()
}

fn dux_palette(css: &str) -> Option<String> {
    // Dux's GTK template exports literal colors alongside aliases and widget
    // rules. Import only validated literals, keeping its rules out of SUNix.
    let colors: HashMap<_, _> = css
        .lines()
        .filter_map(|line| {
            let mut fields = line
                .trim()
                .strip_prefix("@define-color ")?
                .split_whitespace();
            let name = fields.next()?;
            let value = fields.next()?.strip_suffix(';')?;
            let color = gdk::RGBA::parse(value).ok()?;
            Some((name, color))
        })
        .collect();
    let background = colors.get("window_bg_color")?;
    let text = colors.get("window_fg_color")?;
    let view = colors.get("view_bg_color")?;
    let accent = colors.get("accent_bg_color")?;
    let error = colors.get("error_bg_color")?;
    let mut palette = String::new();
    for (name, color) in [
        ("background", background),
        ("text", text),
        ("border", text),
        ("overlay", text),
        ("muted", text),
        ("dim", text),
        ("keycap", text),
        ("detail", text),
        ("tag", accent),
        ("empty", text),
        ("branch", text),
        ("handle", text),
        ("inset", view),
        ("accent", accent),
        ("accent_fill", accent),
        ("accent_border", accent),
        ("error", error),
        ("removed", error),
        ("removed_fill", error),
    ] {
        palette.push_str(&format!("@define-color sunix_{name} {color};\n"));
    }
    for (role, opacity) in [
        ("muted", 0.8),
        ("dim", 0.65),
        ("detail", 0.9),
        ("branch", 0.6),
    ] {
        palette.push_str(&format!(
            "@define-color sunix_{role} alpha({text}, {opacity});\n"
        ));
    }
    // GTK's Dux palette has no success/warning roles. Keep recognizable
    // report colors, with darker variants on light surfaces for readability.
    if background.red() * 0.2126 + background.green() * 0.7152 + background.blue() * 0.0722 > 0.5 {
        for (role, color) in [
            ("success", "#216e39"),
            ("warning", "#805000"),
            ("changed", "#746000"),
        ] {
            palette.push_str(&format!(
                "@define-color sunix_{role} {color};\n@define-color sunix_{role}_fill {color};\n"
            ));
        }
    }
    Some(palette)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PALETTE: &str = "\
@define-color window_bg_color #1e1e2e;
@define-color window_fg_color #cdd6f4;
@define-color view_bg_color #181825;
@define-color accent_bg_color #cba6f7;
@define-color error_bg_color #f38ba8;
@define-color theme_unfocused_bg_color @window_bg_color;
.navigation-sidebar row:selected { background: red; }
";

    #[test]
    fn imports_only_palette_colors() {
        let palette = dux_palette(PALETTE).unwrap();
        assert!(palette.contains(&format!(
            "@define-color sunix_accent {};",
            gdk::RGBA::parse("#cba6f7").unwrap()
        )));
        assert!(!palette.contains("navigation-sidebar"));
        assert!(!palette.contains("theme_unfocused"));
        assert!(!palette.contains("sunix_success"));
    }

    #[test]
    fn uses_readable_semantic_colors_on_light_surfaces() {
        let palette = dux_palette(&PALETTE.replace("#1e1e2e", "#fafafa")).unwrap();
        assert!(palette.contains("@define-color sunix_success #216e39;"));
        assert!(palette.contains("@define-color sunix_warning #805000;"));
        assert!(palette.contains("@define-color sunix_changed #746000;"));
    }

    #[test]
    fn rejects_incomplete_and_invalid_palettes() {
        assert!(dux_palette("").is_none());
        assert!(dux_palette(&PALETTE.replace("#cba6f7", "invalid")).is_none());
        assert!(dux_palette(&PALETTE.replace("accent_bg_color", "unknown")).is_none());
    }

    #[test]
    #[ignore = "requires a GTK display"]
    fn gtk_accepts_stylesheets_and_palette_overrides() {
        use gtk::prelude::*;
        use std::cell::RefCell;
        use std::rc::Rc;

        gtk::init().unwrap();
        let provider = gtk::CssProvider::new();
        let errors = Rc::new(RefCell::new(Vec::new()));
        let captured = Rc::clone(&errors);
        provider.connect_parsing_error(move |_, _, error| {
            captured.borrow_mut().push(error.to_string());
        });
        let display = gdk::Display::default().unwrap();
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        let label = gtk::Label::new(None);
        for css in [
            CSS.to_owned(),
            format!("{CSS}\n{}", dux_palette(PALETTE).unwrap()),
            format!(
                "{CSS}\n{}",
                dux_palette(&PALETTE.replace("#1e1e2e", "#fafafa")).unwrap()
            ),
        ] {
            #[allow(deprecated)]
            provider.load_from_data(&css);
            assert!(errors.borrow().is_empty(), "{:?}", errors.borrow());
        }
        #[allow(deprecated)]
        let accent = label.style_context().lookup_color("sunix_accent").unwrap();
        assert_eq!(accent, gdk::RGBA::parse("#cba6f7").unwrap());
        gtk::style_context_remove_provider_for_display(&display, &provider);
    }
}
