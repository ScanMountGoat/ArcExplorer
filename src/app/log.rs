use gpui_kit::{App, Context, IntoElement, Render, Styled, Window, div};

use crate::app::TEXT_SIZE;

// TODO: list delegate that links to tracing events
// TODO: colored warning icons based on severity level
// TODO: also include full formatted message for simplicity and to not only use color
pub struct LogWindow {}

impl LogWindow {
    pub fn new(_window: &mut Window, _cx: &mut App) -> Self {
        Self {}
    }
}

impl Render for LogWindow {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().text_size(TEXT_SIZE)
    }
}
