use std::rc::Rc;

use gtk::prelude::*;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use crate::config::SunixConfig;

mod build_plan;
mod chooser;
mod export;
mod messages;
mod navigation;
mod report;
mod state;
mod style;
mod widgets;

use chooser::show_chooser;
use messages::show_config_error;
use navigation::connect_keyboard_shortcuts;
use state::AppState;
use style::{load_css, prepare_style_css};

const APP_ID: &str = "com.gvolpe.Sunix";
const APP_TITLE: &str = "Software Updates for Nix";
const CHOOSER_MIN_WINDOW_WIDTH: i32 = 520;
const CHOOSER_MIN_WINDOW_HEIGHT: i32 = 220;
const CHOOSER_WINDOW_WIDTH: i32 = 720;
const CHOOSER_WINDOW_HEIGHT: i32 = 260;
const MESSAGE_MIN_WINDOW_WIDTH: i32 = 520;
const MESSAGE_MIN_WINDOW_HEIGHT: i32 = 260;
const MESSAGE_WINDOW_WIDTH: i32 = 720;
const MESSAGE_WINDOW_HEIGHT: i32 = 360;
const REPORT_MIN_WINDOW_WIDTH: i32 = 960;
const REPORT_MIN_WINDOW_HEIGHT: i32 = 760;
const REPORT_WINDOW_WIDTH: i32 = 1040;
const REPORT_WINDOW_HEIGHT: i32 = 980;

pub fn run(config: Result<SunixConfig, String>) -> gtk::glib::ExitCode {
    let (config, style_css) = prepare_style_css(config);
    let app = gtk::Application::builder().application_id(APP_ID).build();
    let state = Rc::new(AppState::new(config));

    app.connect_startup(move |_| load_css(&style_css));
    app.connect_activate(move |app| build_ui(app, Rc::clone(&state)));

    app.run_with_args(&["sunix"])
}

fn build_ui(app: &gtk::Application, state: Rc<AppState>) {
    let window = gtk::ApplicationWindow::new(app);
    window.set_title(Some(APP_TITLE));
    window.set_decorated(false);
    window.set_resizable(true);
    window.set_default_size(CHOOSER_WINDOW_WIDTH, CHOOSER_WINDOW_HEIGHT);
    window.set_size_request(CHOOSER_MIN_WINDOW_WIDTH, CHOOSER_MIN_WINDOW_HEIGHT);
    window.add_css_class("update-popup");

    window.init_layer_shell();
    window.set_namespace(Some("sunix"));
    window.set_layer(Layer::Top);
    window.set_keyboard_mode(KeyboardMode::OnDemand);
    window.set_anchor(Edge::Top, true);
    window.set_margin(Edge::Top, 16);
    window.set_exclusive_zone(0);

    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.add_css_class("updates-root");

    if let Some(message) = state.config_error() {
        show_config_error(&window, &root, message);
    } else {
        show_chooser(&window, &root, Rc::clone(&state));
    }

    connect_keyboard_shortcuts(&window, &root, state);

    window.set_child(Some(&root));
    window.present();
}
