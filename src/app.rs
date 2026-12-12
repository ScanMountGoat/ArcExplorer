use std::{
    borrow::Cow,
    sync::{Arc, LazyLock},
};

use directories::ProjectDirs;
use gpui_kit::{
    App, AssetSource, Bounds, Entity, Focusable, KeyBinding, MouseButton, NavigationDirection,
    Pixels, Result, SharedString, Subscription, TitlebarOptions, Window, WindowBounds, WindowKind,
    WindowOptions, actions,
    assets::{Assets, IconName, icon_assets},
    base::{
        FocusableExt, IndexPath, h_flex, h_resizable, input::InputBaseState, resizable_panel,
        v_flex,
    },
    component::{
        ActiveTheme, Icon,
        button::{Button, ButtonVariants},
        input::{Input, InputEvent, InputMode, InputState},
        menu::DropdownMenu,
        select::{Select, SelectDelegate, SelectEvent, SelectItem, SelectState},
        status_bar::StatusBar,
        table::{DataTable, TableEvent, TableState},
    },
    div, open_window,
    prelude::*,
    px, size,
};
use rfd::AsyncFileDialog;
use smash_arc::Hash40;
use strum::IntoEnumIterator;
use tracing::error;

use crate::{
    app::{
        connect::{ConnectToArcInfo, ConnectToArcWindow},
        details::FileDetailsPanel,
        log::LogWindow,
        path_bar::{PathBar, PathBarEvent},
        preferences::PreferencesWindow,
        table::{ArcFilesTableDelegate, update_table_column_sizes},
    },
    arc::{
        ArcData, FileNodeInfo, ROOT_PATH, arc_file_count, arc_version, load_files, normalize_path,
        search_arc,
    },
    preferences::ApplicationPreferences,
};

mod connect;
mod details;
mod log;
mod path_bar;
mod preferences;
mod table;

// Text size is set per component instead of globally to avoid messing up layouts.
const TEXT_SIZE: Pixels = px(14.0);

// Add any extra Lucide icons not included in the base icon set.
icon_assets!(ExtraIcons, [Link]);

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(bytes) = ExtraIcons.load(path)? {
            return Ok(Some(bytes));
        }
        Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = Assets.list(path)?;
        paths.extend(ExtraIcons.list(path)?);
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}

pub static PROJECT_DIR: LazyLock<ProjectDirs> = LazyLock::new(|| {
    // TODO: Avoid unwrap.
    ProjectDirs::from("", "", "ArcExplorer").unwrap()
});

pub fn application_directory() -> std::path::PathBuf {
    // TODO: Find a better way to strip the /data on Windows.
    let data_local_dir = PROJECT_DIR.data_local_dir();
    if data_local_dir.ends_with("data") {
        data_local_dir.parent().unwrap_or(data_local_dir).to_owned()
    } else {
        data_local_dir.to_owned()
    }
}

#[derive(Debug, Clone)]
struct ArcRegion(smash_arc::Region);

impl SelectItem for ArcRegion {
    type Value = smash_arc::Region;

    fn title(&self) -> SharedString {
        match self.0 {
            smash_arc::Region::None => "None".into(),
            smash_arc::Region::Japanese => "Japanese".into(),
            smash_arc::Region::UsEnglish => "English (US)".into(),
            smash_arc::Region::UsFrench => "French (US)".into(),
            smash_arc::Region::UsSpanish => "Spanish (US)".into(),
            smash_arc::Region::EuEnglish => "English (EU)".into(),
            smash_arc::Region::EuFrench => "French (EU)".into(),
            smash_arc::Region::EuSpanish => "Spanish (EU)".into(),
            smash_arc::Region::EuGerman => "German (EU)".into(),
            smash_arc::Region::EuDutch => "Dutch (EU)".into(),
            smash_arc::Region::EuItalian => "Italian (EU)".into(),
            smash_arc::Region::EuRussian => "Russian (EU)".into(),
            smash_arc::Region::Korean => "Korean".into(),
            smash_arc::Region::ChinaChinese => "Chinese (China)".into(),
            smash_arc::Region::TaiwanChinese => "Chinese (Taiwan)".into(),
        }
    }

