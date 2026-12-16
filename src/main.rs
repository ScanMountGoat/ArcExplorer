#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use gpui_kit::{
    AppContext, Bounds, KeyBinding, TaskExt, WindowBounds, WindowOptions, application,
    component::TitleBar, init, open_window, px, size,
};
use tracing::error;

use crate::{
    app::{AppAssets, Application, Quit, application_directory, save_preferences_json},
    log::initialize_logging,
    preferences::ApplicationPreferences,
    theme::initialize_themes,
};

mod app;
mod arc;
mod hash_update;
mod log;
mod preferences;
mod theme;
mod update;

fn main() {
    // Connect logs from any thread to the main gpui thread.
    let (tx, rx) = async_channel::unbounded();

    let _guard = initialize_logging(tx);

    application().with_assets(AppAssets).run(|cx| {
        init(cx);

        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
        cx.on_action(|_: &Quit, cx| {
            save_preferences_json(cx);
            cx.quit();
        });

        let preferences = match read_preferences() {
            Ok(preferences) => preferences,
            Err(e) => {
                error!("Error reading preferences: {e:?}");
                Default::default()
            }
        };

        initialize_themes(preferences.theme, cx);

        let bounds = Bounds::centered(None, size(px(1500.0), px(1000.0)), cx);
        let options = WindowOptions {
            window_bounds: if preferences.start_maximized {
                Some(WindowBounds::Maximized(bounds))
            } else {
                Some(WindowBounds::Windowed(bounds))
            },
            ..TitleBar::window_options()
        };

        cx.set_global(preferences);

        open_window(options, cx, |window, cx| {
            let main_window_id = window.window_handle().window_id();

            cx.on_window_closed(move |cx, closed_id| {
                if closed_id == main_window_id {
                    save_preferences_json(cx);

                    // Quit the application if the main window closes.
                    // This isn't standard for MacOS but matches the original ArcExplorer's behavior.
                    cx.quit();
                }
            })
            .detach();

            cx.new(|cx| Application::new(window, cx, rx))
        })
        .detach_and_log_err(cx);
    });
}

fn read_preferences() -> anyhow::Result<ApplicationPreferences> {
    let json =
        std::fs::read_to_string(application_directory().join("ApplicationPreferences.json"))?;
    serde_json::from_str(&json).map_err(Into::into)
}
