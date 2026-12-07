use gpui_kit::{
    App,
    component::{Theme, ThemeRegistry},
    px,
};

use crate::preferences::VisualTheme;

pub fn initialize_themes(theme: VisualTheme, cx: &mut App) {
    // TODO: match theme to existing application
    // TODO: create custom functions for some controls to handle setting borders on hover
    ThemeRegistry::global_mut(cx)
        .load_themes_from_str(include_str!("themes.json"))
        .unwrap();
    apply_theme(theme, cx);
}

pub fn apply_theme(theme: VisualTheme, cx: &mut App) {
    let name = match theme {
        VisualTheme::Light => "Arc Explorer Light",
        VisualTheme::Dark => "Arc Explorer Dark",
    };
    if let Some(theme) = ThemeRegistry::global(cx).themes().get(name).cloned() {
        Theme::update(cx, |current| {
            current.apply_config(&theme);
            // The original Avalonia theme has no rounding.
            current.radius = px(0.0);

            // Remove forced 20% transparency when applying the config.
            current.list_active = current.accent.alpha(1.0);
            current.table_active = current.accent.alpha(1.0);
        });
    }
}
