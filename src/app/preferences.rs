use gpui_kit::{
    Entity, Rems, Subscription, Window,
    base::{h_flex, input::InputBaseState},
    component::{
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        form::{field, h_form},
        input::{InputEvent, InputMode, InputState},
        select::{SelectEvent, SelectState},
    },
    prelude::*,
    px,
};
use rfd::AsyncFileDialog;

use crate::{
    app::{EnumSelectItem, TEXT_SIZE, enum_select_state, styled_input, styled_select},
    preferences::{ApplicationPreferences, IntegerDisplayFormat, VisualTheme},
    theme::apply_theme,
};

pub struct PreferencesWindow {
    application_theme_select: Entity<SelectState<Vec<EnumSelectItem<VisualTheme>>>>,
    display_format_select: Entity<SelectState<Vec<EnumSelectItem<IntegerDisplayFormat>>>>,
    extract_location_input: Entity<InputBaseState<InputMode>>,
    arc_startup_input: Entity<InputBaseState<InputMode>>,
    _subscriptions: Vec<Subscription>,
}

impl PreferencesWindow {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = cx.global::<ApplicationPreferences>().theme;

        let application_theme_select = cx.new(|cx| enum_select_state(theme, window, cx));
        let application_theme_select_sub =
            cx.subscribe(&application_theme_select, |_this, _select, event, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    cx.update_global(|state: &mut ApplicationPreferences, cx| {
                        state.theme = *value;
                        apply_theme(state.theme, cx);
                        cx.notify()
                    });
                }
            });

        let display_format = cx.global::<ApplicationPreferences>().display_format;
        let display_format_select = cx.new(|cx| enum_select_state(display_format, window, cx));
        let display_format_select_sub =
            cx.subscribe(&display_format_select, |_this, _select, event, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    cx.update_global(|state: &mut ApplicationPreferences, cx| {
                        state.display_format = *value;
                        cx.notify();
                    });
                }
            });

        let extract_location = cx
            .global::<ApplicationPreferences>()
            .extract_location
            .clone();
        let extract_location_input =
            cx.new(|cx| InputState::new(window, cx).default_value(extract_location));
        let extract_location_input_sub =
            cx.subscribe(&extract_location_input, |_this, state, event, cx| {
                if let InputEvent::Change = event {
                    let value = state.read(cx).value().to_string();
                    cx.update_global(|state: &mut ApplicationPreferences, cx| {
                        state.extract_location = value;
                        cx.notify();
                    });
                }
            });

        let arc_startup = cx
            .global::<ApplicationPreferences>()
            .arc_startup_location
            .clone()
            .unwrap_or_default();
        let arc_startup_input = cx.new(|cx| InputState::new(window, cx).default_value(arc_startup));
        let arc_startup_input_sub = cx.subscribe(&arc_startup_input, |_this, state, event, cx| {
            if let InputEvent::Change = event {
                let value = state.read(cx).value().to_string();
                cx.update_global(|state: &mut ApplicationPreferences, cx| {
                    state.arc_startup_location = if !value.is_empty() { Some(value) } else { None };
                    cx.notify();
                });
            }
        });

        Self {
            application_theme_select,
            display_format_select,
            extract_location_input,
            arc_startup_input,
            _subscriptions: vec![
                application_theme_select_sub,
                display_format_select_sub,
                extract_location_input_sub,
                arc_startup_input_sub,
            ],
        }
    }
}

impl Render for PreferencesWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let start_maximized = cx.global::<ApplicationPreferences>().start_maximized;
        let merge_trailing_slash = cx.global::<ApplicationPreferences>().merge_trailing_slash;

        h_form()
            .text_size(TEXT_SIZE)
            .label_text_size(Rems::from_pixels(TEXT_SIZE, window))
            .p_5()
            .label_width(px(200.0))
            .child(field().label("Application Theme").child(styled_select(
                "theme-select",
                &self.application_theme_select,
                window,
                cx,
            )))
            .child(
                field()
                    .label("File Properties Display Format")
                    .child(styled_select(
                        "display-format-select",
                        &self.display_format_select,
                        window,
                        cx,
                    )),
            )
            .child(
                field().label("Extract Location").child(
                    h_flex()
                        .gap(px(10.0))
                        .child(styled_input(
                            "extract-location",
                            &self.extract_location_input,
                            window,
                            cx,
                        ))
                        .child(
                            Button::new("open-folder")
                                .label("Open Folder")
                                .secondary()
                                .w(px(100.0))
                                .on_click(|_, _, cx| {
                                    cx.spawn(async move |cx| {
                                        // Await the native OS file picker without blocking the UI thread
                                        let file_handle = AsyncFileDialog::new()
                                            .set_title("Select Folder")
                                            .pick_folder()
                                            .await;

                                        if let Some(handle) = file_handle {
                                            let path = handle.path().to_string_lossy().to_string();
                                            cx.update_global(
                                                |state: &mut ApplicationPreferences, _cx| {
                                                    state.extract_location = path;
                                                    // TODO: update input when this changes?
                                                },
                                            );
                                        }
                                    })
                                    .detach();
                                }),
                        ),
                ),
            )
            .child(
                field().label("Open ARC on startup").child(
                    h_flex()
                        .gap(px(10.0))
                        .child(styled_input(
                            "arc-startup",
                            &self.arc_startup_input,
                            window,
                            cx,
                        ))
                        .child(
                            Button::new("open-file")
                                .label("Open File")
                                .secondary()
                                .w(px(100.0))
                                .on_click(|_, _, cx| {
                                    cx.spawn(async move |cx| {
                                        // Await the native OS file picker without blocking the UI thread
                                        let file_handle = AsyncFileDialog::new()
                                            .set_title("Open")
                                            .add_filter("ARC", &["arc"])
                                            .pick_file()
                                            .await;

                                        if let Some(handle) = file_handle {
                                            let path = handle.path().to_string_lossy().to_string();
                                            cx.update_global(
                                                |state: &mut ApplicationPreferences, _cx| {
                                                    // TODO: update input when this changes?
                                                    state.arc_startup_location = Some(path);
                                                },
                                            );
                                        }
                                    })
                                    .detach();
                                }),
                        ),
                ),
            )
            // TODO: left align these fields?
            // TODO: match checkbox background to arcexplorer
            .child(
                field().child(
                    Checkbox::new("start-maximized")
                        .label("Start application maximized")
                        .checked(start_maximized)
                        .on_change(|checked, _, cx| {
                            cx.update_global(|state: &mut ApplicationPreferences, _cx| {
                                state.start_maximized = *checked;
                            });
                        }),
                ),
            )
            .child(
                field().child(
                    Checkbox::new("merge-directories")
                        .label("Merge directories differing by a trailing slash")
                        .checked(merge_trailing_slash)
                        .on_change(|checked, _, cx| {
                            cx.update_global(|state: &mut ApplicationPreferences, _cx| {
                                state.merge_trailing_slash = *checked
                            });
                        }),
                ),
            )
    }
}