    fn value(&self) -> &Self::Value {
        &self.0
    }
}

actions!(
    arc_explorer,
    [
        OpenArc,
        ConnectToArc,
        Extract,
        ExtractAll,
        OpenPreferences,
        TableEnterFolder,
        TableExitFolder,
        TableExtractFile,
        TableOpenParentFolder,
        Quit
    ]
);

pub struct Application {
    // Use Arc<T> for read-only access from background threads.
    arc: Entity<Option<Arc<ArcData>>>,

    path_bar: Entity<PathBar>,

    details_panel: Entity<FileDetailsPanel>,

    table: Entity<TableState<ArcFilesTableDelegate>>,
    region_select: Entity<SelectState<Vec<ArcRegion>>>,
    search_input: Entity<InputBaseState<InputMode>>,

    _subscriptions: Vec<Subscription>,
}

impl Application {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // TODO: where should hashes be loaded?
        // TODO: load hashes from a separate thread?
        // TODO: download hashes or hash update

        let data_local_dir = application_directory();
        let start = std::time::Instant::now();
        Hash40::set_global_labels_file(data_local_dir.join("Hashes.txt")).unwrap();
        println!("Load hashes: {:?}", start.elapsed());

        let region = cx.global::<ApplicationPreferences>().arc_region;
        let arc_startup_location = cx
            .global::<ApplicationPreferences>()
            .arc_startup_location
            .clone();

        let start = std::time::Instant::now();
        let arc = cx.new(|_cx| {
            arc_startup_location
                .as_ref()
                .and_then(|path| match ArcData::from_path(path, region) {
                    Ok(arc) => Some(Arc::new(arc)),
                    Err(e) => {
                        error!("Failed to open ARC file {path}: {e}");
                        None
                    }
                })
        });
        println!("Load ARC: {:?}", start.elapsed());

        initialize_keybindings(cx);

        let files = arc
            .read(cx)
            .as_ref()
            .and_then(|arc| load_files(&arc.arc, ROOT_PATH, true, region))
            .unwrap_or_default();

