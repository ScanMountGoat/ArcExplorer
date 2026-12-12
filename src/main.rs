use gpui_kit::{
    AppContext, Bounds, KeyBinding, TitlebarOptions, WindowBounds, WindowOptions, application,
    init, open_window,
};
use tracing::error;

use crate::{
    app::{AppAssets, Application, Quit, application_directory, save_preferences_json},
    preferences::ApplicationPreferences,
    theme::initialize_themes,
};

mod app;
mod arc;
mod connect;
mod path_bar;
mod preferences;
mod table;
mod theme;

fn main() {
    tracing_subscriber::fmt().init();

    application().with_assets(AppAssets).run(|cx| {
        init(cx);

        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
        cx.on_action(|_: &Quit, cx| {
            save_preferences_json(cx);
            cx.quit();
        });

        let start = std::time::Instant::now();
        let preferences = match read_preferences() {
            Ok(preferences) => preferences,
            Err(e) => {
                error!("Error reading preferences: {e}");
                Default::default()
            }
        };
        println!("Load preferences: {:?}", start.elapsed());

        initialize_themes(preferences.theme, cx);

        let options = WindowOptions {
            window_bounds: if preferences.start_maximized {
                Some(WindowBounds::Maximized(Bounds::default()))
            } else {
                None
            },
            titlebar: Some(TitlebarOptions {
                title: Some(concat!("Arc Explorer v", env!("CARGO_PKG_VERSION")).into()),
                ..Default::default()
            }),
            ..Default::default()
        };

        cx.set_global(preferences);

        let (main_window, _) = open_window(options, cx, |window, cx| {
            cx.new(|cx| Application::new(window, cx))
        })
        .unwrap();

        let main_window_id = main_window.window_id();

        cx.on_window_closed(move |cx, closed_id| {
            if closed_id == main_window_id {
                save_preferences_json(cx);

                // Quit the application if the main window closes.
                // This isn't standard for MacOS but matches the original ArcExplorer's behavior.
                cx.quit();
            }
        })
        .detach();
    });
}

fn read_preferences() -> anyhow::Result<ApplicationPreferences> {
    let json =
        std::fs::read_to_string(application_directory().join("ApplicationPreferences.json"))?;
    serde_json::from_str(&json).map_err(Into::into)
}
