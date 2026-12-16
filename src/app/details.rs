use gpui_kit::{
    App, Entity, SharedString, Window,
    assets::IconName,
    base::{IndexPath, h_flex, v_flex},
    component::{
        Icon, Sizable,
        label::Label,
        list::{List, ListDelegate, ListItem, ListState},
    },
    div,
    prelude::*,
    px,
};

use crate::{
    app::TEXT_SIZE,
    arc::FileNodeInfo,
    preferences::{ApplicationPreferences, IntegerDisplayFormat},
};

pub struct FileDetailsPanel {
    file: Entity<Option<FileNodeInfo>>,
    shared_file_list: Entity<ListState<SharedFilesListDelegate>>,
}

impl FileDetailsPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let file = cx.new(|_cx| None);

        let shared_file_list =
            cx.new(|cx| ListState::new(SharedFilesListDelegate::default(), window, cx));

        Self {
            file,
            shared_file_list,
        }
    }

    pub fn update_file(
        &mut self,
        file: FileNodeInfo,
        shared_files: Vec<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.file.write(cx, Some(file));
        self.shared_file_list.update(cx, |this, cx| {
            this.delegate_mut().items = shared_files;
            cx.notify();
        });
    }
}

impl Render for FileDetailsPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // TODO: how often should this be rerendering?

        // TODO: avoid string cloning?
        let display_format = cx.global::<ApplicationPreferences>().display_format;

        if let Some(file) = self.file.read(cx) {
            v_flex()
                .text_size(TEXT_SIZE)
                .size_full()
                .gap(px(10.0))
                .p_5()
                .child(
                    h_flex()
                        .gap(px(10.0))
                        .child(Icon::new(IconName::FolderClosed).large())
                        .child(div().text_lg().child(file.name().to_string())),
                )
                .child(file.path().to_string())
                .child(match file {
                    FileNodeInfo::Folder { .. } => div().into_any_element(),
                    FileNodeInfo::File {
                        offset,
                        description,
                        is_compressed,
                        is_regional,
                        is_localized,
                        compressed_size,
                        decompressed_size,
                        ..
                    } => {
                        let mut compressed_size_text = file.format_compressed_size(display_format);
                        if display_format == IntegerDisplayFormat::Decimal {
                            compressed_size_text =
                                format!("{compressed_size_text} ({compressed_size} bytes)");
                        }

                        let mut decompressed_size_text =
                            file.format_decompressed_size(display_format);
                        if display_format == IntegerDisplayFormat::Decimal {
                            decompressed_size_text =
                                format!("{decompressed_size_text} ({decompressed_size} bytes)");
                        }

                        div()
                            .grid()
                            .grid_cols(2)
                            .child("Description")
                            .child(description.clone())
                            .child("Offset")
                            .child(offset.to_string())
                            .child("Compressed")
                            .child(if *is_compressed { "True" } else { "False" })
                            .when(*is_compressed, |this| {
                                this.child("Compressed Size").child(compressed_size_text)
                            })
                            .child(if *is_compressed {
                                "Decompressed Size"
                            } else {
                                "Size"
                            })
                            .child(decompressed_size_text)
                            .when(*is_regional, |this| {
                                this.child(
                                    h_flex()
                                        .gap(px(10.0))
                                        .child(Icon::new(IconName::Globe))
                                        .child("Regional"),
                                )
                                .child("True")
                            })
                            .when(*is_localized, |this| this.child("Localized").child("True"))
                            .into_any_element()
                    }
                })
                .when(file.is_shared(), |this| {
                    let count = self.shared_file_list.read(cx).delegate().items.len();
                    this.child(
                        h_flex()
                            .gap(px(10.0))
                            .child(Icon::new(IconName::Link))
                            .child(format!("Shared with the following {count} files")),
                    )
                    // TODO: always show scroll bars if needed and not just on hover
                    .child(List::new(&self.shared_file_list).max_h(px(250.0)))
                })
        } else {
            div()
        }
    }
}

#[derive(Default)]
struct SharedFilesListDelegate {
    items: Vec<SharedString>,
    selected_index: Option<IndexPath>,
}

impl ListDelegate for SharedFilesListDelegate {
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
        self.items.get(ix.row).map(|item| {
            ListItem::new(ix)
                .child(Label::new(item).text_sm().truncate())
                .selected(Some(ix) == self.selected_index)
        })
    }

    fn set_selected_index(
        &mut self,
        ix: Option<IndexPath>,
        _window: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) {
        self.selected_index = ix;
        cx.notify();
    }
}
