use std::sync::Arc;

use gpui_kit::{
    App, Context, Entity, Image, IntoElement, ParentElement, Render, SharedString, Styled, Window,
    base::{IndexPath, v_flex},
    component::{
        label::Label,
        list::{List, ListDelegate, ListItem, ListState},
    },
    div,
};

use crate::app::{TEXT_SIZE, titlebar};

// TODO: list delegate that links to tracing events
// TODO: colored warning icons based on severity level
// TODO: also include full formatted message for simplicity and to not only use color
pub struct LogWindow {
    logo: Arc<Image>,
    log_list: Entity<ListState<LogListDelegate>>,
}

impl LogWindow {
    pub fn new(
        logo: Arc<Image>,
        log_list: Entity<ListState<LogListDelegate>>,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Self {
        Self { logo, log_list }
    }
}

impl Render for LogWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .text_size(TEXT_SIZE)
            .size_full()
            .child(titlebar(
                "Application Log".into(),
                self.logo.clone(),
                window,
                cx,
            ))
            .child(List::new(&self.log_list))
    }
}

#[derive(Default)]
pub struct LogListDelegate {
    pub items: Vec<SharedString>,
}

impl ListDelegate for LogListDelegate {
    type Item = ListItem;

    fn items_count(&self, _section: usize, _cx: &App) -> usize {
        self.items.len()
    }

    fn render_item(
        &mut self,
        ix: IndexPath,
        _window: &mut Window,
        _cx: &mut Context<ListState<Self>>,
    ) -> Option<Self::Item> {
        self.items
            .get(ix.row)
            .map(|item| ListItem::new(ix).child(Label::new(item.clone()).truncate()))
    }

    fn set_selected_index(
        &mut self,
        _ix: Option<IndexPath>,
        _window: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) {
        cx.notify();
    }

    fn render_empty(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<ListState<Self>>,
    ) -> impl IntoElement {
        div()
    }
}
