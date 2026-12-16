use std::{
    borrow::Cow,
    sync::{Arc, LazyLock},
};

use async_channel::Receiver;
use async_compat::CompatExt;
use directories::ProjectDirs;
use gpui_kit::{
    AnyWindowHandle, App, AssetSource, AsyncApp, Bounds, Entity, Focusable, Global, Image,
    ImageFormat, IntoElement, KeyBinding, MouseButton, NavigationDirection, Pixels, Result,
    SharedString, Subscription, TitlebarOptions, WeakEntity, Window, WindowBounds, WindowKind,
    WindowOptions, actions,
    assets::{Assets, IconName, icon_assets},
    base::{
        FocusableExt, IndexPath, h_flex, h_resizable, input::InputBaseState, resizable_panel,
        v_flex,
    },
    component::{
        ActiveTheme, Icon, TitleBar,
        button::{Button, ButtonVariants},
        input::{Input, InputEvent, InputMode, InputState},
        list::ListState,
        menu::DropdownMenu,
        progress::Progress,
        select::{Select, SelectDelegate, SelectEvent, SelectItem, SelectState},
        status_bar::StatusBar,
        table::{DataTable, TableEvent, TableState},
    },
    div, img, open_window,
    prelude::*,
    px, size,
};
use rfd::AsyncFileDialog;
use smash_arc::{Hash40, HashLabels};
use strum::IntoEnumIterator;
use tracing::{error, info};

use crate::{
    app::{
        connect::{ConnectToArcInfo, ConnectToArcWindow},
        details::FileDetailsPanel,
        hash_update::HashUpdateWindow,
        log::{LogListDelegate, LogWindow},
        path_bar::{PathBar, PathBarEvent},
        preferences::PreferencesWindow,
        table::{ArcFilesTableDelegate, update_table_column_sizes},
        update::UpdateWindow,
    },
    arc::{
        ArcData, FileNodeInfo, ROOT_PATH, arc_file_count, arc_version, load_files, normalize_path,
        search_arc,
    },
    hash_update::finder_newer_hashes_commit,
    preferences::ApplicationPreferences,
    update::check_for_updates,
};

pub mod connect;
pub mod details;
pub mod hash_update;
pub mod log;
pub mod path_bar;
pub mod preferences;
pub mod table;
pub mod update;

// Text size is set per component instead of globally to avoid messing up layouts.
// This is necessary for the custom titlebar to have the correct layout.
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