        let delegate = ArcFilesTableDelegate::new(files);
        let table = cx.new(|cx| {
            // Update the table when any preferences change like display format.
            // TODO: store this subscription?
            cx.observe_global::<ApplicationPreferences>(|_, cx| {
                cx.notify();
            })
            .detach();

            TableState::new(delegate, window, cx)
                .sortable(true)
                .col_movable(false)
                .col_resizable(false)
                .row_selectable(true)
                .col_selectable(false)
                .cell_selectable(false)
        });
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("Search ARC"));

        let search_input_sub =
            cx.subscribe_in(&search_input, window, |this, state, event, window, cx| {
                if let InputEvent::Change = event {
                    let search_term = state.read(cx).value();
                    if !search_term.is_empty() {
                        this.search_files(search_term.as_str(), cx);
                    } else {
                        // No search term should restore the files prior to searching.
                        let folder_path = this.path_bar.read(cx).path().to_string();
                        this.change_folder(cx, window, folder_path.clone());
                    }
                }
            });

        let table_sub = cx.subscribe_in(&table, window, |this, table, event, window, cx| {
            match event {
                TableEvent::SelectRow(index) => {
                    let delegate = table.read(cx).delegate();
                    if let Some(file) = delegate.files.get(*index).cloned() {
                        let region = cx.global::<ApplicationPreferences>().arc_region;

                        // TODO: Just load this when loading the file itself?
                        let shared_files = this
                            .arc
                            .read(cx)
                            .as_ref()
                            .map(|arc| file.shared_files(arc, region))
                            .unwrap_or_default();

                        this.details_panel.update(cx, |this, cx| {
                            this.update_file(file, shared_files, cx);
                            cx.notify();
                        });

                        cx.notify();
                    }
                }
                TableEvent::DoubleClickedRow(index) => {
                    // Load the files from the selected folder.
                    // TODO: make this async?
                    let delegate = table.read(cx).delegate();
                    // Check the type to avoid trying to enter files.
                    if let Some(file) = delegate.files.get(*index)
                        && let FileNodeInfo::Folder { path, .. } = file
                    {
                        let clicked_path = path.to_string();
                        this.change_folder(cx, window, clicked_path);
                    }
                }
                _ => (),
            }
        });

        let region_select = cx.new(|cx| -> SelectState<Vec<ArcRegion>> {
            let regions = vec![
                ArcRegion(smash_arc::Region::Japanese),
                ArcRegion(smash_arc::Region::UsEnglish),
                ArcRegion(smash_arc::Region::UsFrench),
                ArcRegion(smash_arc::Region::UsSpanish),
                ArcRegion(smash_arc::Region::EuEnglish),
                ArcRegion(smash_arc::Region::EuFrench),
                ArcRegion(smash_arc::Region::EuSpanish),
                ArcRegion(smash_arc::Region::EuGerman),
                ArcRegion(smash_arc::Region::EuDutch),
                ArcRegion(smash_arc::Region::EuItalian),
                ArcRegion(smash_arc::Region::EuRussian),
                ArcRegion(smash_arc::Region::Korean),
                ArcRegion(smash_arc::Region::ChinaChinese),
                ArcRegion(smash_arc::Region::TaiwanChinese),
            ];
            let selected = region;
            let selected_index = regions.iter().position(|r| r.0 == selected).unwrap_or(1);
            SelectState::new(regions, Some(IndexPath::new(selected_index)), window, cx)
        });
        let region_select_sub = cx.subscribe(&region_select, |_this, _select, event, cx| {
            if let SelectEvent::Confirm(Some(value)) = event {
                cx.update_global(|state: &mut ApplicationPreferences, _cx| {
                    state.arc_region = *value;
                });
            }
        });

        let details_panel = cx.new(|cx| FileDetailsPanel::new(window, cx));

        let path_bar = cx.new(|cx| PathBar::new("".into(), window, cx));

        // Subscribe to a custom event since cx.notify() is also used for visual changes.
        let path_bar_sub = cx.subscribe(&path_bar, |this, _emitter, event: &PathBarEvent, cx| {
            // Load new files if the path bar path changes.
            this.table.update(cx, |state, cx| {
                let PathBarEvent::Changed { old_path, new_path } = event;

                // TODO: is loading no files on invalid paths the most reasonable behavior?
                // TODO: visual error indication if no entry for path?
                let preferences = cx.global::<ApplicationPreferences>();

                let cleaned_path = normalize_path(new_path);
                let new_files = this
                    .arc
                    .read(cx)
                    .as_ref()
                    .and_then(|arc| {
                        load_files(
                            &arc.arc,
                            cleaned_path.as_str(),
                            preferences.merge_trailing_slash,
                            preferences.arc_region,
                        )
                    })
                    .unwrap_or_default();

                state.delegate_mut().files = new_files;
                state.delegate_mut().apply_sort();

                if old_path != new_path {
                    // Default to the first row since the previous folder selection may not be valid.
                    let mut row_to_select = 0;
                    for (i, row) in state.delegate().files.iter().enumerate() {
                        if row.path() == old_path.as_str() {
                            // Select the previous folder in the current one for easier navigation.
                            row_to_select = i;
                            break;
                        }
                    }
                    state.set_selected_row(row_to_select, cx);
                    state.scroll_to_row(row_to_select, cx);
                }
                cx.notify();
            });
        });

        Self {
            arc,
            path_bar,
            details_panel,
            table,
            region_select,
            search_input,
            _subscriptions: vec![table_sub, search_input_sub, region_select_sub, path_bar_sub],
        }
    }

    fn change_folder(
        &mut self,
        cx: &mut Context<Application>,
        _window: &mut Window,
        folder_path: String,
    ) {
        self.path_bar.update(cx, |state, cx| {
            state.set_path(folder_path.clone().into(), cx);
        });
    }

    fn search_files(&mut self, search_term: &str, cx: &mut Context<Application>) {
        // TODO: does this need to be debounced and/or made async?

        if let Some(arc) = self.arc.read(cx).as_ref() {
            let start = std::time::Instant::now();
            let region = cx.global::<ApplicationPreferences>().arc_region;
            let new_files = search_arc(&arc.arc, &arc.search_cache, search_term, region);
            println!("Search: {:?}", start.elapsed());

            self.table.update(cx, |state, cx| {
                // TODO: how does this work with sorting?
                state.delegate_mut().files = new_files;
                cx.notify();
            });

            cx.notify();
        }
    }

    fn exit_folder(&mut self, window: &mut Window, cx: &mut Context<'_, Application>) {
        // Change to the parent folder.
        let current_path = self.path_bar.read(cx).path().to_string();
        if let Some(parent) = std::path::Path::new(&current_path).parent()
            && !parent.is_empty()
        {
            let new_folder = parent.to_string_lossy().to_string();
            self.change_folder(cx, window, new_folder);
        } else {
            self.change_folder(cx, window, ROOT_PATH.to_string());
        }
    }

    fn on_action_open_arc(&mut self, _: &OpenArc, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            // Await the native OS file picker without blocking the UI thread
            let file_handle = AsyncFileDialog::new()
                .set_title("Open")
                .add_filter("ARC", &["arc"])
                .pick_file()
                .await;

            if let Some(handle) = file_handle {
                let path = handle.path().to_path_buf();

                // Update view state back on the UI context and notify for re-render
                this.update_in(cx, |view, window, cx| {
                    let region = cx.global::<ApplicationPreferences>().arc_region;
                    match ArcData::from_path(&path, region) {
                        Ok(new_arc) => {
                            view.arc.write(cx, Some(Arc::new(new_arc)));
                            view.change_folder(cx, window, ROOT_PATH.to_string());
                            cx.notify();
                        }
                        Err(e) => error!("Failed to open ARC file {}: {e}", path.display()),
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    fn on_action_connect_to_arc(
        &mut self,
        _: &ConnectToArc,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // TODO: closing parent window should close this window too
        let bounds = Bounds::centered(None, size(px(500.0), px(150.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("Connect to ARC".into()),
                ..Default::default()
            }),
            kind: WindowKind::Dialog,
            ..Default::default()
        };
        let (_, child_window) = open_window(options, cx, |window, cx| {
            cx.new(|cx| ConnectToArcWindow::new(window, cx))
        })
        .unwrap();

        cx.subscribe_in(
            &child_window,
            window,
            |this, _, event: &ConnectToArcInfo, window, cx| {
                // Update view state back on the UI context and notify for re-render
                let region = cx.global::<ApplicationPreferences>().arc_region;
                let ip = event.ip_address.as_str();
                match ArcData::from_ip_address(ip, region) {
                    Ok(new_arc) => {
                        // TODO: save IP address to preferences if enabled

                        this.arc.write(cx, Some(Arc::new(new_arc)));
                        this.change_folder(cx, window, ROOT_PATH.to_string());
                        cx.notify();
                    }
                    Err(e) => error!("Failed to connect to ARC file at address {ip}: {e}"),
                }
            },
        )
        .detach();
    }

    fn on_action_open_preferences(
        &mut self,
        _: &OpenPreferences,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let bounds = Bounds::centered(None, size(px(700.0), px(500.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("Preferences".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        open_window(options, cx, |window, cx| {
            window.on_window_should_close(cx, |_window, cx| {
                save_preferences_json(cx);
                true
            });
            cx.new(|cx| PreferencesWindow::new(window, cx))
        })
        .unwrap();
    }

    fn on_action_table_enter_folder(
        &mut self,
        _: &TableEnterFolder,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = self.table.read(cx);
        if let Some(index) = state.selected_row()
            && let Some(file) = state.delegate().files.get(index)
        {
            // Check the type to avoid trying to enter files.
            if let FileNodeInfo::Folder { path, .. } = file {
                self.change_folder(cx, window, path.to_string());
            }
        }
    }

    fn on_action_table_exit_folder(
        &mut self,
        _: &TableExitFolder,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.exit_folder(window, cx);
    }

    fn on_action_extract_file(
        &mut self,
        _: &Extract,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = self.table.read(cx);
        if let Some(index) = state.selected_row()
            && let Some(file) = state.delegate().files.get(index)
        {
            let clicked_path = file.path();
            self.extract_file(clicked_path, cx);
        }
    }

    fn on_action_extract_all_files(
        &mut self,
        _: &ExtractAll,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let output_folder = cx
            .global::<ApplicationPreferences>()
            .extract_location
            .clone();
        let region = cx.global::<ApplicationPreferences>().arc_region;
        if let Some(arc) = self.arc.read(cx) {
            let arc = arc.clone();
            cx.background_spawn(async move {
                if let Err(e) = arc.extract_all_files(&output_folder, region) {
                    error!("Failed to extract all files: {e}");
                }
            })
            .detach();
        }
    }

    fn on_action_table_extract_file(
        &mut self,
        _: &TableExtractFile,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = self.table.read(cx);
        if let Some(index) = state.selected_row()
            && let Some(file) = state.delegate().files.get(index)
        {
            let clicked_path = file.path();
            self.extract_file(clicked_path, cx);
        }
    }

    fn extract_file(&mut self, file: &str, cx: &Context<Application>) {
        let output_folder = cx
            .global::<ApplicationPreferences>()
            .extract_location
            .clone();
        let region = cx.global::<ApplicationPreferences>().arc_region;
        let file = file.to_string();

        if let Some(arc) = self.arc.read(cx) {
            let arc = arc.clone();
            cx.background_spawn(async move {
                if let Err(e) = arc.extract_file(&output_folder, &file, region) {
                    error!("Failed to extract {file}: {e}");
                }
            })
            .detach();
        }
    }

    fn on_action_table_open_parent_folder(
        &mut self,
        _: &TableOpenParentFolder,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = self.table.read(cx);
        if let Some(index) = state.selected_row()
            && let Some(file) = state.delegate().files.get(index)
        {
            let clicked_path = file.path().to_string();
            if let Some(parent) = std::path::Path::new(&clicked_path).parent()
                && !parent.is_empty()
            {
                let new_folder = parent.to_string_lossy().to_string();
                self.change_folder(cx, window, new_folder);
            } else {
                self.change_folder(cx, window, ROOT_PATH.to_string());
            }
        }
    }
}

pub fn save_preferences_json(cx: &mut App) {
    let json = serde_json::to_string_pretty(cx.global::<ApplicationPreferences>()).unwrap();
    let output_path = application_directory().join("ApplicationPreferences.json");
    if let Err(e) = std::fs::write(output_path, json) {
        error!("Failed to save preferences: {e}");
    }
}

fn initialize_keybindings(cx: &mut Context<'_, Application>) {
    let is_mac = cx.platform_info().is_mac();
    // TODO: figure out how to make the key context work on datatable (focus issue?)
    cx.bind_keys([
        KeyBinding::new(if is_mac { "cmd-o" } else { "ctrl-o" }, OpenArc, None),
        KeyBinding::new("right", TableEnterFolder, None),
        KeyBinding::new("enter", TableEnterFolder, None),
        KeyBinding::new("cmd-down", TableEnterFolder, None),
        KeyBinding::new("left", TableExitFolder, None),
        KeyBinding::new("alt-up", TableExitFolder, None),
        KeyBinding::new("cmd-up", TableExitFolder, None),
    ]);
}

#[derive(IntoElement)]
struct ApplicationMenu;

impl RenderOnce for ApplicationMenu {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        h_flex()
            .child(
                Button::new("file")
                    .ghost()
                    .label("File")
                    .dropdown_menu(|menu, _window, _cx| {
                        menu.menu("Open Arc", Box::new(OpenArc))
                            .menu("Connect to Arc", Box::new(ConnectToArc))
                    }),
            )
            .child(
                Button::new("arc")
                    .ghost()
                    .label("Arc")
                    .dropdown_menu(|menu, _window, _cx| {
                        menu.menu("Extract Selected File/Folder", Box::new(Extract))
                            .menu("Extract All Files", Box::new(ExtractAll))
                    }),
            )
            .child(
                Button::new("settings")
                    .ghost()
                    .label("Settings")
                    .dropdown_menu(|menu, _window, _cx| {
                        menu.menu("Preferences", Box::new(OpenPreferences))
                    }),
            )
    }
}

pub fn styled_input<T>(
    id: &'static str,
    input: &Entity<InputBaseState<InputMode>>,
    window: &mut Window,
    cx: &mut Context<T>,
) -> impl IntoElement {
    let is_focused = input.read(cx).focus_handle(cx).is_focused(window);
    let border_color = if is_focused {
        cx.theme().ring
    } else {
        cx.theme().input
    };

    div()
        .id(id)
        .border_1()
        .size_full()
        .border_color(border_color)
        .hover(|style| style.border_color(cx.theme().ring))
        .child(Input::new(input).appearance(false))
}

fn styled_select<T, D>(
    id: &'static str,
    select: &Entity<SelectState<D>>,
    window: &mut Window,
    cx: &mut Context<T>,
) -> impl IntoElement
where
    D: SelectDelegate,
{
    let is_focused = select.read(cx).focus_handle(cx).is_focused(window);
    let border_color = if is_focused {
        cx.theme().ring
    } else {
        cx.theme().input
    };

    div()
        .id(id)
        .border_1()
        .size_full()
        .border_color(border_color)
        .hover(|style| style.border_color(cx.theme().ring))
        .child(Select::new(select).appearance(false))
}

fn search_input<T>(
    id: &'static str,
    input: &Entity<InputBaseState<InputMode>>,
    window: &mut Window,
    cx: &mut Context<T>,
) -> impl IntoElement {
    let is_focused = input.read(cx).focus_handle(cx).is_focused(window);
    let border_color = if is_focused {
        cx.theme().ring
    } else {
        cx.theme().input
    };

    div()
        .id(id)
        .border_1()
        .size_full()
        .border_color(border_color)
        .hover(|style| style.border_color(cx.theme().ring))
        .child(
            Input::new(input)
                .appearance(false)
                .suffix(Icon::new(IconName::Search)),
        )
}

impl Render for Application {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .text_size(TEXT_SIZE)
            .on_action(cx.listener(Self::on_action_open_arc))
            .on_action(cx.listener(Self::on_action_connect_to_arc))
            .on_action(cx.listener(Self::on_action_open_preferences))
            .on_action(cx.listener(Self::on_action_extract_file))
            .on_action(cx.listener(Self::on_action_extract_all_files))
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|this, _, window, cx| {
                    this.exit_folder(window, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|_this, _, _window, _cx| {
                    // TODO: store history for paths?
                }),
            )
            .child(ApplicationMenu)
            .child(
                h_resizable("main-layout")
                    .child(
                        resizable_panel().child(
                            v_flex()
                                .size_full()
                                .gap(px(10.0))
                                .p_5()
                                .child(
                                    h_flex()
                                        .w_full()
                                        .justify_end()
                                        .gap(px(10.0))
                                        .child("ARC Region")
                                        .child(div().w_40().child(styled_select(
                                            "region-select",
                                            &self.region_select,
                                            window,
                                            cx,
                                        )))
                                        .child(div().w_40().child(search_input(
                                            "search-input",
                                            &self.search_input,
                                            window,
                                            cx,
                                        ))),
                                )
                                .child(
                                    h_flex()
                                        .w_full()
                                        .gap(px(10.0))
                                        .child(self.path_bar.clone())
                                        .child(
                                            // TODO: set border color on hover
                                            Button::new("Exit Folder")
                                                .label("Exit Folder")
                                                .secondary()
                                                .border_1()
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.exit_folder(window, cx);
                                                })),
                                        ),
                                )
                                .child(
                                    div()
                                        .size_full()
                                        .on_children_prepainted(cx.processor(
                                            |this,
                                             child_bounds: Vec<Bounds<Pixels>>,
                                             _window,
                                             cx| {
                                                // Use a workaround to compute a responsive layout.
                                                update_table_column_sizes(
                                                    this.table.clone(),
                                                    child_bounds,
                                                    cx,
                                                );
                                            },
                                        ))
                                        .on_action(cx.listener(Self::on_action_table_enter_folder))
                                        .on_action(cx.listener(Self::on_action_table_exit_folder))
                                        .on_action(cx.listener(Self::on_action_table_extract_file))
                                        .on_action(
                                            cx.listener(Self::on_action_table_open_parent_folder),
                                        )
                                        .child(DataTable::new(&self.table).focus_ring(false)),
                                ),
                        ),
                    )
                    .child(
                        resizable_panel()
                            .w(px(600.0))
                            .child(self.details_panel.clone()),
                    ),
            )
            .child(
                StatusBar::new()
                    .text_base()
                    .text_color(cx.theme().foreground)
                    .left(
                        h_flex()
                            .gap(px(10.0))
                            .when(self.arc.read(cx).is_some(), |this| {
                                this.child(format!(
                                    "Path: {:?}",
                                    self.arc
                                        .read(cx)
                                        .as_ref()
                                        .map(|arc| arc.file_path.clone())
                                        .unwrap_or_default()
                                ))
                                .child(format!(
                                    "Version: {:?}",
                                    self.arc
                                        .read(cx)
                                        .as_ref()
                                        .map(|arc| arc_version(&arc.arc))
                                        .unwrap_or_default()
                                ))
                                .child(format!(
                                    "File Count: {:?}",
                                    self.arc
                                        .read(cx)
                                        .as_ref()
                                        .map(|arc| arc_file_count(&arc.arc))
                                        .unwrap_or_default()
                                ))
                            }),
                    )
                    // TODO: hide if no logs
                    .right(
                        Button::new("open-logs")
                            // TODO: only show errors in application log
                            // TODO: 1 Error, 2 Errors, ...
                            .label("2 Errors")
                            .secondary()
                            .icon(IconName::TriangleAlert)
                            .on_click(|_, _window, cx| {
                                let bounds = Bounds::centered(None, size(px(700.0), px(500.0)), cx);
                                let options = WindowOptions {
                                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                                    titlebar: Some(TitlebarOptions {
                                        title: Some("Application Log".into()),
                                        ..Default::default()
                                    }),
                                    ..Default::default()
                                };
                                open_window(options, cx, |window, cx| {
                                    window.on_window_should_close(cx, |_window, cx| {
                                        save_preferences_json(cx);
                                        true
                                    });
                                    cx.new(|cx| LogWindow::new(window, cx))
                                })
                                .unwrap();
                            }),
                    ),
            )
    }
}

// TODO: hash update window using connect to arc as a reference.

#[derive(Clone)]
struct EnumSelectItem<T>(T);

impl<T> SelectItem for EnumSelectItem<T>
where
    T: PartialEq + Clone + std::fmt::Display,
{
    type Value = T;

    fn title(&self) -> SharedString {
        self.0.to_string().into()
    }

    fn value(&self) -> &Self::Value {
        &self.0
    }
}

fn enum_select_state<T>(
    initial_value: T,
    window: &mut Window,
    cx: &mut Context<'_, SelectState<Vec<EnumSelectItem<T>>>>,
) -> SelectState<Vec<EnumSelectItem<T>>>
where
    T: PartialEq + Clone + IntoEnumIterator + std::fmt::Display,
{
    let variants = T::iter().map(EnumSelectItem).collect();
    let index = T::iter()
        .position(|f| f == initial_value)
        .unwrap_or_default();
    SelectState::new(variants, Some(IndexPath::new(index)), window, cx)
}
