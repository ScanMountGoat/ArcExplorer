use std::sync::Arc;

use async_compat::CompatExt;
use gpui_kit::{
    AppContext, Context, Entity, IntoElement, ParentElement, Render, SharedString, Styled, Window,
    base::{TextViewState, h_flex, v_flex},
    component::{
        button::{Button, ButtonVariants},
        text::TextView,
    },
    prelude::FluentBuilder,
    px,
};
use tracing::{error, info};

use crate::{app::TEXT_SIZE, update::NewRelease};

pub struct UpdateWindow {
    release: Arc<NewRelease>,
    installed_update_message: SharedString,
    changelog_text_state: Entity<TextViewState>,
}

impl UpdateWindow {
    pub fn new(release: NewRelease, cx: &mut Context<Self>) -> Self {
        let changelog_text_state = cx.new(|cx| {
            TextViewState::markdown(release.release_notes.as_deref().unwrap_or_default(), cx)
        });
        Self {
            release: Arc::new(release),
            changelog_text_state,
            installed_update_message: "".into(),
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
            .when(!self.installed_update_message.is_empty(), |this| {
                this.child(self.installed_update_message.clone())
            })
            .child(
                h_flex()
                    .w_full()
                    .gap(px(10.0))
                    .child(
                        Button::new("cancel")
                            .label("Remind me later")
                            .tooltip("Cancel the update until the next update check")
                            .secondary()
                            .flex_1()
                            .on_click(|_, window, _| window.remove_window()),
                    )
                    .child(if self.installed_update_message.is_empty() {
                        Button::new("update")
                            .label("Update")
                            .tooltip("Download and replace this executable with the latest release")
                            .secondary()
                            .flex_1()
                            .on_click(cx.listener(|this, _, window, cx| {
                                install_update(this, window, cx);
                            }))
                    } else {
                        Button::new("restart")
                            .label("Restart")
                            .tooltip("Restart the newly updated application")
                            .secondary()
                            .flex_1()
                            .on_click(|_, window, _cx| {
                                let Err(e) = self_update::restart::restart();
                                error!("Failed to restart after update: {e:?}");
                                window.remove_window();
                            })
                    }),
            )
    }
}

fn install_update(this: &mut UpdateWindow, window: &mut Window, cx: &mut Context<UpdateWindow>) {
    // TODO: show progress
    let release = this.release.clone();
    cx.spawn_in(window, async move |this, cx| {
        if let Some(update) = &release.update {
            // self_update uses tokio but gpui uses smol, so add a compat() call.
            match update.update_async().compat().await {
                Ok(status) => {
                    if status.is_updated() {
                        info!(
                            "Successfully updated to version {}",
                            release.tag
                        );
                        let _ = this.update(cx, |state, _cx| {
                            state.installed_update_message = format!("Successfully updated to version {}. Restart for this to take effect.", release.tag).into();
                        });
                    }
                }
                Err(e) => error!(
                    "Failed to update to version {}: {e:?}",
                    release.tag
                ),
            }
        }
    })
    .detach();
}