pub fn hashes_path() -> std::path::PathBuf {
    application_directory().join("Hashes.txt")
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

#[derive(Default)]
struct WindowHandles {
    preferences: Option<AnyWindowHandle>,
}

impl Global for WindowHandles {}

pub struct Application {
    // Use Arc<T> for read-only access from background threads.
    arc: Entity<Option<Arc<ArcData>>>,

    path_bar: Entity<PathBar>,

    details_panel: Entity<FileDetailsPanel>,

    log_list: Entity<ListState<LogListDelegate>>,

    table: Entity<TableState<ArcFilesTableDelegate>>,
    region_select: Entity<SelectState<Vec<ArcRegion>>>,
    search_input: Entity<InputBaseState<InputMode>>,

    application_logo: Arc<Image>,

    is_running_task: bool,
    status_message: SharedString,

    _subscriptions: Vec<Subscription>,
}

impl Application {
    pub fn new(window: &mut Window, cx: &mut Context<Self>, rx: Receiver<String>) -> Self {
        // Connect logging before performing any operations.
        let log_list =
            cx.new(|cx| ListState::new(LogListDelegate::default(), window, cx).selectable(false));
        drain_logs_into_log_list(cx, rx);

        // This needs to be set before any windows are created.
        cx.set_global(WindowHandles::default());

        update_hashes(cx);
        update_application(cx);

        set_global_hashes();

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
                    Ok(arc) => {
                        info!(
                            "Loaded ARC from startup path {path} in {:?}",
                            start.elapsed()
                        );
                        Some(Arc::new(arc))
                    }
                    Err(e) => {
                        error!("Failed to open ARC file {path}: {e:?}");
                        None
                    }
                })
        });

        initialize_keybindings(cx);

        let files = arc
            .read(cx)
            .as_ref()
            .and_then(|arc| load_files(&arc.arc, ROOT_PATH, true, region))
            .unwrap_or_default();

        let delegate = ArcFilesTableDelegate::new(files);
        let table = cx.new(|cx| {
            // Update the table when any preferences change like display format.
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

        let search_input_sub = cx.subscribe(&search_input, |this, state, event, cx| {
            if let InputEvent::Change = event {
                let search_term = state.read(cx).value();
                if !search_term.is_empty() {
                    this.search_files(search_term.as_str(), cx);
                } else {
                    // No search term should restore the files prior to searching.
                    let folder_path = this.path_bar.read(cx).path().to_string();
                    this.change_folder(cx, folder_path.clone());
                    // This is needed since the path is already set.
                    this.load_folder(&folder_path, &folder_path, cx);
                    this.table.update(cx, |state, cx| {
                        // Search conflicts with sorting, so only enable sorting when search is done.
                        state.delegate_mut().enable_sorting = true;
                        state.delegate_mut().apply_sort();
                        cx.notify();
                    })
                }
            }
        });

        let table_sub = cx.subscribe(&table, |this, table, event, cx| {
            match event {
                TableEvent::SelectRow(index) => {
                    let delegate = table.read(cx).delegate();
                    if let Some(file) = delegate.files.get(*index).cloned() {
                        let region = cx.global::<ApplicationPreferences>().arc_region;

                        // Lazily load any data that might be slow enough to cause stutters.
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
                    let delegate = table.read(cx).delegate();
                    // Check the type to avoid trying to enter files.
                    if let Some(file) = delegate.files.get(*index)
                        && let FileNodeInfo::Folder { path, .. } = file
                    {
                        let clicked_path = path.to_string();
                        this.change_folder(cx, clicked_path);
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
            let PathBarEvent::Changed { old_path, new_path } = event;
            this.load_folder(old_path, new_path, cx);
        });

        let application_logo = Arc::new(Image::from_bytes(
            ImageFormat::Svg,
            include_bytes!("icons/ArcExplorerIcon.svg").to_vec(),
        ));

        Self {
            arc,
            path_bar,
            details_panel,
            log_list,
            table,
            region_select,
            search_input,
            application_logo,
            is_running_task: false,
            status_message: "".into(),
            _subscriptions: vec![table_sub, search_input_sub, region_select_sub, path_bar_sub],
        }
    }

    fn change_folder(&mut self, cx: &mut Context<Application>, folder_path: String) {
        self.path_bar.update(cx, |state, cx| {
            state.set_path(folder_path.clone().into(), cx);
        });
    }

    fn search_files(&mut self, search_term: &str, cx: &mut Context<Application>) {
        // TODO: does this need to be debounced and/or made async?
        if let Some(arc) = self.arc.read(cx).as_ref() {
            let region = cx.global::<ApplicationPreferences>().arc_region;
            let new_files = search_arc(&arc.arc, &arc.search_cache, search_term, region);

            self.table.update(cx, |state, cx| {
                state.delegate_mut().files = new_files;
                // Search results are ordered by how closely they match and should not be sorted.
                state.delegate_mut().enable_sorting = false;
                cx.notify();
            });

            cx.notify();
        }
    }

    fn exit_folder(&mut self, cx: &mut Context<'_, Application>) {
        // Change to the parent folder.
        let current_path = self.path_bar.read(cx).path().to_string();
        if let Some(parent) = std::path::Path::new(&current_path).parent()
            && !parent.is_empty()
        {
            let new_folder = parent.to_string_lossy().to_string();
            self.change_folder(cx, new_folder);
        } else {
            self.change_folder(cx, ROOT_PATH.to_string());
        }
    }

    fn on_action_open_arc(&mut self, _: &OpenArc, _window: &mut Window, cx: &mut Context<Self>) {
        let region = cx.global::<ApplicationPreferences>().arc_region;
        cx.spawn(async move |this, cx| {
            // Await the native OS file picker without blocking the UI thread
            let file_handle = AsyncFileDialog::new()
                .set_title("Open")
                .add_filter("ARC", &["arc"])
                .pick_file()
                .await;

            if let Some(handle) = file_handle {
                let path = handle.path().to_path_buf();

                start_indeterminate_task(&this, cx);

                let new_arc = cx
                    .background_spawn(async move {
                        match ArcData::from_path(&path, region) {
                            Ok(new_arc) => Some(new_arc),
                            Err(e) => {
                                error!("Failed to open ARC file {}: {e:?}", path.display());
                                None
                            }
                        }
                    })
                    .await;

                end_indeterminate_task("", &this, cx);

                if let Some(new_arc) = new_arc {
                    // Update view state back on the UI context and notify for re-render
                    let _ = this.update(cx, |view, cx| {
                        view.arc.write(cx, Some(Arc::new(new_arc)));
                        view.change_folder(cx, ROOT_PATH.to_string());
                        // This is needed since the root path may already be set.
                        view.load_folder(ROOT_PATH, ROOT_PATH, cx);
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    fn on_action_connect_to_arc(
        &mut self,
        _: &ConnectToArc,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let bounds = Bounds::centered(None, size(px(500.0), px(175.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            kind: WindowKind::Dialog,
            ..TitleBar::window_options()
        };
        let logo = self.application_logo.clone();

        let handle = cx.entity();
        open_window(options, cx, move |window, cx| {
            let entity = cx.new(|cx| ConnectToArcWindow::new(logo, window, cx));

            cx.subscribe(&entity, move |_this, event: &ConnectToArcInfo, cx| {
                // Update view state back on the UI context and notify for re-render
                let region = cx.global::<ApplicationPreferences>().arc_region;
                let ip = event.ip_address.to_string();

                let handle = handle.clone();
                cx.spawn(async move |cx| {
                    start_indeterminate_task(&handle.downgrade(), cx);

                    let new_arc = cx
                        .background_spawn(async move {
                            match ArcData::from_ip_address(&ip, region) {
                                Ok(new_arc) => Some(new_arc),
                                Err(e) => {
                                    error!("Failed to connect to ARC file at address {ip}: {e:?}");
                                    None
                                }
                            }
                        })
                        .await;

                    if let Some(new_arc) = new_arc {
                        handle.update(cx, |this, cx| {
                            this.arc.write(cx, Some(Arc::new(new_arc)));
                            this.change_folder(cx, ROOT_PATH.to_string());
                            // This is needed since the root path may already be set.
                            this.load_folder(ROOT_PATH, ROOT_PATH, cx);
                            cx.notify();
                        });

                        end_indeterminate_task("", &handle.downgrade(), cx);
                    }
                })
                .detach();
            })
            .detach();

            entity
        })
        .detach_and_log_err(cx);
    }

    fn on_action_open_preferences(
        &mut self,
        _: &OpenPreferences,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let bounds = Bounds::centered(None, size(px(800.0), px(400.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..TitleBar::window_options()
        };
        let logo = self.application_logo.clone();

        // Focus an existing window if it is already open.
        if let Some(handle) = cx.global::<WindowHandles>().preferences {
            // This only fails if the window is already closed.
            if handle
                .update(cx, |_, window, cx| {
                    window.activate_window();
                    cx.activate(true);
                })
                .is_ok()
            {
                return;
            }
        }

        let task = open_window(options, cx, |window, cx| {
            window.on_window_should_close(cx, |_window, cx| {
                save_preferences_json(cx);
                true
            });
            cx.new(|cx| PreferencesWindow::new(logo, window, cx))
        });

        cx.spawn(async |_, cx| {
            if let Ok((handle, _)) = task.await {
                cx.update_global(|state: &mut WindowHandles, _| state.preferences = Some(handle));
            }
        })
        .detach();
    }

    fn on_action_table_enter_folder(
        &mut self,
        _: &TableEnterFolder,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = self.table.read(cx);
        if let Some(index) = state.selected_row()
            && let Some(file) = state.delegate().files.get(index)
        {
            // Check the type to avoid trying to enter files.
            if let FileNodeInfo::Folder { path, .. } = file {
                self.change_folder(cx, path.to_string());
            }
        }
    }

    fn on_action_table_exit_folder(
        &mut self,
        _: &TableExitFolder,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.exit_folder(cx);
    }

    fn on_action_extract_file(
        &mut self,
        _: &Extract,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = self.table.read(cx);
        if let Some(index) = state.selected_row()
            && let Some(path) = state
                .delegate()
                .files
                .get(index)
                .map(|f| f.path().to_string())
        {
            self.extract_file(&path, cx);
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

            cx.spawn(async move |this, cx| {
                start_indeterminate_task(&this, cx);

                let count = cx
                    .background_spawn(async move {
                        let start = std::time::Instant::now();
                        match arc.extract_all_files(&output_folder, region) {
                            Ok(count) => {
                                info!("Extracted all files in {:?}", start.elapsed());
                                Some(count)
                            }
                            Err(e) => {
                                error!("Failed to extract all files: {e:?}");
                                None
                            }
                        }
                    })
                    .await;

                let message = match count {
                    Some(count) => format!("Extracted {count} files"),
                    None => "Failed to extract all files".to_string(),
                };
                end_indeterminate_task(message, &this, cx);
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
            && let Some(path) = state
                .delegate()
                .files
                .get(index)
                .map(|f| f.path().to_string())
        {
            self.extract_file(&path, cx);
        }
    }

    fn extract_file(&mut self, file: &str, cx: &mut Context<Application>) {
        let output_folder = cx
            .global::<ApplicationPreferences>()
            .extract_location
            .clone();
        let region = cx.global::<ApplicationPreferences>().arc_region;
        let file = file.to_string();

        if let Some(arc) = self.arc.read(cx) {
            let arc = arc.clone();

            cx.spawn(async move |this, cx| {
                start_indeterminate_task(&this, cx);

                let extracted_file = file.clone();
                let extracted_count = cx
                    .background_spawn(async move {
                        let start = std::time::Instant::now();
                        match arc.extract_file(&output_folder, &file, region) {
                            Ok(count) => {
                                info!("Extracted {file} in {:?}", start.elapsed());
                                Some(count)
                            }
                            Err(e) => {
                                error!("Failed to extract {file}: {e:?}");
                                None
                            }
                        }
                    })
                    .await;

                let message = match extracted_count {
                    Some(count) => {
                        if count > 1 {
                            format!("Extracted {count} files from {extracted_file}")
                        } else {
                            format!("Extracted {extracted_file}")
                        }
                    }
                    None => format!("Failed to extract {extracted_file}"),
                };
                end_indeterminate_task(message, &this, cx);
            })
            .detach();
        }
    }

    fn on_action_table_open_parent_folder(
        &mut self,
        _: &TableOpenParentFolder,
        _window: &mut Window,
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
                self.change_folder(cx, new_folder);
            } else {
                self.change_folder(cx, ROOT_PATH.to_string());
            }
        }
    }

    fn load_folder(&mut self, old_path: &str, new_path: &str, cx: &mut Context<Self>) {
        self.table.update(cx, |state, cx| {
            // TODO: is loading no files on invalid paths the most reasonable behavior?
            // TODO: visual error indication if no entry for path?
            let preferences = cx.global::<ApplicationPreferences>();

            let cleaned_path = normalize_path(new_path);
            let new_files = self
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
                    if row.path() == old_path {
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
    }
}

fn start_indeterminate_task(this: &WeakEntity<Application>, cx: &mut AsyncApp) {
    let _ = this.update(cx, |state, cx| {
        state.is_running_task = true;
        cx.notify();
    });
}

fn end_indeterminate_task(
    message: impl Into<SharedString>,
    this: &WeakEntity<Application>,
    cx: &mut AsyncApp,
) {
    let _ = this.update(cx, |state, cx| {
        state.is_running_task = false;
        state.status_message = message.into();
        cx.notify();
    });
}

fn drain_logs_into_log_list(cx: &mut Context<'_, Application>, rx: Receiver<String>) {
    cx.spawn(async move |this, cx| {
        while let Ok(message) = rx.recv().await {
            // TODO: batch updates by calling try_recv more than once?
            if this
                .update(cx, |view, cx| {
                    view.log_list.update(cx, |state, cx| {
                        state.delegate_mut().items.push(message.into());
                        cx.notify();
                    });
                })
                .is_err()
            {
                // The entity was released.
                break;
            }
        }
    })
    .detach();
}

fn set_global_hashes() {
    Hash40::set_global_labels_file(hashes_path())
        .inspect_err(|e| error!("Failed to load hashes: {e:?}"))
        .unwrap_or_else(|_| {
            // Use the included hashes in case the update process fails for some reason.
            // The included hashes already cover almost every file.
            Hash40::set_global_labels(HashLabels::from_string(include_str!("Hashes.txt")))
        });
}

fn update_hashes(cx: &mut Context<'_, Application>) {
    let current_hashes_commit_sha = cx
        .global::<ApplicationPreferences>()
        .current_hashes_commit_sha
        .clone();
    cx.spawn(async move |_, cx| {
        let new_commit = cx
            .background_spawn(async move {
                // octocrab uses tokio but gpui uses smol, so add a compat() call.
                let result = finder_newer_hashes_commit(&current_hashes_commit_sha)
                    .compat()
                    .await;
                result
                    .inspect_err(|e| error!("Error checking for latest hashes: {e:?}"))
                    .ok()
                    .flatten()
            })
            .await;

        if let Some(hashes_commit) = new_commit {
            cx.update(|cx| {
                let bounds = Bounds::centered(None, size(px(500.0), px(250.0)), cx);
                let options = WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Hash labels update available".into()),
                        ..Default::default()
                    }),
                    kind: WindowKind::Dialog,
                    ..Default::default()
                };
                open_window(options, cx, |_window, cx| {
                    cx.new(|_cx| HashUpdateWindow::new(hashes_commit))
                })
                .detach_and_log_err(cx);
            });
        }
    })
    .detach();
}

fn update_application(cx: &mut Context<'_, Application>) {
    cx.spawn(async move |_, cx| {
        let new_release = cx
            .background_spawn(async move {
                // self_update uses tokio but gpui uses smol, so add a compat() call.
                let result = check_for_updates().compat().await;
                result
                    .inspect_err(|e| error!("Error checking for update: {e:?}"))
                    .ok()
                    .flatten()
            })
            .await;

        if let Some(new_release) = new_release {
            cx.update(|cx| {
                let bounds = Bounds::centered(None, size(px(800.0), px(400.0)), cx);
                let options = WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("New release available".into()),
                        ..Default::default()
                    }),
                    kind: WindowKind::Dialog,
                    ..Default::default()
                };
                open_window(options, cx, |_window, cx| {
                    cx.new(|cx| UpdateWindow::new(new_release, cx))
                })
                .detach_and_log_err(cx);
            });
        }
    })
    .detach();
}

fn titlebar<T>(
    title: String,
    application_logo: Arc<Image>,
    window: &mut Window,
    cx: &mut Context<T>,
) -> TitleBar {
    TitleBar::new()
        .text_color(if window.is_window_active() {
            cx.theme().accent_foreground
        } else {
            cx.theme().muted_foreground
        })
        .text_sm()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .when(cfg!(windows), |this| {
                    this.child(img(application_logo.clone()).size(px(16.0)))
                })
                .child(title),
        )
}

pub fn save_preferences_json(cx: &mut App) {
    let json = serde_json::to_string_pretty(cx.global::<ApplicationPreferences>()).unwrap();
    let output_path = application_directory().join("ApplicationPreferences.json");
    if let Err(e) = std::fs::write(output_path, json) {
        error!("Failed to save preferences: {e:?}");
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
        let log_count = self.log_list.read(cx).delegate().items.len();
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
                cx.listener(|this, _, _window, cx| {
                    this.exit_folder(cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|_this, _, _window, _cx| {
                    // TODO: store history for paths?
                }),
            )
            .child(titlebar(
                format!("Arc Explorer v{}", env!("CARGO_PKG_VERSION")),
                self.application_logo.clone(),
                window,
                cx,
            ))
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
                                            Button::new("Exit Folder")
                                                .label("Exit Folder")
                                                .secondary()
                                                .on_click(cx.listener(|this, _, _window, cx| {
                                                    this.exit_folder(cx);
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
                                    "Path: {}",
                                    self.arc
                                        .read(cx)
                                        .as_ref()
                                        .map(|arc| arc.file_path.clone())
                                        .unwrap_or_default()
                                ))
                                .child(format!(
                                    "Version: {}",
                                    self.arc
                                        .read(cx)
                                        .as_ref()
                                        .map(|arc| arc_version(&arc.arc))
                                        .unwrap_or_default()
                                ))
                                .child(format!(
                                    "File Count: {}",
                                    self.arc
                                        .read(cx)
                                        .as_ref()
                                        .map(|arc| arc_file_count(&arc.arc))
                                        .unwrap_or_default()
                                ))
                            }),
                    )
                    .when(
                        !self.is_running_task && !self.status_message.is_empty(),
                        |this| this.left(self.status_message.clone()),
                    )
                    .when(log_count > 0, |this| {
                        this.right(
                            Button::new("open-logs")
                                .label(if log_count > 1 {
                                    format!("{log_count} Errors")
                                } else {
                                    "1 Error".to_string()
                                })
                                .secondary()
                                .icon(IconName::TriangleAlert)
                                .on_click(cx.listener(|this, _, _window, cx| {
                                    let bounds =
                                        Bounds::centered(None, size(px(700.0), px(500.0)), cx);
                                    let options = WindowOptions {
                                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                                        ..TitleBar::window_options()
                                    };
                                    let logo = this.application_logo.clone();
                                    let log_list = this.log_list.clone();
                                    open_window(options, cx, |window, cx| {
                                        window.on_window_should_close(cx, |_window, cx| {
                                            save_preferences_json(cx);
                                            true
                                        });
                                        cx.new(|cx| LogWindow::new(logo, log_list, window, cx))
                                    })
                                    .detach_and_log_err(cx);
                                })),
                        )
                    })
                    .when(self.is_running_task, |this| {
                        this.child(Progress::new("progress").loading(true))
                    }),
            )
    }
}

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
