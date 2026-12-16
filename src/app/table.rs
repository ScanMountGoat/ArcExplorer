use gpui_kit::{
    App, Bounds, Entity, Pixels, Window,
    assets::IconName,
    base::h_flex,
    component::{
        Icon,
        menu::PopupMenu,
        table::{Column, ColumnSort, TableDelegate, TableState},
    },
    div,
    prelude::*,
    px,
};

use crate::{
    app::{Application, TableExtractFile, TableOpenParentFolder},
    arc::FileNodeInfo,
    preferences::ApplicationPreferences,
};

pub struct ArcFilesTableDelegate {
    pub files: Vec<FileNodeInfo>,
    pub columns: Vec<Column>,
    pub column_to_sort: Option<(usize, ColumnSort)>,
    pub enable_sorting: bool,
}

impl ArcFilesTableDelegate {
    pub fn new(files: Vec<FileNodeInfo>) -> Self {
        Self {
            files,
            columns: vec![
                Column::new("name", "Name").sortable(),
                Column::new("description", "Description")
                    .width(px(200.0))
                    .sortable(),
                Column::new("compressed_size", "Compressed Size")
                    .width(px(200.0))
                    .sortable(),
                Column::new("decompressed_size", "Decompressed Size")
                    .width(px(200.0))
                    .sortable(),
            ],
            column_to_sort: None,
            enable_sorting: true,
        }
    }

    pub fn apply_sort(&mut self) {
        if !self.enable_sorting {
            return;
        }
        if let Some((column_index, sort)) = self.column_to_sort {
            match self.columns[column_index].key.as_ref() {
                "name" => match sort {
                    // Use alphabetical order by default for a consistent ordering.
                    ColumnSort::Default => {
                        self.files.sort_by(|a, b| a.name().cmp(b.name()));
                    }
                    ColumnSort::Ascending => {
                        self.files.sort_by(|a, b| a.name().cmp(b.name()));
                    }
                    ColumnSort::Descending => {
                        self.files.sort_by(|a, b| b.name().cmp(a.name()));
                    }
                },
                "description" => match sort {
                    ColumnSort::Default => {
                        self.files.sort_by(|a, b| a.name().cmp(b.name()));
                    }
                    ColumnSort::Ascending => {
                        self.files
                            .sort_by(|a, b| a.description().cmp(b.description()));
                    }
                    ColumnSort::Descending => {
                        self.files
                            .sort_by(|a, b| b.description().cmp(a.description()));
                    }
                },
                "compressed_size" => match sort {
                    ColumnSort::Default => {
                        self.files.sort_by(|a, b| a.name().cmp(b.name()));
                    }
                    ColumnSort::Ascending => {
                        self.files.sort_by_key(|a| a.compressed_size());
                    }
                    ColumnSort::Descending => {
                        self.files
                            .sort_by_key(|a| std::cmp::Reverse(a.compressed_size()));
                    }
                },
                "decompressed_size" => match sort {
                    ColumnSort::Default => {
                        self.files.sort_by(|a, b| a.name().cmp(b.name()));
                    }
                    ColumnSort::Ascending => {
                        self.files.sort_by_key(|a| a.decompressed_size());
                    }
                    ColumnSort::Descending => self
                        .files
                        .sort_by_key(|a| std::cmp::Reverse(a.decompressed_size())),
                },
                _ => {
                    // Use alphabetical order by default for a consistent ordering.
                    self.files.sort_by(|a, b| a.name().cmp(b.name()));
                }
            }
        } else {
            // Use alphabetical order by default for a consistent ordering.
            self.files.sort_by(|a, b| a.name().cmp(b.name()));
        }
    }
}

impl TableDelegate for ArcFilesTableDelegate {
    fn columns_count(&self, _cx: &App) -> usize {
        self.columns.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.files.len()
    }

    fn column(&self, col_ix: usize, _: &App) -> Column {
        let mut col = self.columns[col_ix].clone();

        // Preserve the sorting in case the columns are refreshed.
        if let Some((col_sort_index, sort)) = self.column_to_sort
            && col_sort_index == col_ix
        {
            col = match sort {
                ColumnSort::Default => col,
                ColumnSort::Ascending => col.ascending(),
                ColumnSort::Descending => col.descending(),
            };
        }

        col
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let row = &self.files[row_ix];
        let col = &self.columns[col_ix];

        let display_format = cx.global::<ApplicationPreferences>().display_format;

        match col.key.as_ref() {
            "name" => h_flex()
                .gap(px(10.0))
                .child(Icon::new(match row {
                    FileNodeInfo::Folder { .. } => IconName::FolderClosed,
                    FileNodeInfo::File { .. } => IconName::File,
                }))
                .child(row.name().to_string())
                .when(row.is_regional(), |this| {
                    this.child(Icon::new(IconName::Globe))
                })
                .when(row.is_shared(), |this| {
                    this.child(Icon::new(IconName::Link))
                })
                .into_any_element(),
            "description" => row.description().to_string().into_any_element(),
            "compressed_size" => div()
                .child(row.format_compressed_size(display_format))
                .text_right()
                .into_any_element(),
            "decompressed_size" => div()
                .child(row.format_decompressed_size(display_format))
                .text_right()
                .into_any_element(),
            _ => div().into_any_element(),
        }
    }

    fn render_empty(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        div()
    }

    fn perform_sort(
        &mut self,
        col_ix: usize,
        sort: ColumnSort,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) {
        self.column_to_sort = match sort {
            ColumnSort::Default => None,
            ColumnSort::Ascending => Some((col_ix, sort)),
            ColumnSort::Descending => Some((col_ix, sort)),
        };
        self.apply_sort();
        cx.notify();
    }

    fn context_menu(
        &mut self,
        _row_ix: usize,
        menu: PopupMenu,
        _window: &mut Window,
        _cx: &mut Context<TableState<Self>>,
    ) -> PopupMenu {
        // TODO: "Extract Files" if folder?
        menu.menu("Extract File", Box::new(TableExtractFile))
            .menu("Open Parent Folder", Box::new(TableOpenParentFolder))
    }
}

pub fn update_table_column_sizes(
    table: Entity<TableState<ArcFilesTableDelegate>>,
    child_bounds: Vec<Bounds<Pixels>>,
    cx: &mut Context<Application>,
) {
    // Compute the size of the table before it is rendered.
    let table_width = child_bounds[0].size.width;
    let delegate = table.read(cx).delegate();

    let column_widths: Pixels = delegate.columns.iter().skip(1).map(|col| col.width).sum();
    let remaining = table_width - column_widths;

    // Datatable doesn't support responsive layouts like table.
    // Make the name column fill the remaining space.
    table.update(cx, |state, cx| {
        if let Some(last_col) = state.delegate_mut().columns.first_mut() {
            last_col.width = remaining;
            state.refresh(cx);
            // The data needs to be sorted again after refreshing columns.
            state.delegate_mut().apply_sort();
        }
    });
}
