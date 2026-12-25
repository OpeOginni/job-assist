// No console window on Windows.
#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

mod apply;
mod browse;
mod chat;
mod claude_code;
mod files;
mod find;
mod import;
mod logins;
mod logo;
mod opencode;
mod paths;
mod prepare;
mod profile;
mod selftest;
mod state;
mod store;
mod ui;
mod updates;

use std::time::Duration;

use rune::{App, AppSpec};
use state::State;

fn main() {
    if std::env::args().any(|a| a == "--self-test") {
        let code = selftest::run();
        stop_logins();
        std::process::exit(code);
    }
    let _ = rune::set_app_icon(include_bytes!("../../assets/icon.png").as_slice());
    // Fits a 1024×768 screen; the sidebar collapses to icons on narrow windows.
    let mut spec = AppSpec::new(
        paths::APP_NAME,
        (1000.0, 700.0),
        || State::new(None),
        ui::view,
    );
    spec.min_size = Some((820.0, 540.0));
    spec.on_key = Some(ui::window_key);
    // Headless snapshots (`--scene NAME`) are for development only.
    #[cfg(debug_assertions)]
    {
        spec.scenes = ui::scenes::SCENES;
    }
    let app = App::new(spec).chrome(rune::Chrome {
        traffic_lights: Some(ui::TRAFFIC_LIGHTS),
        // The bars across the top move the window; the controls in them stay clickable.
        drag_regions: true,
        ..rune::Chrome::DEFAULT
    });
    let handle = app.handle();
    handle.set_color_scheme(chat::saved_theme(&paths::Paths::new()).scheme());
    let for_state = handle.clone();
    let mut started = false;
    let result = app
        .init(move || State::new(Some(for_state)))
        .on_ready(move |_| {
            // `on_ready` can fire again when the window is recreated; start the engine once.
            if !std::mem::replace(&mut started, true) {
                if !cfg!(debug_assertions) {
                    handle.update(|s, _| updates::check(s, false));
                }
                state::boot(handle.clone());
            }
        })
        // On a Mac, Cmd+Q ends the process without coming back from `try_run`.
        .on_quit_cleanup(Duration::from_secs(10), |_, cleanup, _| {
            std::thread::spawn(move || {
                stop_helpers();
                cleanup.finish();
            });
        })
        .try_run();
    stop_helpers();
    if let Err(e) = result {
        eprintln!("{} could not start: {e}", paths::APP_NAME);
        std::process::exit(1);
    }
}

/// Ends the helpers that would outlive the app. Safe to call twice.
fn stop_helpers() {
    browse::stop_relay();
    stop_logins();
}

/// The app's Deadbolt daemon, started with OpenCode, would otherwise outlive it (it locks itself
/// after 15 minutes).
fn stop_logins() {
    if let Some(logins) = logins::Logins::new(&paths::Paths::new()) {
        logins.stop();
    }
}
