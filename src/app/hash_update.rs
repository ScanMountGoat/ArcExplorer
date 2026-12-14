use gpui_kit::{
    BorrowAppContext, Context, IntoElement, ParentElement, Render, Styled, Window,
    component::button::{Button, ButtonVariants},
    div, px,
};
use tracing::error;

use crate::{
    app::{TEXT_SIZE, hashes_path, set_global_hashes},
    hash_update::HashCommitInfo,
    preferences::ApplicationPreferences,
};

pub struct HashUpdateWindow {
    hashes_commit: HashCommitInfo,
}

impl HashUpdateWindow {
    pub fn new(hashes_commit: HashCommitInfo) -> Self {
        Self { hashes_commit }
    }
}

impl Render for HashUpdateWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .text_size(TEXT_SIZE)
            .grid()
            .grid_cols(2)
            .p_5()
            .gap(px(10.0))
            .child("Author")
            .child(self.hashes_commit.author.clone())
            .child("Date")
            .child(self.hashes_commit.date.clone())
            .child("Description")
            .child(self.hashes_commit.description.clone())
            .child(
                Button::new("cancel")
                    .label("Remind me later")
                    .secondary()
                    .on_click(|_, window, _| window.remove_window()),
            )
            .child(
                Button::new("update")
                    .label("Update")
                    .secondary()
                    .on_click(cx.listener(|this, _, window, cx| {
                        let path = hashes_path();
                        match std::fs::write(&path, &this.hashes_commit.hashes_file) {
                            Ok(_) => cx.update_global(|state: &mut ApplicationPreferences, _cx| {
                                state.current_hashes_commit_sha = this.hashes_commit.sha.clone();
                                set_global_hashes();
                            }),
                            Err(e) => error!("Failed to write hashes to {}: {e:?}", path.display()),
                        }

                        window.remove_window();
                    })),
            )
    }
}
