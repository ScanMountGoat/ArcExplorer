use gpui_kit::{
    AppContext, Context, Entity, IntoElement, ParentElement, Render, Styled, Window,
    base::{TextViewState, h_flex, v_flex},
    component::{
        button::{Button, ButtonVariants},
        text::TextView,
    },
    px,
};
use tracing::{error, info};

use crate::{app::TEXT_SIZE, update::NewRelease};

pub struct UpdateWindow {
    release: NewRelease,
    changelog_text_state: Entity<TextViewState>,
}

impl UpdateWindow {
    pub fn new(release: NewRelease, cx: &mut Context<Self>) -> Self {
        let changelog_text_state = cx.new(|cx| {
            TextViewState::markdown(release.release_notes.as_deref().unwrap_or_default(), cx)
        });
        Self {
            release,
            changelog_text_state,
        }
    }
}

impl Render for UpdateWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .text_size(TEXT_SIZE)
            .p_5()
            .gap(px(10.0))
            .child("A new release of Arc Explorer is available!")
            .child(format!(
                "The latest version is {}. The current version is {}.",
                self.release.tag,
                env!("CARGO_PKG_VERSION"),
            ))
            .child(
                TextView::new(&self.changelog_text_state)
                    .w_full()
                    .selectable(false)
                    .scrollable(true),
            )
            .child(
                h_flex()
                    .w_full()
                    .gap(px(10.0))
                    .child(
                        Button::new("cancel")
                            .label("Remind me later")
                            .secondary()
                            .flex_1()
                            .on_click(|_, window, _| window.remove_window()),
                    )
                    .child(
                        Button::new("update")
                            .label("Update")
                            .secondary()
                            .flex_1()
                            .on_click(cx.listener(|this, _, window, _cx| {
                                if let Some(update) = &this.release.update {
                                    // TODO: perform update asynchronously and show progress
                                    match update.update() {
                                        Ok(status) => {
                                            if status.is_updated() {
                                                info!(
                                                    "Successfully update to version {}",
                                                    this.release.tag
                                                );
                                                // TODO: prompt to restart
                                            }
                                        }
                                        Err(e) => error!(
                                            "Failed to update to version {}: {e:?}",
                                            this.release.tag
                                        ),
                                    }
                                }
                                window.remove_window();
                            })),
                    ),
            )
    }
}
