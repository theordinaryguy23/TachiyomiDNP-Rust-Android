use crate::db::Database;
use crate::model::{
    AppSettings, AppTheme, Category, ChapterInfo, ChapterSort, HistoryEntry, LibraryDisplayMode,
    LibraryManga, LibrarySort, MangaDetails, MangaSummary, ReadingMode, ResolvedPage,
    SuwayomiSource, ThemeMode, SOURCE_SUWAYOMI,
};
use crate::sources::aidoku::types::{AidokuSourceEntry, InstalledAidokuSource};
use crate::sources::aidoku::{self, repo};
use crate::sources::suwayomi::SuwayomiClient;
use crate::theme::{apply_theme, paint_icon, with_alpha, Icon, Palette};
use crate::ui_widgets::{
    container_card, empty_state, icon_button, manga_grid_card, paint_cover_cropped,
    paint_vertical_gradient, pill_button, segmented_pill_tabs, sheet_row, show_bottom_sheet,
    theme_swatch_card, truncate_chars, underline_tab,
};
use chrono::{DateTime, Local, Utc};
use eframe::egui::{
    self, Align2, Color32, ColorImage, CornerRadius, FontId, Margin, Pos2, Rect, RichText, Sense,
    Stroke, TextureHandle, TextureOptions, Ui, Vec2,
};
use reqwest::Client;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use tokio::runtime::Runtime;

const MOBILE_BREAKPOINT_WIDTH: f32 = 720.0;
const TOP_BAR_HEIGHT: f32 = 56.0;
const BOTTOM_NAV_HEIGHT: f32 = 60.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveView {
    Library,
    Recents,
    Browse,
    SourceSearch,
    Settings,
    Details,
    Reader,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RecentsTab {
    History,
    NewlyAdded,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BrowseTab {
    Sources,
    Extensions,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveSheet {
    None,
    MoreMenu,
    LibraryDisplay,
    Categories,
    MangaCategories,
    ConfirmClearHistory,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum SelectedSource {
    Aidoku(InstalledAidokuSource),
    Suwayomi { id: String, name: String },
}

impl SelectedSource {
    fn label(&self) -> String {
        match self {
            SelectedSource::Aidoku(s) => s.name.clone(),
            SelectedSource::Suwayomi { name, .. } => format!("{name} (Suwayomi)"),
        }
    }

    fn lang_label(&self) -> String {
        match self {
            SelectedSource::Aidoku(s) => s.languages.join(", "),
            SelectedSource::Suwayomi { .. } => "Server".to_string(),
        }
    }
}

enum AppEvent {
    RepoLoaded {
        result: Result<Vec<AidokuSourceEntry>, String>,
    },
    SourceInstalled {
        id: String,
        result: Result<InstalledAidokuSource, String>,
    },
    SearchDone {
        request_id: u64,
        result: Result<Vec<MangaSummary>, String>,
    },
    DetailsDone {
        request_id: u64,
        result: Result<(MangaDetails, Vec<ChapterInfo>), String>,
    },
    PagesResolved {
        request_id: u64,
        result: Result<Vec<ResolvedPage>, String>,
    },
    ImageLoaded {
        key: String,
        result: Result<ColorImage, String>,
    },
    SuwayomiSourcesLoaded {
        result: Result<Vec<SuwayomiSource>, String>,
    },
}

struct ReaderState {
    manga: MangaDetails,
    chapter: ChapterInfo,
    chapter_list: Vec<ChapterInfo>,
    chapter_index: usize,
    pages: Vec<ResolvedPage>,
    current_page: usize,
    loading: bool,
    error: Option<String>,
    request_id: u64,
    mode: ReadingMode,
    pending_resume_page: usize,
    overlay_visible: bool,
}

pub struct TachiyomiApp {
    db: Database,
    http: Client,
    runtime: Arc<Runtime>,
    tx: Sender<AppEvent>,
    rx: Receiver<AppEvent>,

    settings: AppSettings,
    palette: Palette,
    data_dir: PathBuf,
    db_path: PathBuf,
    log_path: PathBuf,

    view: ActiveView,
    previous_view: ActiveView,
    recents_tab: RecentsTab,
    browse_tab: BrowseTab,
    sheet: ActiveSheet,
    next_request_id: u64,

    // Library state
    library_items: Vec<LibraryManga>,
    categories: Vec<Category>,
    selected_category_id: Option<i64>,
    library_search_open: bool,
    library_filter: String,
    new_category_name: String,
    library_status: Option<String>,

    // Recents state
    recents_search_open: bool,
    recents_filter: String,
    history: Vec<HistoryEntry>,

    // Aidoku sources & extension repo
    installed_sources: Vec<InstalledAidokuSource>,
    repo_sources: Vec<AidokuSourceEntry>,
    repo_loading: bool,
    repo_error: Option<String>,
    repo_lang_filter: String,
    repo_filter_text: String,
    installing_source_ids: HashSet<String>,

    // Browse / Search state
    selected_source: Option<SelectedSource>,
    suwayomi_sources: Vec<SuwayomiSource>,
    suwayomi_loading: bool,
    search_query: String,
    search_results: Vec<MangaSummary>,
    search_loading: bool,
    search_error: Option<String>,
    search_request_id: u64,

    // Details state
    detail_manga: Option<MangaDetails>,
    detail_chapters: Vec<ChapterInfo>,
    detail_loading: bool,
    detail_error: Option<String>,
    detail_request_id: u64,
    detail_library_entry: Option<LibraryManga>,
    detail_progress: HashMap<String, crate::model::ReadingProgress>,
    description_expanded: bool,

    // Reader state
    reader: Option<ReaderState>,

    // Image texture cache
    textures: HashMap<String, TextureHandle>,
    inflight_images: HashSet<String>,
    failed_images: HashSet<String>,

    // Settings feedback
    settings_message: Option<String>,
}

impl TachiyomiApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        db: Database,
        data_dir: PathBuf,
        db_path: PathBuf,
        log_path: PathBuf,
    ) -> anyhow::Result<Self> {
        let http = crate::sources::build_http_client()?;
        let runtime = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(4)
                .enable_all()
                .build()?,
        );
        let (tx, rx) = mpsc::channel();
        let settings = db.load_settings().unwrap_or_default();
        let palette = Palette::from(settings.app_theme, settings.theme_mode);
        apply_theme(&cc.egui_ctx, palette);

        let categories = db.list_categories().unwrap_or_default();
        let mut library_items = db.list_favorites(None, "").unwrap_or_default();
        sort_library(&mut library_items, settings.library_sort);
        let history = db.list_history(120).unwrap_or_default();
        let installed_sources = repo::load_installed_sources(&data_dir.join("aidoku_sources"));
        let selected_source = installed_sources.first().cloned().map(SelectedSource::Aidoku);
        let browse_tab = if installed_sources.is_empty() {
            BrowseTab::Extensions
        } else {
            BrowseTab::Sources
        };

        let initial_view = if library_items.is_empty() {
            ActiveView::Browse
        } else {
            ActiveView::Library
        };

        let mut app = Self {
            db,
            http,
            runtime,
            tx,
            rx,
            settings,
            palette,
            data_dir,
            db_path,
            log_path,
            view: initial_view,
            previous_view: ActiveView::Browse,
            recents_tab: RecentsTab::History,
            browse_tab,
            sheet: ActiveSheet::None,
            next_request_id: 1,
            library_items,
            categories,
            selected_category_id: None,
            library_search_open: false,
            library_filter: String::new(),
            new_category_name: String::new(),
            library_status: None,
            recents_search_open: false,
            recents_filter: String::new(),
            history,
            installed_sources,
            repo_sources: Vec::new(),
            repo_loading: false,
            repo_error: None,
            repo_lang_filter: "id".to_string(),
            repo_filter_text: String::new(),
            installing_source_ids: HashSet::new(),
            selected_source,
            suwayomi_sources: Vec::new(),
            suwayomi_loading: false,
            search_query: String::new(),
            search_results: Vec::new(),
            search_loading: false,
            search_error: None,
            search_request_id: 0,
            detail_manga: None,
            detail_chapters: Vec::new(),
            detail_loading: false,
            detail_error: None,
            detail_request_id: 0,
            detail_library_entry: None,
            detail_progress: HashMap::new(),
            description_expanded: false,
            reader: None,
            textures: HashMap::new(),
            inflight_images: HashSet::new(),
            failed_images: HashSet::new(),
            settings_message: None,
        };

        if app.installed_sources.is_empty() {
            app.fetch_aidoku_repo(&cc.egui_ctx);
        }

        Ok(app)
    }

    fn sources_dir(&self) -> PathBuf {
        self.data_dir.join("aidoku_sources")
    }

    fn apply_and_save_theme(&mut self, ctx: &egui::Context) {
        self.palette = Palette::from(self.settings.app_theme, self.settings.theme_mode);
        apply_theme(ctx, self.palette);
        let _ = self.db.save_settings(&self.settings);
    }

    fn save_settings_quiet(&self) {
        let _ = self.db.save_settings(&self.settings);
    }

    fn alloc_request_id(&mut self) -> u64 {
        let id = self.next_request_id;
        self.next_request_id += 1;
        id
    }

    fn refresh_library(&mut self) {
        self.categories = self.db.list_categories().unwrap_or_default();
        if let Some(cat_id) = self.selected_category_id {
            if !self.categories.iter().any(|c| c.id == cat_id) {
                self.selected_category_id = None;
            }
        }
        let mut items = self
            .db
            .list_favorites(self.selected_category_id, &self.library_filter)
            .unwrap_or_default();
        sort_library(&mut items, self.settings.library_sort);
        self.library_items = items;
    }

    fn refresh_history(&mut self) {
        self.history = self.db.list_history(120).unwrap_or_default();
    }

    fn refresh_installed_sources(&mut self) {
        self.installed_sources = repo::load_installed_sources(&self.sources_dir());
        let still_valid = match &self.selected_source {
            Some(SelectedSource::Aidoku(s)) => {
                self.installed_sources.iter().any(|i| i.id == s.id)
            }
            Some(SelectedSource::Suwayomi { id, .. }) => {
                self.suwayomi_sources.iter().any(|s| &s.id == id)
            }
            None => false,
        };
        if !still_valid {
            self.selected_source = self
                .installed_sources
                .first()
                .cloned()
                .map(SelectedSource::Aidoku)
                .or_else(|| {
                    self.suwayomi_sources.first().map(|s| SelectedSource::Suwayomi {
                        id: s.id.clone(),
                        name: s.name.clone(),
                    })
                });
        }
    }

    fn find_installed_source(&self, source_id: &str) -> Option<InstalledAidokuSource> {
        self.installed_sources
            .iter()
            .find(|s| s.id == source_id)
            .cloned()
    }

    fn refresh_detail_db_state(&mut self) {
        if let Some(details) = &self.detail_manga {
            self.detail_library_entry = self
                .db
                .get_manga_by_key(&details.source_type, &details.source_id, &details.remote_id)
                .ok()
                .flatten();
            self.detail_progress = self
                .db
                .get_progress_for_manga(&details.source_type, &details.remote_id)
                .unwrap_or_default();
        }
    }

    fn navigate_to(&mut self, target: ActiveView) {
        if self.view == ActiveView::Reader {
            self.persist_current_reader_progress();
            self.reader = None;
        }
        self.sheet = ActiveSheet::None;
        match target {
            ActiveView::Library => self.refresh_library(),
            ActiveView::Recents => {
                self.refresh_history();
                self.refresh_library();
            }
            _ => {}
        }
        self.view = target;
    }

    fn fetch_aidoku_repo(&mut self, ctx: &egui::Context) {
        self.repo_loading = true;
        self.repo_error = None;
        let url = self.settings.aidoku_repo_url.clone();
        let http = self.http.clone();
        let tx = self.tx.clone();
        let ctx_clone = ctx.clone();

        self.runtime.spawn(async move {
            let result = repo::fetch_repo_index(&http, &url)
                .await
                .map(|idx| idx.sources)
                .map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::RepoLoaded { result });
            ctx_clone.request_repaint();
        });
    }

    fn install_aidoku_source(&mut self, entry: AidokuSourceEntry, ctx: &egui::Context) {
        if self.installing_source_ids.contains(&entry.id) {
            return;
        }
        let id = entry.id.clone();
        self.installing_source_ids.insert(id.clone());
        let http = self.http.clone();
        let dir = self.sources_dir();
        let tx = self.tx.clone();
        let ctx_clone = ctx.clone();

        self.runtime.spawn(async move {
            let result = repo::install_aix_source(&http, &dir, &entry)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::SourceInstalled { id, result });
            ctx_clone.request_repaint();
        });
    }

    fn start_search(&mut self, ctx: &egui::Context) {
        let query = self.search_query.trim().to_string();
        let Some(source) = self.selected_source.clone() else {
            self.search_error =
                Some("Install an Aidoku source from the Extensions tab first.".to_string());
            return;
        };
        if query.is_empty() {
            return;
        }

        let req_id = self.alloc_request_id();
        self.search_request_id = req_id;
        self.search_loading = true;
        self.search_error = None;
        self.search_results.clear();

        let tx = self.tx.clone();
        let ctx_clone = ctx.clone();
        let http = self.http.clone();
        let settings = self.settings.clone();

        self.runtime.spawn(async move {
            let result = match source {
                SelectedSource::Aidoku(installed) => {
                    tokio::task::spawn_blocking(move || aidoku::search_blocking(&installed, &query, 1))
                        .await
                        .map_err(|e| e.to_string())
                        .and_then(|r| r.map_err(|e| e.to_string()))
                }
                SelectedSource::Suwayomi { id, name } => SuwayomiClient::new(
                    http,
                    &settings.suwayomi_url,
                    &settings.suwayomi_username,
                    &settings.suwayomi_password,
                )
                .search(&id, &name, &query)
                .await
                .map_err(|e| e.to_string()),
            };
            let _ = tx.send(AppEvent::SearchDone {
                request_id: req_id,
                result,
            });
            ctx_clone.request_repaint();
        });
    }

    fn open_source_search(&mut self, source: SelectedSource) {
        self.selected_source = Some(source);
        self.search_results.clear();
        self.search_error = None;
        self.view = ActiveView::SourceSearch;
    }

    fn open_details_for_summary(&mut self, summary: MangaSummary, ctx: &egui::Context) {
        if !matches!(self.view, ActiveView::Details | ActiveView::Reader) {
            self.previous_view = self.view;
        }
        self.view = ActiveView::Details;
        self.description_expanded = false;
        self.detail_manga = Some(MangaDetails {
            source_type: summary.source_type.clone(),
            source_id: summary.source_id.clone(),
            source_name: summary.source_name.clone(),
            remote_id: summary.remote_id.clone(),
            title: summary.title.clone(),
            url: summary.url.clone(),
            description: summary.description.clone(),
            status: None,
            authors: Vec::new(),
            artists: Vec::new(),
            cover_url: summary.cover_url.clone(),
        });
        self.detail_chapters.clear();
        self.detail_loading = true;
        self.detail_error = None;
        self.refresh_detail_db_state();

        let req_id = self.alloc_request_id();
        self.detail_request_id = req_id;
        let tx = self.tx.clone();
        let ctx_clone = ctx.clone();
        let http = self.http.clone();
        let settings = self.settings.clone();
        let installed = self.find_installed_source(&summary.source_id);

        self.runtime.spawn(async move {
            let result = if summary.source_type == SOURCE_SUWAYOMI {
                let client = SuwayomiClient::new(
                    http,
                    &settings.suwayomi_url,
                    &settings.suwayomi_username,
                    &settings.suwayomi_password,
                );
                match client
                    .details(&summary.remote_id, &summary.source_id, &summary.source_name)
                    .await
                {
                    Ok(details) => match client.chapters(&summary.remote_id).await {
                        Ok(chapters) => Ok((details, chapters)),
                        Err(e) => Err(e.to_string()),
                    },
                    Err(e) => Err(e.to_string()),
                }
            } else if let Some(src) = installed {
                let remote_id = summary.remote_id.clone();
                let title = summary.title.clone();
                let url = summary.url.clone();
                let cover = summary.cover_url.clone();
                tokio::task::spawn_blocking(move || {
                    aidoku::details_and_chapters_blocking(
                        &src,
                        &remote_id,
                        &title,
                        &url,
                        cover.as_deref(),
                    )
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()))
            } else {
                Err(format!(
                    "Source '{}' is not installed. Re-install it from Browse → Extensions.",
                    summary.source_name
                ))
            };
            let _ = tx.send(AppEvent::DetailsDone {
                request_id: req_id,
                result,
            });
            ctx_clone.request_repaint();
        });
    }

    fn open_reader(
        &mut self,
        manga: MangaDetails,
        chapter_list: Vec<ChapterInfo>,
        chapter_index: usize,
        ctx: &egui::Context,
    ) {
        let Some(chapter) = chapter_list.get(chapter_index).cloned() else {
            return;
        };
        let resume_page = self
            .db
            .get_chapter_progress(&manga.source_type, &manga.remote_id, &chapter.remote_id)
            .ok()
            .flatten()
            .map(|p| p.last_page_index as usize)
            .unwrap_or(0);

        let req_id = self.alloc_request_id();
        let mode = self.settings.reading_mode;

        self.reader = Some(ReaderState {
            manga: manga.clone(),
            chapter: chapter.clone(),
            chapter_list,
            chapter_index,
            pages: Vec::new(),
            current_page: resume_page,
            loading: true,
            error: None,
            request_id: req_id,
            mode,
            pending_resume_page: resume_page,
            overlay_visible: false,
        });
        self.view = ActiveView::Reader;

        let tx = self.tx.clone();
        let ctx_clone = ctx.clone();
        let http = self.http.clone();
        let settings = self.settings.clone();
        let installed = self.find_installed_source(&manga.source_id);

        self.runtime.spawn(async move {
            let result = if manga.source_type == SOURCE_SUWAYOMI {
                SuwayomiClient::new(
                    http,
                    &settings.suwayomi_url,
                    &settings.suwayomi_username,
                    &settings.suwayomi_password,
                )
                .resolve_pages(&chapter.remote_id)
                .await
                .map_err(|e| e.to_string())
            } else if let Some(src) = installed {
                let m_key = manga.remote_id.clone();
                let m_title = manga.title.clone();
                let m_url = manga.url.clone();
                let c_key = chapter.remote_id.clone();
                let c_title = chapter.title.clone();
                tokio::task::spawn_blocking(move || {
                    aidoku::page_list_blocking(&src, &m_key, &m_title, &m_url, &c_key, &c_title)
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()))
            } else {
                Err("Aidoku source is not installed.".to_string())
            };
            let _ = tx.send(AppEvent::PagesResolved {
                request_id: req_id,
                result,
            });
            ctx_clone.request_repaint();
        });
    }

    fn persist_current_reader_progress(&mut self) {
        if let Some(reader) = &self.reader {
            if reader.pages.is_empty() {
                return;
            }
            let _ = self.db.save_reading_progress(
                &reader.manga.source_type,
                &reader.manga.source_id,
                &reader.manga.source_name,
                &reader.manga.remote_id,
                &reader.manga.title,
                &reader.manga.url,
                reader.manga.cover_url.as_deref(),
                &reader.chapter.remote_id,
                &reader.chapter.display_label(),
                reader.current_page,
                reader.pages.len(),
            );
        }
    }

    fn request_image(
        &mut self,
        url: &str,
        referer: Option<&str>,
        use_suwayomi_auth: bool,
        ctx: &egui::Context,
    ) {
        if url.is_empty()
            || self.textures.contains_key(url)
            || self.inflight_images.contains(url)
            || self.failed_images.contains(url)
        {
            return;
        }
        let key = url.to_string();
        let ref_owned = referer.map(ToString::to_string);
        self.inflight_images.insert(key.clone());

        let tx = self.tx.clone();
        let ctx_clone = ctx.clone();
        let http = self.http.clone();
        let settings = self.settings.clone();

        self.runtime.spawn(async move {
            let bytes_res = if use_suwayomi_auth {
                SuwayomiClient::new(
                    http,
                    &settings.suwayomi_url,
                    &settings.suwayomi_username,
                    &settings.suwayomi_password,
                )
                .fetch_bytes(&key)
                .await
            } else {
                crate::sources::fetch_image_bytes(&http, &key, ref_owned.as_deref()).await
            };

            let result = bytes_res
                .and_then(|bytes| decode_color_image(&bytes))
                .map_err(|e| e.to_string());

            let _ = tx.send(AppEvent::ImageLoaded { key, result });
            ctx_clone.request_repaint();
        });
    }

    fn load_suwayomi_sources(&mut self, ctx: &egui::Context) {
        self.suwayomi_loading = true;
        let tx = self.tx.clone();
        let ctx_clone = ctx.clone();
        let http = self.http.clone();
        let settings = self.settings.clone();

        self.runtime.spawn(async move {
            let result = SuwayomiClient::new(
                http,
                &settings.suwayomi_url,
                &settings.suwayomi_username,
                &settings.suwayomi_password,
            )
            .list_sources()
            .await
            .map_err(|e| e.to_string());
            let _ = tx.send(AppEvent::SuwayomiSourcesLoaded { result });
            ctx_clone.request_repaint();
        });
    }

    fn process_events(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                AppEvent::RepoLoaded { result } => {
                    self.repo_loading = false;
                    match result {
                        Ok(sources) => {
                            self.repo_sources = sources;
                            self.repo_error = None;
                        }
                        Err(err) => self.repo_error = Some(err),
                    }
                }
                AppEvent::SourceInstalled { id, result } => {
                    self.installing_source_ids.remove(&id);
                    match result {
                        Ok(installed) => {
                            let name = installed.name.clone();
                            self.selected_source = Some(SelectedSource::Aidoku(installed));
                            self.refresh_installed_sources();
                            self.repo_error = None;
                            self.settings_message = Some(format!("Installed {name}"));
                        }
                        Err(err) => {
                            self.repo_error = Some(format!("Install failed for {id}: {err}"));
                        }
                    }
                }
                AppEvent::SearchDone { request_id, result } => {
                    if request_id != self.search_request_id {
                        continue;
                    }
                    self.search_loading = false;
                    match result {
                        Ok(list) => {
                            self.search_results = list;
                            if self.search_results.is_empty() {
                                self.search_error =
                                    Some("No manga found. Try another query.".to_string());
                            }
                        }
                        Err(err) => self.search_error = Some(err),
                    }
                }
                AppEvent::DetailsDone { request_id, result } => {
                    if request_id != self.detail_request_id {
                        continue;
                    }
                    self.detail_loading = false;
                    match result {
                        Ok((details, chapters)) => {
                            self.detail_manga = Some(details);
                            self.detail_chapters = chapters;
                            self.refresh_detail_db_state();
                        }
                        Err(err) => self.detail_error = Some(err),
                    }
                }
                AppEvent::PagesResolved { request_id, result } => {
                    let should_persist = if let Some(reader) = &mut self.reader {
                        if reader.request_id != request_id {
                            continue;
                        }
                        reader.loading = false;
                        match result {
                            Ok(pages) => {
                                if pages.is_empty() {
                                    reader.error =
                                        Some("This chapter returned no image pages.".to_string());
                                    false
                                } else {
                                    let max_idx = pages.len() - 1;
                                    reader.current_page = reader.pending_resume_page.min(max_idx);
                                    reader.pages = pages;
                                    true
                                }
                            }
                            Err(err) => {
                                reader.error = Some(err);
                                false
                            }
                        }
                    } else {
                        false
                    };
                    if should_persist {
                        self.persist_current_reader_progress();
                    }
                }
                AppEvent::ImageLoaded { key, result } => {
                    self.inflight_images.remove(&key);
                    match result {
                        Ok(img) => {
                            let texture =
                                ctx.load_texture(key.clone(), img, TextureOptions::LINEAR);
                            self.textures.insert(key, texture);
                        }
                        Err(_) => {
                            self.failed_images.insert(key);
                        }
                    }
                }
                AppEvent::SuwayomiSourcesLoaded { result } => {
                    self.suwayomi_loading = false;
                    match result {
                        Ok(sources) => {
                            let count = sources.len();
                            self.suwayomi_sources = sources;
                            self.refresh_installed_sources();
                            self.settings_message =
                                Some(format!("Connected to Suwayomi ({count} sources)."));
                        }
                        Err(err) => {
                            self.settings_message =
                                Some(format!("Suwayomi connection failed: {err}"));
                        }
                    }
                }
            }
        }
    }

    fn grid_columns_for_width(&self, width: f32) -> usize {
        if self.settings.library_columns > 0 {
            return self.settings.library_columns as usize;
        }
        if width < 480.0 {
            3
        } else if width < 720.0 {
            4
        } else if width < 1000.0 {
            5
        } else {
            6
        }
    }

    fn nav_is_selected(&self, target: ActiveView) -> bool {
        if self.view == target {
            return true;
        }
        if target == ActiveView::Browse && self.view == ActiveView::SourceSearch {
            return true;
        }
        if self.view == ActiveView::Details {
            return self.previous_view == target
                || (target == ActiveView::Browse
                    && self.previous_view == ActiveView::SourceSearch);
        }
        false
    }

    // -------------------------------------------------------------------------
    // Chrome: Bottom Navigation Bar (Mobile) / Navigation Rail (Tablet/Desktop)
    // -------------------------------------------------------------------------
    fn draw_bottom_nav(&mut self, ctx: &egui::Context) {
        let p = self.palette;
        let nav = [
            (ActiveView::Library, Icon::Library, "Library"),
            (ActiveView::Recents, Icon::Recents, "Recents"),
            (ActiveView::Browse, Icon::Browse, "Browse"),
        ];

        egui::TopBottomPanel::bottom("bottom_nav")
            .exact_height(BOTTOM_NAV_HEIGHT)
            .frame(
                egui::Frame::new()
                    .fill(p.nav_bar_bg)
                    .stroke(Stroke::new(0.5_f32, p.divider)),
            )
            .show(ctx, |ui| {
                let mut target_nav = None;
                let w = ui.available_width();
                let col_w = w / nav.len() as f32;
                let rect = ui.max_rect();

                for (idx, (target, icon, label)) in nav.iter().enumerate() {
                    let item_rect = Rect::from_min_size(
                        Pos2::new(rect.left() + idx as f32 * col_w, rect.top()),
                        Vec2::new(col_w, rect.height()),
                    );
                    let resp = ui.interact(
                        item_rect,
                        ui.id().with(("bnav", idx)),
                        Sense::click(),
                    );
                    let selected = self.nav_is_selected(*target);
                    let pill_center = Pos2::new(item_rect.center().x, item_rect.top() + 21.0);
                    if selected {
                        ui.painter().rect_filled(
                            Rect::from_center_size(pill_center, Vec2::new(58.0, 28.0)),
                            14.0,
                            p.nav_pill,
                        );
                    } else if resp.hovered() {
                        ui.painter().rect_filled(
                            Rect::from_center_size(pill_center, Vec2::new(58.0, 28.0)),
                            14.0,
                            with_alpha(p.on_background, 16),
                        );
                    }
                    let fg = if selected {
                        p.secondary
                    } else {
                        p.text_secondary
                    };
                    paint_icon(
                        ui.painter(),
                        Rect::from_center_size(pill_center, Vec2::splat(20.0)),
                        *icon,
                        fg,
                        if selected { 2.0 } else { 1.7 },
                    );
                    ui.painter().text(
                        Pos2::new(item_rect.center().x, item_rect.bottom() - 13.0),
                        Align2::CENTER_CENTER,
                        *label,
                        FontId::proportional(if selected { 11.8 } else { 11.3 }),
                        fg,
                    );
                    if resp.clicked() {
                        target_nav = Some(*target);
                    }
                }
                if let Some(target) = target_nav {
                    self.navigate_to(target);
                }
            });
    }

    fn draw_nav_rail(&mut self, ctx: &egui::Context) {
        let p = self.palette;
        let nav = [
            (ActiveView::Library, Icon::Library, "Library"),
            (ActiveView::Recents, Icon::Recents, "Recents"),
            (ActiveView::Browse, Icon::Browse, "Browse"),
        ];

        egui::SidePanel::left("nav_rail")
            .resizable(false)
            .exact_width(82.0)
            .frame(
                egui::Frame::new()
                    .fill(p.nav_bar_bg)
                    .stroke(Stroke::new(0.5_f32, p.divider)),
            )
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(16.0);
                    let mut target_nav = None;
                    for (idx, (target, icon, label)) in nav.iter().enumerate() {
                        let (item_rect, resp) =
                            ui.allocate_exact_size(Vec2::new(72.0, 58.0), Sense::click());
                        let selected = self.nav_is_selected(*target);
                        let pill_center = Pos2::new(item_rect.center().x, item_rect.top() + 20.0);
                        if selected {
                            ui.painter().rect_filled(
                                Rect::from_center_size(pill_center, Vec2::new(56.0, 30.0)),
                                15.0,
                                p.nav_pill,
                            );
                        } else if resp.hovered() {
                            ui.painter().rect_filled(
                                Rect::from_center_size(pill_center, Vec2::new(56.0, 30.0)),
                                15.0,
                                with_alpha(p.on_background, 16),
                            );
                        }
                        let fg = if selected {
                            p.secondary
                        } else {
                            p.text_secondary
                        };
                        paint_icon(
                            ui.painter(),
                            Rect::from_center_size(pill_center, Vec2::splat(20.0)),
                            *icon,
                            fg,
                            if selected { 2.0 } else { 1.7 },
                        );
                        ui.painter().text(
                            Pos2::new(item_rect.center().x, item_rect.bottom() - 10.0),
                            Align2::CENTER_CENTER,
                            *label,
                            FontId::proportional(11.3),
                            fg,
                        );
                        let _ = idx;
                        if resp.clicked() {
                            target_nav = Some(*target);
                        }
                        ui.add_space(8.0);
                    }

                    ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                        ui.add_space(14.0);
                        if icon_button(
                            ui,
                            Icon::Settings,
                            if self.view == ActiveView::Settings {
                                p.secondary
                            } else {
                                p.text_secondary
                            },
                            42.0,
                            "Settings",
                        )
                        .clicked()
                        {
                            target_nav = Some(ActiveView::Settings);
                        }
                    });

                    if let Some(target) = target_nav {
                        self.navigate_to(target);
                    }
                });
            });
    }

    // -------------------------------------------------------------------------
    // Top App Bar helper
    // -------------------------------------------------------------------------
    fn draw_app_bar(&self, ui: &mut Ui, title: &str, count_badge: Option<usize>, right: impl FnOnce(&mut Ui)) {
        let p = self.palette;
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), TOP_BAR_HEIGHT),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(title)
                        .size(21.0)
                        .strong()
                        .color(p.on_background),
                );
                if let Some(cnt) = count_badge {
                    let text = cnt.to_string();
                    let font = FontId::proportional(12.0);
                    let galley = ui.painter().layout_no_wrap(text, font, p.secondary);
                    let w = (galley.size().x + 14.0).max(24.0);
                    let (r, _) = ui.allocate_exact_size(Vec2::new(w, 22.0), Sense::hover());
                    ui.painter().rect_filled(r, 11.0, p.secondary_container);
                    ui.painter().galley(
                        Pos2::new(
                            r.center().x - galley.size().x * 0.5,
                            r.center().y - galley.size().y * 0.5,
                        ),
                        galley,
                        p.secondary,
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), right);
            },
        );
    }

    // -------------------------------------------------------------------------
    // Screen 1: LIBRARY (matches `library_controller.xml` + `manga_grid_item.xml`)
    // -------------------------------------------------------------------------
    fn draw_library(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let p = self.palette;
        let count = self.library_items.len();

        let mut open_search_toggle = false;
        let mut open_display_sheet = false;
        let mut open_more_sheet = false;

        self.draw_app_bar(ui, "Library", Some(count), |ui| {
            if icon_button(ui, Icon::MoreVert, p.on_background, 40.0, "More").clicked() {
                open_more_sheet = true;
            }
            if icon_button(ui, Icon::Filter, p.on_background, 40.0, "Display & Sort").clicked() {
                open_display_sheet = true;
            }
            if icon_button(
                ui,
                if self.library_search_open {
                    Icon::Close
                } else {
                    Icon::Search
                },
                p.on_background,
                40.0,
                "Search library",
            )
            .clicked()
            {
                open_search_toggle = true;
            }
        });

        if open_search_toggle {
            self.library_search_open = !self.library_search_open;
            if !self.library_search_open && !self.library_filter.is_empty() {
                self.library_filter.clear();
                self.refresh_library();
            }
        }
        if open_display_sheet {
            self.sheet = ActiveSheet::LibraryDisplay;
        }
        if open_more_sheet {
            self.sheet = ActiveSheet::MoreMenu;
        }

        // Inline search bar when toggled
        if self.library_search_open {
            egui::Frame::new()
                .fill(p.card_container)
                .corner_radius(CornerRadius::same(22))
                .inner_margin(Margin::symmetric(14, 7))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut self.library_filter)
                                .frame(false)
                                .hint_text("Search your library…")
                                .desired_width(ui.available_width() - 30.0),
                        );
                        if resp.changed() {
                            self.refresh_library();
                        }
                        if !self.library_filter.is_empty()
                            && icon_button(ui, Icon::Close, p.text_muted, 24.0, "Clear").clicked()
                        {
                            self.library_filter.clear();
                            self.refresh_library();
                        }
                    });
                });
            ui.add_space(6.0);
        }

        // Scrollable underline Category tabs (`Theme.Widget.Tabs`)
        egui::ScrollArea::horizontal()
            .id_salt("lib_cat_tabs")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    if underline_tab(ui, p, "All", self.selected_category_id.is_none()).clicked() {
                        self.selected_category_id = None;
                        self.refresh_library();
                    }
                    let cats = self.categories.clone();
                    for cat in cats {
                        if underline_tab(ui, p, &cat.name, self.selected_category_id == Some(cat.id))
                            .clicked()
                        {
                            self.selected_category_id = Some(cat.id);
                            self.refresh_library();
                        }
                    }
                    if icon_button(ui, Icon::Plus, p.text_secondary, 32.0, "Manage categories")
                        .clicked()
                    {
                        self.sheet = ActiveSheet::Categories;
                    }
                });
            });
        ui.separator();
        ui.add_space(6.0);

        if self.library_items.is_empty() {
            let (title, sub, action) = if !self.library_filter.is_empty() {
                (
                    "No matching titles",
                    "Try a different search keyword or clear the filter.",
                    None,
                )
            } else if self.selected_category_id.is_some() {
                (
                    "Empty category",
                    "Add manga to this category from a title's details screen.",
                    None,
                )
            } else {
                (
                    "Your library is empty",
                    "Install Indonesian or English Aidoku sources in Browse to start reading.",
                    Some("Browse Extensions"),
                )
            };
            if empty_state(ui, p, Icon::Library, title, sub, action) {
                self.browse_tab = BrowseTab::Extensions;
                if self.repo_sources.is_empty() && !self.repo_loading {
                    self.fetch_aidoku_repo(ctx);
                }
                self.navigate_to(ActiveView::Browse);
            }
            return;
        }

        let items = self.library_items.clone();
        let display_mode = self.settings.library_display;
        let mut open_target: Option<MangaSummary> = None;

        egui::ScrollArea::vertical()
            .id_salt("library_scroll")
            .show(ui, |ui| {
                match display_mode {
                    LibraryDisplayMode::CompactGrid | LibraryDisplayMode::ComfortableGrid => {
                        let compact = matches!(display_mode, LibraryDisplayMode::CompactGrid);
                        let avail_w = ui.available_width();
                        let cols = self.grid_columns_for_width(avail_w);
                        let gap = 8.0;
                        let card_w = ((avail_w - gap * (cols.saturating_sub(1) as f32)) / cols as f32)
                            .floor()
                            .max(88.0);

                        for chunk in items.chunks(cols) {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                for item in chunk {
                                    let use_auth = item.source_type == SOURCE_SUWAYOMI;
                                    if let Some(cover) = &item.cover_url {
                                        self.request_image(cover, Some(&item.url), use_auth, ctx);
                                    }
                                    let tex = item
                                        .cover_url
                                        .as_deref()
                                        .and_then(|u| self.textures.get(u));
                                    let lang_hint = item
                                        .source_id
                                        .split('.')
                                        .next()
                                        .filter(|s| s.len() <= 3 && item.source_type != SOURCE_SUWAYOMI)
                                        .map(|s| s.to_uppercase());
                                    let action = manga_grid_card(
                                        ui,
                                        p,
                                        card_w,
                                        compact,
                                        &item.title,
                                        &item.source_name,
                                        lang_hint.as_deref(),
                                        true,
                                        tex,
                                    );
                                    if action.open_details || action.quick_resume {
                                        open_target = Some(summary_from_library(item));
                                    }
                                }
                            });
                            ui.add_space(if compact { gap } else { 10.0 });
                        }
                    }
                    LibraryDisplayMode::List => {
                        for item in &items {
                            let use_auth = item.source_type == SOURCE_SUWAYOMI;
                            if let Some(cover) = &item.cover_url {
                                self.request_image(cover, Some(&item.url), use_auth, ctx);
                            }
                            let card_resp = container_card(p, 8.0).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (cr, _) =
                                        ui.allocate_exact_size(Vec2::new(48.0, 68.0), Sense::hover());
                                    let tex = item
                                        .cover_url
                                        .as_deref()
                                        .and_then(|u| self.textures.get(u));
                                    paint_cover_cropped(ui.painter(), cr, tex, p, 8.0, "");
                                    ui.add_space(8.0);
                                    ui.vertical(|ui| {
                                        ui.label(
                                            RichText::new(&item.title)
                                                .strong()
                                                .size(14.5)
                                                .color(p.on_background),
                                        );
                                        ui.label(
                                            RichText::new(if item.authors.is_empty() {
                                                item.source_name.clone()
                                            } else {
                                                format!("{}  •  {}", item.source_name, item.authors)
                                            })
                                            .size(12.0)
                                            .color(p.text_muted),
                                        );
                                        if let Some(ts) = item.last_read_at {
                                            ui.label(
                                                RichText::new(format!(
                                                    "Read {}",
                                                    format_relative_time(ts)
                                                ))
                                                .size(11.5)
                                                .color(p.secondary),
                                            );
                                        }
                                    });
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            let (ic_r, _) =
                                                ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
                                            paint_icon(
                                                ui.painter(),
                                                ic_r,
                                                Icon::ChevronRight,
                                                p.text_muted,
                                                1.7,
                                            );
                                        },
                                    );
                                });
                            });
                            if ui
                                .interact(
                                    card_resp.response.rect,
                                    ui.id().with(("lib_row", item.id)),
                                    Sense::click(),
                                )
                                .clicked()
                            {
                                open_target = Some(summary_from_library(item));
                            }
                            ui.add_space(6.0);
                        }
                    }
                }
            });

        if let Some(summary) = open_target {
            self.open_details_for_summary(summary, ctx);
        }
    }

    // -------------------------------------------------------------------------
    // Screen 2: RECENTS (matches `recents_controller.xml` — History + Newly Added)
    // -------------------------------------------------------------------------
    fn draw_recents(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let p = self.palette;
        let mut open_search = false;
        let mut open_clear = false;
        let mut open_more = false;

        self.draw_app_bar(ui, "Recents", None, |ui| {
            if icon_button(ui, Icon::MoreVert, p.on_background, 40.0, "More").clicked() {
                open_more = true;
            }
            if self.recents_tab == RecentsTab::History && !self.history.is_empty()
                && icon_button(ui, Icon::Trash, p.text_secondary, 38.0, "Clear history").clicked()
            {
                open_clear = true;
            }
            if icon_button(
                ui,
                if self.recents_search_open {
                    Icon::Close
                } else {
                    Icon::Search
                },
                p.on_background,
                40.0,
                "Search recents",
            )
            .clicked()
            {
                open_search = true;
            }
        });

        if open_search {
            self.recents_search_open = !self.recents_search_open;
            if !self.recents_search_open {
                self.recents_filter.clear();
            }
        }
        if open_clear {
            self.sheet = ActiveSheet::ConfirmClearHistory;
        }
        if open_more {
            self.sheet = ActiveSheet::MoreMenu;
        }

        if self.recents_search_open {
            egui::Frame::new()
                .fill(p.card_container)
                .corner_radius(CornerRadius::same(22))
                .inner_margin(Margin::symmetric(14, 7))
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.recents_filter)
                            .frame(false)
                            .hint_text("Search history or newly added…")
                            .desired_width(ui.available_width()),
                    );
                });
            ui.add_space(6.0);
        }

        segmented_pill_tabs(
            ui,
            p,
            &mut self.recents_tab,
            &[
                (RecentsTab::History, "History"),
                (RecentsTab::NewlyAdded, "Newly Added"),
            ],
        );
        ui.add_space(10.0);

        let filter = self.recents_filter.trim().to_lowercase();
        let mut open_target: Option<MangaSummary> = None;

        match self.recents_tab {
            RecentsTab::History => {
                let entries: Vec<HistoryEntry> = self
                    .history
                    .iter()
                    .filter(|e| {
                        filter.is_empty()
                            || e.manga_title.to_lowercase().contains(&filter)
                            || e.chapter_label.to_lowercase().contains(&filter)
                    })
                    .cloned()
                    .collect();

                if entries.is_empty() {
                    empty_state(
                        ui,
                        p,
                        Icon::Recents,
                        "No reading history yet",
                        "Chapters you open will show up here so you can jump right back in.",
                        None,
                    );
                    return;
                }

                egui::ScrollArea::vertical()
                    .id_salt("recents_history")
                    .show(ui, |ui| {
                        for (idx, entry) in entries.iter().enumerate() {
                            let use_auth = entry.source_type == SOURCE_SUWAYOMI;
                            if let Some(cover) = &entry.cover_url {
                                self.request_image(cover, Some(&entry.manga_url), use_auth, ctx);
                            }
                            let card = container_card(p, 10.0).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (cr, _) =
                                        ui.allocate_exact_size(Vec2::new(54.0, 76.0), Sense::hover());
                                    let tex = entry
                                        .cover_url
                                        .as_deref()
                                        .and_then(|u| self.textures.get(u));
                                    paint_cover_cropped(ui.painter(), cr, tex, p, 8.0, "");
                                    ui.add_space(10.0);
                                    ui.vertical(|ui| {
                                        ui.label(
                                            RichText::new(truncate_chars(&entry.manga_title, 42))
                                                .strong()
                                                .size(14.5)
                                                .color(p.on_background),
                                        );
                                        ui.label(
                                            RichText::new(truncate_chars(&entry.chapter_label, 48))
                                                .size(12.5)
                                                .color(p.text_secondary),
                                        );
                                        ui.add_space(2.0);
                                        let progress_txt = if entry.completed {
                                            "Completed".to_string()
                                        } else if entry.total_pages > 0 {
                                            format!(
                                                "Page {} of {}",
                                                entry.last_page_index + 1,
                                                entry.total_pages
                                            )
                                        } else {
                                            "In progress".to_string()
                                        };
                                        ui.label(
                                            RichText::new(format!(
                                                "{}  •  {}  •  {}",
                                                entry.source_name,
                                                progress_txt,
                                                format_relative_time(entry.last_read_at)
                                            ))
                                            .size(11.3)
                                            .color(if entry.completed {
                                                p.read_green
                                            } else {
                                                p.text_muted
                                            }),
                                        );
                                        // Sleek thin progress bar
                                        if entry.total_pages > 0 {
                                            ui.add_space(4.0);
                                            let frac = if entry.completed {
                                                1.0
                                            } else {
                                                ((entry.last_page_index + 1) as f32
                                                    / entry.total_pages as f32)
                                                    .clamp(0.0, 1.0)
                                            };
                                            let bw = ui.available_width().min(180.0);
                                            let (br, _) =
                                                ui.allocate_exact_size(Vec2::new(bw, 3.0), Sense::hover());
                                            ui.painter().rect_filled(br, 1.5, p.surface_variant);
                                            let filled = Rect::from_min_size(
                                                br.min,
                                                Vec2::new(bw * frac, 3.0),
                                            );
                                            ui.painter().rect_filled(
                                                filled,
                                                1.5,
                                                if entry.completed {
                                                    p.read_green
                                                } else {
                                                    p.secondary
                                                },
                                            );
                                        }
                                    });
                                });
                            });
                            if ui
                                .interact(
                                    card.response.rect,
                                    ui.id().with(("hist_row", idx, &entry.chapter_remote_id)),
                                    Sense::click(),
                                )
                                .clicked()
                            {
                                open_target = Some(MangaSummary {
                                    source_type: entry.source_type.clone(),
                                    source_id: entry.source_id.clone(),
                                    source_name: entry.source_name.clone(),
                                    remote_id: entry.manga_remote_id.clone(),
                                    title: entry.manga_title.clone(),
                                    url: entry.manga_url.clone(),
                                    cover_url: entry.cover_url.clone(),
                                    description: None,
                                });
                            }
                            ui.add_space(6.0);
                        }
                    });
            }
            RecentsTab::NewlyAdded => {
                let mut added: Vec<LibraryManga> = self
                    .library_items
                    .iter()
                    .filter(|m| filter.is_empty() || m.title.to_lowercase().contains(&filter))
                    .cloned()
                    .collect();
                added.sort_by(|a, b| b.date_added.cmp(&a.date_added));

                if added.is_empty() {
                    empty_state(
                        ui,
                        p,
                        Icon::Library,
                        "Nothing added yet",
                        "Titles you add to your library appear here sorted by date added.",
                        None,
                    );
                    return;
                }

                egui::ScrollArea::vertical()
                    .id_salt("recents_added")
                    .show(ui, |ui| {
                        for item in &added {
                            let use_auth = item.source_type == SOURCE_SUWAYOMI;
                            if let Some(cover) = &item.cover_url {
                                self.request_image(cover, Some(&item.url), use_auth, ctx);
                            }
                            let card = container_card(p, 10.0).show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (cr, _) =
                                        ui.allocate_exact_size(Vec2::new(50.0, 70.0), Sense::hover());
                                    let tex = item
                                        .cover_url
                                        .as_deref()
                                        .and_then(|u| self.textures.get(u));
                                    paint_cover_cropped(ui.painter(), cr, tex, p, 8.0, "");
                                    ui.add_space(10.0);
                                    ui.vertical(|ui| {
                                        ui.label(
                                            RichText::new(&item.title)
                                                .strong()
                                                .size(14.5)
                                                .color(p.on_background),
                                        );
                                        ui.label(
                                            RichText::new(format!(
                                                "{}  •  Added {}",
                                                item.source_name,
                                                format_relative_time(item.date_added)
                                            ))
                                            .size(12.0)
                                            .color(p.text_muted),
                                        );
                                    });
                                });
                            });
                            if ui
                                .interact(
                                    card.response.rect,
                                    ui.id().with(("added_row", item.id)),
                                    Sense::click(),
                                )
                                .clicked()
                            {
                                open_target = Some(summary_from_library(item));
                            }
                            ui.add_space(6.0);
                        }
                    });
            }
        }

        if let Some(summary) = open_target {
            self.open_details_for_summary(summary, ctx);
        }
    }

    // -------------------------------------------------------------------------
    // Screen 3: BROWSE (matches `browse_controller.xml` + `extension_card_item.xml`)
    // -------------------------------------------------------------------------
    fn draw_browse(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let p = self.palette;
        let mut open_more = false;
        let mut refresh_repo = false;

        self.draw_app_bar(ui, "Browse", None, |ui| {
            if icon_button(ui, Icon::MoreVert, p.on_background, 40.0, "More").clicked() {
                open_more = true;
            }
            if self.browse_tab == BrowseTab::Extensions
                && icon_button(ui, Icon::Refresh, p.on_background, 38.0, "Refresh extensions")
                    .clicked()
            {
                refresh_repo = true;
            }
        });

        if open_more {
            self.sheet = ActiveSheet::MoreMenu;
        }
        if refresh_repo && !self.repo_loading {
            self.fetch_aidoku_repo(ctx);
        }

        let ext_label = if self.installed_sources.is_empty() {
            "Extensions".to_string()
        } else {
            format!("Extensions ({})", self.installed_sources.len())
        };
        let prev_tab = self.browse_tab;
        segmented_pill_tabs(
            ui,
            p,
            &mut self.browse_tab,
            &[
                (BrowseTab::Sources, "Sources"),
                (BrowseTab::Extensions, ext_label.as_str()),
            ],
        );
        if self.browse_tab == BrowseTab::Extensions
            && prev_tab != BrowseTab::Extensions
            && self.repo_sources.is_empty()
            && !self.repo_loading
        {
            self.fetch_aidoku_repo(ctx);
        }

        ui.add_space(10.0);
        match self.browse_tab {
            BrowseTab::Sources => self.draw_sources_tab(ui, ctx),
            BrowseTab::Extensions => self.draw_extensions_tab(ui, ctx),
        }
    }

    fn draw_sources_tab(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let p = self.palette;
        if self.installed_sources.is_empty() && self.suwayomi_sources.is_empty() {
            if empty_state(
                ui,
                p,
                Icon::Extension,
                "No sources installed",
                "Install Indonesian or English Aidoku .aix packages to browse and search manga.",
                Some("Open Extensions"),
            ) {
                self.browse_tab = BrowseTab::Extensions;
                if self.repo_sources.is_empty() && !self.repo_loading {
                    self.fetch_aidoku_repo(ctx);
                }
            }
            return;
        }

        let installed = self.installed_sources.clone();
        let suwayomi = self.suwayomi_sources.clone();
        let mut launch_source: Option<SelectedSource> = None;

        egui::ScrollArea::vertical()
            .id_salt("sources_list")
            .show(ui, |ui| {
                if !installed.is_empty() {
                    ui.label(
                        RichText::new("AIDOKU SOURCES")
                            .size(11.5)
                            .strong()
                            .color(p.secondary),
                    );
                    ui.add_space(4.0);
                    for src in installed {
                        let card = container_card(p, 10.0).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (ic_r, _) =
                                    ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
                                ui.painter().rect_filled(ic_r, 10.0, p.secondary_container);
                                let initial = src
                                    .name
                                    .chars()
                                    .next()
                                    .map(|c| c.to_uppercase().to_string())
                                    .unwrap_or_else(|| "A".to_string());
                                ui.painter().text(
                                    ic_r.center(),
                                    Align2::CENTER_CENTER,
                                    initial,
                                    FontId::proportional(17.0),
                                    p.secondary,
                                );
                                ui.add_space(10.0);
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(&src.name)
                                            .strong()
                                            .size(15.0)
                                            .color(p.on_background),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "{}  •  v{}",
                                            src.languages.join(", ").to_uppercase(),
                                            src.version
                                        ))
                                        .size(12.0)
                                        .color(p.text_muted),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if pill_button(
                                            ui,
                                            "Browse",
                                            None,
                                            p.secondary_container,
                                            p.secondary,
                                            None,
                                            32.0,
                                        )
                                        .clicked()
                                        {
                                            launch_source =
                                                Some(SelectedSource::Aidoku(src.clone()));
                                        }
                                    },
                                );
                            });
                        });
                        if ui
                            .interact(
                                card.response.rect,
                                ui.id().with(("src_row", &src.id)),
                                Sense::click(),
                            )
                            .clicked()
                        {
                            launch_source = Some(SelectedSource::Aidoku(src));
                        }
                        ui.add_space(6.0);
                    }
                }

                if !suwayomi.is_empty() {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("SUWAYOMI SERVER")
                            .size(11.5)
                            .strong()
                            .color(p.secondary),
                    );
                    ui.add_space(4.0);
                    for src in suwayomi {
                        let cand = SelectedSource::Suwayomi {
                            id: src.id.clone(),
                            name: src.name.clone(),
                        };
                        let card = container_card(p, 10.0).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (ic_r, _) =
                                    ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
                                ui.painter().rect_filled(ic_r, 10.0, p.surface_variant);
                                ui.painter().text(
                                    ic_r.center(),
                                    Align2::CENTER_CENTER,
                                    "S",
                                    FontId::proportional(17.0),
                                    p.primary,
                                );
                                ui.add_space(10.0);
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(&src.name)
                                            .strong()
                                            .size(15.0)
                                            .color(p.on_background),
                                    );
                                    ui.label(
                                        RichText::new(src.lang.to_uppercase())
                                            .size(12.0)
                                            .color(p.text_muted),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if pill_button(
                                            ui,
                                            "Browse",
                                            None,
                                            p.secondary_container,
                                            p.secondary,
                                            None,
                                            32.0,
                                        )
                                        .clicked()
                                        {
                                            launch_source = Some(cand.clone());
                                        }
                                    },
                                );
                            });
                        });
                        if ui
                            .interact(
                                card.response.rect,
                                ui.id().with(("suwa_row", &src.id)),
                                Sense::click(),
                            )
                            .clicked()
                        {
                            launch_source = Some(cand);
                        }
                        ui.add_space(6.0);
                    }
                }
            });

        if let Some(src) = launch_source {
            self.open_source_search(src);
        }
    }

    fn draw_extensions_tab(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let p = self.palette;

        // Language filter pills
        ui.horizontal_wrapped(|ui| {
            for (code, label) in [("id", "Indonesian"), ("en", "English"), ("all", "All")] {
                let sel = self.repo_lang_filter == code;
                let bg = if sel {
                    p.secondary_container
                } else {
                    p.card_container
                };
                let fg = if sel { p.secondary } else { p.text_secondary };
                if pill_button(ui, label, None, bg, fg, None, 32.0).clicked() {
                    self.repo_lang_filter = code.to_string();
                }
            }
            if self.repo_loading {
                ui.spinner();
            }
        });

        ui.add_space(6.0);
        egui::Frame::new()
            .fill(p.card_container)
            .corner_radius(CornerRadius::same(22))
            .inner_margin(Margin::symmetric(14, 7))
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.repo_filter_text)
                        .frame(false)
                        .hint_text("Filter Aidoku Community sources…")
                        .desired_width(ui.available_width()),
                );
            });

        if let Some(err) = &self.repo_error {
            ui.add_space(6.0);
            ui.label(RichText::new(err).color(p.error).size(12.5));
        }

        ui.add_space(8.0);
        let filter = self.repo_filter_text.trim().to_lowercase();
        let lang = self.repo_lang_filter.clone();
        let entries: Vec<AidokuSourceEntry> = self
            .repo_sources
            .iter()
            .filter(|s| s.supports_language(&lang))
            .filter(|s| {
                filter.is_empty()
                    || s.name.to_lowercase().contains(&filter)
                    || s.id.to_lowercase().contains(&filter)
            })
            .cloned()
            .collect();

        if entries.is_empty() && !self.repo_loading {
            if empty_state(
                ui,
                p,
                Icon::Extension,
                "No extensions loaded",
                "Tap Refresh to fetch the Aidoku Community source catalog.",
                Some("Refresh Repo"),
            ) {
                self.fetch_aidoku_repo(ctx);
            }
            return;
        }

        let mut to_install: Option<AidokuSourceEntry> = None;
        let mut to_uninstall: Option<String> = None;
        let mut to_open_search: Option<InstalledAidokuSource> = None;

        egui::ScrollArea::vertical()
            .id_salt("extensions_list")
            .show(ui, |ui| {
                for entry in entries {
                    if !entry.icon_url.is_empty() {
                        self.request_image(&entry.icon_url, None, false, ctx);
                    }
                    let installed = self.find_installed_source(&entry.id);
                    let installing = self.installing_source_ids.contains(&entry.id);

                    container_card(p, 10.0).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (ic_r, _) =
                                ui.allocate_exact_size(Vec2::splat(42.0), Sense::hover());
                            let tex = (!entry.icon_url.is_empty())
                                .then_some(entry.icon_url.as_str())
                                .and_then(|u| self.textures.get(u));
                            let initial = entry
                                .name
                                .chars()
                                .next()
                                .map(|c| c.to_uppercase().to_string())
                                .unwrap_or_default();
                            paint_cover_cropped(ui.painter(), ic_r, tex, p, 9.0, &initial);
                            ui.add_space(10.0);
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(truncate_chars(&entry.name, 26))
                                        .strong()
                                        .size(14.5)
                                        .color(p.on_background),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "{}  •  v{}",
                                        entry.languages.join(", ").to_uppercase(),
                                        entry.version
                                    ))
                                    .size(12.0)
                                    .color(p.text_muted),
                                );
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if installing {
                                        ui.spinner();
                                    } else if let Some(inst) = installed {
                                        if icon_button(
                                            ui,
                                            Icon::Trash,
                                            p.text_muted,
                                            32.0,
                                            "Uninstall",
                                        )
                                        .clicked()
                                        {
                                            to_uninstall = Some(inst.id.clone());
                                        }
                                        if pill_button(
                                            ui,
                                            "Open",
                                            None,
                                            p.secondary_container,
                                            p.secondary,
                                            None,
                                            30.0,
                                        )
                                        .clicked()
                                        {
                                            to_open_search = Some(inst);
                                        }
                                    } else if pill_button(
                                        ui,
                                        "Install",
                                        None,
                                        Color32::TRANSPARENT,
                                        p.secondary,
                                        Some(with_alpha(p.secondary, 150)),
                                        30.0,
                                    )
                                    .clicked()
                                    {
                                        to_install = Some(entry.clone());
                                    }
                                },
                            );
                        });
                    });
                    ui.add_space(5.0);
                }
            });

        if let Some(entry) = to_install {
            self.install_aidoku_source(entry, ctx);
        }
        if let Some(id) = to_uninstall {
            let _ = repo::uninstall_source(&self.sources_dir(), &id);
            self.refresh_installed_sources();
        }
        if let Some(src) = to_open_search {
            self.open_source_search(SelectedSource::Aidoku(src));
        }
    }

    // -------------------------------------------------------------------------
    // Screen 3b: SOURCE SEARCH (matches `browse_source_controller.xml` cover grid)
    // -------------------------------------------------------------------------
    fn draw_source_search(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let p = self.palette;
        let source_title = self
            .selected_source
            .as_ref()
            .map(|s| s.label())
            .unwrap_or_else(|| "Source".to_string());
        let source_lang = self
            .selected_source
            .as_ref()
            .map(|s| s.lang_label())
            .unwrap_or_default();

        let mut go_back = false;
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), TOP_BAR_HEIGHT),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                if icon_button(ui, Icon::Back, p.on_background, 40.0, "Back").clicked() {
                    go_back = true;
                }
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(truncate_chars(&source_title, 26))
                            .size(18.0)
                            .strong()
                            .color(p.on_background),
                    );
                    if !source_lang.is_empty() {
                        ui.label(
                            RichText::new(source_lang.to_uppercase())
                                .size(11.0)
                                .color(p.text_muted),
                        );
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.search_loading {
                        ui.spinner();
                    }
                });
            },
        );
        if go_back {
            self.navigate_to(ActiveView::Browse);
            return;
        }

        // Rounded search input + Go pill button
        let mut trigger_search = false;
        ui.horizontal(|ui| {
            let input_w = (ui.available_width() - 94.0).max(120.0);
            egui::Frame::new()
                .fill(p.card_container)
                .corner_radius(CornerRadius::same(22))
                .inner_margin(Margin::symmetric(14, 7))
                .show(ui, |ui| {
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut self.search_query)
                            .frame(false)
                            .hint_text("Search manga title…")
                            .desired_width(input_w - 28.0),
                    );
                    if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        trigger_search = true;
                    }
                });
            let can_search = !self.search_query.trim().is_empty() && !self.search_loading;
            let bg = if can_search {
                p.secondary
            } else {
                p.card_container
            };
            let fg = if can_search {
                p.on_secondary
            } else {
                p.text_muted
            };
            if pill_button(ui, "Search", None, bg, fg, None, 36.0).clicked() && can_search {
                trigger_search = true;
            }
        });
        if trigger_search {
            self.start_search(ctx);
        }

        if let Some(err) = &self.search_error {
            ui.add_space(6.0);
            ui.label(RichText::new(err).color(p.error).size(12.5));
        }

        ui.add_space(10.0);
        if self.search_results.is_empty() && !self.search_loading && self.search_error.is_none() {
            empty_state(
                ui,
                p,
                Icon::Search,
                "Search this source",
                "Enter a manga title above to fetch results from the Aidoku source.",
                None,
            );
            return;
        }

        let results = self.search_results.clone();
        let mut open_target: Option<MangaSummary> = None;

        egui::ScrollArea::vertical()
            .id_salt("source_search_grid")
            .show(ui, |ui| {
                let avail_w = ui.available_width();
                let cols = self.grid_columns_for_width(avail_w);
                let gap = 8.0;
                let card_w = ((avail_w - gap * (cols.saturating_sub(1) as f32)) / cols as f32)
                    .floor()
                    .max(88.0);
                for chunk in results.chunks(cols) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for manga in chunk {
                            let use_auth = manga.source_type == SOURCE_SUWAYOMI;
                            if let Some(cover) = &manga.cover_url {
                                self.request_image(cover, Some(&manga.url), use_auth, ctx);
                            }
                            let tex = manga
                                .cover_url
                                .as_deref()
                                .and_then(|u| self.textures.get(u));
                            let in_lib = self
                                .library_items
                                .iter()
                                .any(|l| l.source_id == manga.source_id && l.remote_id == manga.remote_id);
                            let action = manga_grid_card(
                                ui,
                                p,
                                card_w,
                                true,
                                &manga.title,
                                &manga.source_name,
                                in_lib.then_some("In Library"),
                                false,
                                tex,
                            );
                            if action.open_details {
                                open_target = Some(manga.clone());
                            }
                        }
                    });
                    ui.add_space(gap);
                }
            });

        if let Some(summary) = open_target {
            self.open_details_for_summary(summary, ctx);
        }
    }

    // -------------------------------------------------------------------------
    // Screen 4: MANGA DETAILS (matches `manga_header_item.xml` + `chapters_item.xml`)
    // -------------------------------------------------------------------------
    fn draw_details(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let p = self.palette;
        let Some(details) = self.detail_manga.clone() else {
            empty_state(ui, p, Icon::Info, "No manga selected", "", None);
            return;
        };

        let use_auth = details.source_type == SOURCE_SUWAYOMI;
        if let Some(cover) = &details.cover_url {
            self.request_image(cover, Some(&details.url), use_auth, ctx);
        }

        let mut chapter_to_open: Option<(Vec<ChapterInfo>, usize)> = None;
        let mut go_back = false;

        // Build sorted display chapter list keeping original indices
        let mut display_chapters: Vec<(usize, ChapterInfo)> =
            self.detail_chapters.iter().cloned().enumerate().collect();
        match self.settings.chapter_sort {
            ChapterSort::SourceOrder => {}
            ChapterSort::NewestFirst => {
                display_chapters.sort_by(|a, b| compare_chapter_num_desc(&a.1, &b.1));
            }
            ChapterSort::OldestFirst => {
                display_chapters.sort_by(|a, b| compare_chapter_num_desc(&b.1, &a.1));
            }
        }

        egui::ScrollArea::vertical()
            .id_salt("details_scroll")
            .show(ui, |ui| {
                // Hero backdrop area (`backdrop` + `backdrop_gradient` from `manga_header_item.xml`)
                let hero_w = ui.available_width();
                let hero_start = ui.cursor().min;
                let hero_h = 228.0;
                let hero_rect = Rect::from_min_size(hero_start, Vec2::new(hero_w, hero_h));
                if let Some(tex) = details.cover_url.as_deref().and_then(|u| self.textures.get(u)) {
                    let uv = crate::ui_widgets::center_crop_uv(tex.size_vec2(), hero_rect.size());
                    ui.painter().image(
                        tex.id(),
                        hero_rect,
                        uv,
                        Color32::from_rgba_unmultiplied(255, 255, 255, 42),
                    );
                } else {
                    ui.painter()
                        .rect_filled(hero_rect, 0.0, with_alpha(p.primary, 28));
                }
                paint_vertical_gradient(
                    ui.painter(),
                    hero_rect,
                    with_alpha(p.background, 40),
                    p.background,
                );

                // Floating top bar over backdrop
                ui.horizontal(|ui| {
                    if icon_button(ui, Icon::Back, p.on_background, 40.0, "Back").clicked() {
                        go_back = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.detail_loading {
                            ui.spinner();
                        } else if icon_button(ui, Icon::Refresh, p.on_background, 38.0, "Refresh")
                            .clicked()
                        {
                            self.open_details_for_summary(
                                MangaSummary {
                                    source_type: details.source_type.clone(),
                                    source_id: details.source_id.clone(),
                                    source_name: details.source_name.clone(),
                                    remote_id: details.remote_id.clone(),
                                    title: details.title.clone(),
                                    url: details.url.clone(),
                                    cover_url: details.cover_url.clone(),
                                    description: details.description.clone(),
                                },
                                ctx,
                            );
                        }
                    });
                });
                ui.add_space(6.0);

                // Cover card + metadata
                ui.horizontal(|ui| {
                    ui.add_space(4.0);
                    let (cr, _) = ui.allocate_exact_size(Vec2::new(104.0, 150.0), Sense::hover());
                    let tex = details
                        .cover_url
                        .as_deref()
                        .and_then(|u| self.textures.get(u));
                    paint_cover_cropped(ui.painter(), cr, tex, p, 10.0, &details.title);
                    ui.painter().rect_stroke(
                        cr,
                        10.0,
                        Stroke::new(1.0_f32, p.divider),
                        egui::StrokeKind::Inside,
                    );

                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(&details.title)
                                .size(19.0)
                                .strong()
                                .color(p.on_background),
                        );
                        ui.add_space(3.0);
                        if !details.authors.is_empty() {
                            ui.label(
                                RichText::new(details.authors.join(", "))
                                    .size(13.0)
                                    .color(p.text_secondary),
                            );
                        }
                        if !details.artists.is_empty() && details.artists != details.authors {
                            ui.label(
                                RichText::new(details.artists.join(", "))
                                    .size(12.5)
                                    .color(p.text_muted),
                            );
                        }
                        ui.add_space(4.0);
                        let mut meta = Vec::new();
                        if let Some(st) = &details.status {
                            if !st.trim().is_empty() {
                                meta.push(st.trim().to_string());
                            }
                        }
                        meta.push(details.source_name.clone());
                        ui.label(
                            RichText::new(meta.join("  •  "))
                                .size(12.5)
                                .color(p.primary),
                        );
                    });
                });

                ui.add_space(14.0);

                // Action button row (`button_layout` in `manga_header_item.xml`)
                let is_fav = self
                    .detail_library_entry
                    .as_ref()
                    .map(|m| m.favorite)
                    .unwrap_or(false);
                ui.horizontal_wrapped(|ui| {
                    let (fav_lbl, fav_icon, fav_bg, fav_fg, fav_border) = if is_fav {
                        (
                            "In library",
                            Icon::HeartFilled,
                            p.secondary_container,
                            p.secondary,
                            Some(with_alpha(p.secondary, 120)),
                        )
                    } else {
                        (
                            "Add to library",
                            Icon::Heart,
                            Color32::TRANSPARENT,
                            p.on_background,
                            Some(p.divider),
                        )
                    };
                    if pill_button(ui, fav_lbl, Some(fav_icon), fav_bg, fav_fg, fav_border, 38.0)
                        .clicked()
                    {
                        let _ = self.db.set_favorite(&details, !is_fav);
                        self.refresh_detail_db_state();
                        self.refresh_library();
                    }
                    if is_fav
                        && pill_button(
                            ui,
                            "Categories",
                            Some(Icon::Category),
                            Color32::TRANSPARENT,
                            p.text_secondary,
                            Some(p.divider),
                            38.0,
                        )
                        .clicked()
                    {
                        self.sheet = ActiveSheet::MangaCategories;
                    }
                    if !self.detail_chapters.is_empty() {
                        // Pick first unread/in-progress chapter or first chapter
                        let resume_pos = self
                            .detail_chapters
                            .iter()
                            .enumerate()
                            .find(|(_, c)| {
                                self.detail_progress
                                    .get(&c.remote_id)
                                    .is_some_and(|pr| !pr.completed)
                            })
                            .map(|(i, _)| (i, "Resume"))
                            .unwrap_or((0, "Read"));
                        if pill_button(
                            ui,
                            resume_pos.1,
                            Some(Icon::Play),
                            p.secondary,
                            p.on_secondary,
                            None,
                            38.0,
                        )
                        .clicked()
                        {
                            chapter_to_open = Some((self.detail_chapters.clone(), resume_pos.0));
                        }
                    }
                });

                // Expandable description (`manga_summary` + `more_button`)
                if let Some(desc) = &details.description {
                    let trimmed = desc.trim();
                    if !trimmed.is_empty() {
                        ui.add_space(12.0);
                        ui.label(
                            RichText::new("Description")
                                .size(14.0)
                                .strong()
                                .color(p.on_background),
                        );
                        ui.add_space(3.0);
                        let shown = if self.description_expanded {
                            trimmed.to_string()
                        } else {
                            truncate_chars(trimmed, 180)
                        };
                        ui.label(RichText::new(shown).size(13.0).color(p.text_secondary));
                        if trimmed.chars().count() > 180 {
                            let (lbl, ic) = if self.description_expanded {
                                ("Less", Icon::ChevronUp)
                            } else {
                                ("More", Icon::ChevronDown)
                            };
                            if pill_button(
                                ui,
                                lbl,
                                Some(ic),
                                Color32::TRANSPARENT,
                                p.secondary,
                                None,
                                28.0,
                            )
                            .clicked()
                            {
                                self.description_expanded = !self.description_expanded;
                            }
                        }
                    }
                }

                ui.add_space(14.0);
                ui.separator();
                ui.add_space(6.0);

                // Chapters header + Sort toggle
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{} chapters", self.detail_chapters.len()))
                            .size(16.0)
                            .strong()
                            .color(p.on_background),
                    );
                    if self.detail_loading {
                        ui.spinner();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if pill_button(
                            ui,
                            self.settings.chapter_sort.label(),
                            Some(Icon::Sort),
                            p.card_container,
                            p.text_secondary,
                            None,
                            30.0,
                        )
                        .clicked()
                        {
                            self.settings.chapter_sort = self.settings.chapter_sort.cycle();
                            self.save_settings_quiet();
                        }
                    });
                });
                ui.add_space(6.0);

                if let Some(err) = &self.detail_error {
                    ui.label(RichText::new(err).color(p.error).size(13.0));
                }

                if display_chapters.is_empty() && !self.detail_loading && self.detail_error.is_none()
                {
                    empty_state(
                        ui,
                        p,
                        Icon::Library,
                        "No chapters found",
                        "This source returned an empty chapter list.",
                        None,
                    );
                }

                // Rounded chapter container cards (`chapters_item.xml`)
                for (orig_idx, chapter) in &display_chapters {
                    let progress = self.detail_progress.get(&chapter.remote_id);
                    let completed = progress.is_some_and(|pr| pr.completed);
                    let title_color = if completed {
                        p.text_muted
                    } else {
                        p.on_background
                    };

                    let card = container_card(p, 11.0).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            // Unread dot indicator (`secondary`)
                            let (dot_r, _) =
                                ui.allocate_exact_size(Vec2::new(10.0, 20.0), Sense::hover());
                            if !completed {
                                ui.painter().circle_filled(dot_r.center(), 3.6, p.secondary);
                            }
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(truncate_chars(&chapter.display_label(), 44))
                                        .size(14.0)
                                        .color(title_color),
                                );
                                let mut sub = Vec::new();
                                if let Some(pr) = progress {
                                    if pr.completed {
                                        sub.push("Read".to_string());
                                    } else if pr.total_pages > 0 {
                                        sub.push(format!(
                                            "Page {} / {}",
                                            pr.last_page_index + 1,
                                            pr.total_pages
                                        ));
                                    }
                                }
                                if let Some(sc) = &chapter.scanlator {
                                    if !sc.trim().is_empty() {
                                        sub.push(sc.trim().to_string());
                                    }
                                }
                                if let Some(pc) = chapter.page_count {
                                    sub.push(format!("{pc}p"));
                                }
                                if !sub.is_empty() {
                                    ui.label(
                                        RichText::new(sub.join("  •  "))
                                            .size(11.8)
                                            .color(if completed {
                                                p.text_muted
                                            } else {
                                                p.text_secondary
                                            }),
                                    );
                                }
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let (ic_r, _) =
                                        ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                                    paint_icon(
                                        ui.painter(),
                                        ic_r,
                                        Icon::ChevronRight,
                                        p.text_muted,
                                        1.6,
                                    );
                                },
                            );
                        });
                    });

                    if ui
                        .interact(
                            card.response.rect,
                            ui.id().with(("chap_row", *orig_idx, &chapter.remote_id)),
                            Sense::click(),
                        )
                        .clicked()
                    {
                        chapter_to_open = Some((self.detail_chapters.clone(), *orig_idx));
                    }
                    ui.add_space(4.0);
                }
                ui.add_space(16.0);
            });

        if go_back {
            self.navigate_to(self.previous_view);
            return;
        }
        if let Some((list, idx)) = chapter_to_open {
            self.open_reader(details, list, idx, ctx);
        }
    }

    // -------------------------------------------------------------------------
    // Screen 5: READER (edge-to-edge + floating `reader_nav.xml` pill overlay)
    // -------------------------------------------------------------------------
    fn draw_reader(&mut self, ctx: &egui::Context) {
        let p = self.palette;
        let mut exit_reader = false;
        let mut page_changed = false;
        let mut switch_chapter: Option<(MangaDetails, Vec<ChapterInfo>, usize)> = None;
        let mut images_to_fetch: Vec<(String, Option<String>, bool)> = Vec::new();

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.reader_bg).inner_margin(Margin::ZERO))
            .show(ctx, |ui| {
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    exit_reader = true;
                }
                let go_prev_key = ui.input(|i| {
                    i.key_pressed(egui::Key::ArrowLeft) || i.key_pressed(egui::Key::A)
                });
                let go_next_key = ui.input(|i| {
                    i.key_pressed(egui::Key::ArrowRight)
                        || i.key_pressed(egui::Key::D)
                        || i.key_pressed(egui::Key::Space)
                });

                let Some(reader) = &mut self.reader else {
                    return;
                };
                let use_auth = reader.manga.source_type == SOURCE_SUWAYOMI;
                let referer = Some(reader.manga.url.clone());

                if reader.loading {
                    ui.centered_and_justified(|ui| {
                        ui.vertical_centered(|ui| {
                            ui.add_space(ui.available_height() * 0.42);
                            ui.spinner();
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new("Loading chapter pages…")
                                    .color(Color32::from_gray(200)),
                            );
                        });
                    });
                    reader.overlay_visible = true;
                } else if let Some(err) = &reader.error {
                    ui.centered_and_justified(|ui| {
                        ui.vertical_centered(|ui| {
                            ui.add_space(ui.available_height() * 0.38);
                            ui.label(RichText::new(err).color(p.error).size(14.0));
                        });
                    });
                    reader.overlay_visible = true;
                } else if !reader.pages.is_empty() {
                    let total = reader.pages.len();
                    if go_prev_key && reader.current_page > 0 {
                        reader.current_page -= 1;
                        page_changed = true;
                    }
                    if go_next_key && reader.current_page + 1 < total {
                        reader.current_page += 1;
                        page_changed = true;
                    }

                    match reader.mode {
                        ReadingMode::SinglePage => {
                            let current_url = reader.pages[reader.current_page].url.clone();
                            images_to_fetch.push((current_url.clone(), referer.clone(), use_auth));
                            if reader.current_page + 1 < total {
                                images_to_fetch.push((
                                    reader.pages[reader.current_page + 1].url.clone(),
                                    referer.clone(),
                                    use_auth,
                                ));
                            }
                            if reader.current_page > 0 {
                                images_to_fetch.push((
                                    reader.pages[reader.current_page - 1].url.clone(),
                                    referer.clone(),
                                    use_auth,
                                ));
                            }

                            let avail = ui.available_size();
                            let (area_rect, resp) = ui.allocate_exact_size(avail, Sense::click());
                            if resp.clicked() {
                                if let Some(pos) = resp.interact_pointer_pos() {
                                    let zone = tap_zone(pos.x, area_rect.left(), area_rect.width());
                                    match zone {
                                        TapZone::Left => {
                                            if reader.current_page > 0 {
                                                reader.current_page -= 1;
                                                page_changed = true;
                                            }
                                        }
                                        TapZone::Center => {
                                            reader.overlay_visible = !reader.overlay_visible;
                                        }
                                        TapZone::Right => {
                                            if reader.current_page + 1 < total {
                                                reader.current_page += 1;
                                                page_changed = true;
                                            }
                                        }
                                    }
                                }
                            }

                            if let Some(tex) = self.textures.get(&current_url) {
                                let size = fit_within(tex.size_vec2(), avail);
                                let image_rect =
                                    Rect::from_center_size(area_rect.center(), size);
                                ui.painter().image(
                                    tex.id(),
                                    image_rect,
                                    Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
                                    Color32::WHITE,
                                );
                            } else if self.failed_images.contains(&current_url) {
                                ui.painter().text(
                                    area_rect.center(),
                                    Align2::CENTER_CENTER,
                                    "Failed to load page image",
                                    FontId::proportional(15.0),
                                    p.error,
                                );
                            } else {
                                ui.painter().text(
                                    area_rect.center(),
                                    Align2::CENTER_CENTER,
                                    format!("Loading page {}…", reader.current_page + 1),
                                    FontId::proportional(14.5),
                                    Color32::from_gray(200),
                                );
                            }
                        }
                        ReadingMode::VerticalScroll => {
                            let page_urls: Vec<String> =
                                reader.pages.iter().map(|pg| pg.url.clone()).collect();
                            for url in &page_urls {
                                images_to_fetch.push((url.clone(), referer.clone(), use_auth));
                            }
                            let scroll_resp = egui::ScrollArea::vertical()
                                .id_salt("reader_vertical_scroll")
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.y = 0.0;
                                    let max_w = ui.available_width().min(980.0);
                                    for (idx, url) in page_urls.iter().enumerate() {
                                        let r = ui.vertical_centered(|ui| {
                                            if let Some(tex) = self.textures.get(url) {
                                                let orig = tex.size_vec2();
                                                let scale = (max_w / orig.x.max(1.0)).min(2.0);
                                                let img_r = ui.add(
                                                    egui::Image::new((tex.id(), orig * scale))
                                                        .sense(Sense::click()),
                                                );
                                                if img_r.clicked() {
                                                    reader.overlay_visible =
                                                        !reader.overlay_visible;
                                                }
                                            } else if self.failed_images.contains(url) {
                                                ui.add_space(20.0);
                                                ui.label(
                                                    RichText::new(format!(
                                                        "Failed to load page {}",
                                                        idx + 1
                                                    ))
                                                    .color(p.error),
                                                );
                                                ui.add_space(20.0);
                                            } else {
                                                ui.add_space(48.0);
                                                ui.spinner();
                                                ui.label(
                                                    RichText::new(format!("Page {}", idx + 1))
                                                        .color(Color32::from_gray(160))
                                                        .size(12.0),
                                                );
                                                ui.add_space(48.0);
                                            }
                                        });
                                        let _ = r;
                                    }
                                });
                            let _ = scroll_resp;
                        }
                    }
                }

                // Subtle bottom page indicator when overlay is hidden (`page_number` in `reader_activity.xml`)
                if !reader.overlay_visible && !reader.pages.is_empty() {
                    let screen = ctx.screen_rect();
                    let label = format!("{} / {}", reader.current_page + 1, reader.pages.len());
                    egui::Area::new(egui::Id::new("reader_page_pill"))
                        .order(egui::Order::Foreground)
                        .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -14.0))
                        .show(ctx, |ui| {
                            egui::Frame::new()
                                .fill(Color32::from_rgba_unmultiplied(0, 0, 0, 165))
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(Margin::symmetric(10, 4))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(label)
                                            .size(12.0)
                                            .strong()
                                            .color(Color32::WHITE),
                                    );
                                });
                        });
                    let _ = screen;
                }

                // Floating Material 3 Reader Overlay (top bar + `reader_nav.xml` bottom pill)
                if reader.overlay_visible {
                    let screen = ctx.screen_rect();
                    let overlay_bg = with_alpha(p.surface, 238);

                    // Top floating toolbar
                    egui::Area::new(egui::Id::new("reader_top_bar"))
                        .order(egui::Order::Tooltip)
                        .fixed_pos(screen.min)
                        .show(ctx, |ui| {
                            ui.set_width(screen.width());
                            egui::Frame::new()
                                .fill(overlay_bg)
                                .stroke(Stroke::new(0.5_f32, p.divider))
                                .inner_margin(Margin::symmetric(6, 8))
                                .show(ui, |ui| {
                                    ui.set_width(screen.width() - 12.0);
                                    ui.horizontal(|ui| {
                                        if icon_button(
                                            ui,
                                            Icon::Back,
                                            p.on_background,
                                            40.0,
                                            "Close reader",
                                        )
                                        .clicked()
                                        {
                                            exit_reader = true;
                                        }
                                        ui.vertical(|ui| {
                                            ui.label(
                                                RichText::new(truncate_chars(
                                                    &reader.manga.title,
                                                    26,
                                                ))
                                                .size(15.5)
                                                .strong()
                                                .color(p.on_background),
                                            );
                                            ui.label(
                                                RichText::new(truncate_chars(
                                                    &reader.chapter.display_label(),
                                                    32,
                                                ))
                                                .size(12.0)
                                                .color(p.text_secondary),
                                            );
                                        });
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                let (lbl, ic) = match reader.mode {
                                                    ReadingMode::VerticalScroll => {
                                                        ("Scroll", Icon::ScrollMode)
                                                    }
                                                    ReadingMode::SinglePage => {
                                                        ("Paged", Icon::SinglePageMode)
                                                    }
                                                };
                                                if pill_button(
                                                    ui,
                                                    lbl,
                                                    Some(ic),
                                                    p.secondary_container,
                                                    p.secondary,
                                                    None,
                                                    34.0,
                                                )
                                                .clicked()
                                                {
                                                    reader.mode = match reader.mode {
                                                        ReadingMode::SinglePage => {
                                                            ReadingMode::VerticalScroll
                                                        }
                                                        ReadingMode::VerticalScroll => {
                                                            ReadingMode::SinglePage
                                                        }
                                                    };
                                                }
                                            },
                                        );
                                    });
                                });
                        });

                    // Bottom floating pill seekbar (`reader_nav.xml`)
                    if !reader.pages.is_empty() {
                        let total = reader.pages.len();
                        let pill_w = (screen.width() - 24.0).min(540.0);
                        let has_prev_ch = reader.chapter_index + 1 < reader.chapter_list.len();
                        let has_next_ch = reader.chapter_index > 0;

                        egui::Area::new(egui::Id::new("reader_bottom_pill"))
                            .order(egui::Order::Tooltip)
                            .anchor(Align2::CENTER_BOTTOM, Vec2::new(0.0, -18.0))
                            .show(ctx, |ui| {
                                egui::Frame::new()
                                    .fill(overlay_bg)
                                    .stroke(Stroke::new(0.8_f32, p.divider))
                                    .corner_radius(CornerRadius::same(28))
                                    .inner_margin(Margin::symmetric(10, 6))
                                    .show(ui, |ui| {
                                        ui.set_width(pill_w - 20.0);
                                        ui.horizontal(|ui| {
                                            if icon_button(
                                                ui,
                                                Icon::SkipPrev,
                                                if has_prev_ch {
                                                    p.on_background
                                                } else {
                                                    p.text_muted
                                                },
                                                36.0,
                                                "Previous chapter",
                                            )
                                            .clicked()
                                                && has_prev_ch
                                            {
                                                switch_chapter = Some((
                                                    reader.manga.clone(),
                                                    reader.chapter_list.clone(),
                                                    reader.chapter_index + 1,
                                                ));
                                            }

                                            ui.label(
                                                RichText::new(format!("{}", reader.current_page + 1))
                                                    .size(13.5)
                                                    .strong()
                                                    .color(p.on_background),
                                            );
                                            let mut page_num = reader.current_page + 1;
                                            let slider_w = (ui.available_width() - 78.0).max(60.0);
                                            let slider_resp = ui.add_sized(
                                                Vec2::new(slider_w, 28.0),
                                                egui::Slider::new(&mut page_num, 1..=total)
                                                    .show_value(false),
                                            );
                                            if slider_resp.changed() {
                                                reader.current_page = page_num - 1;
                                                page_changed = true;
                                            }
                                            ui.label(
                                                RichText::new(format!("{total}"))
                                                    .size(13.5)
                                                    .color(p.text_secondary),
                                            );

                                            if icon_button(
                                                ui,
                                                Icon::SkipNext,
                                                if has_next_ch {
                                                    p.on_background
                                                } else {
                                                    p.text_muted
                                                },
                                                36.0,
                                                "Next chapter",
                                            )
                                            .clicked()
                                                && has_next_ch
                                            {
                                                switch_chapter = Some((
                                                    reader.manga.clone(),
                                                    reader.chapter_list.clone(),
                                                    reader.chapter_index - 1,
                                                ));
                                            }
                                        });
                                    });
                            });
                    }
                }
            });

        for (url, referer, auth) in images_to_fetch {
            self.request_image(&url, referer.as_deref(), auth, ctx);
        }

        if page_changed {
            self.persist_current_reader_progress();
        }
        if let Some((manga, list, idx)) = switch_chapter {
            self.persist_current_reader_progress();
            self.open_reader(manga, list, idx, ctx);
        } else if exit_reader {
            self.persist_current_reader_progress();
            self.reader = None;
            self.refresh_detail_db_state();
            self.refresh_history();
            self.view = ActiveView::Details;
        }
    }

    // -------------------------------------------------------------------------
    // Screen 6: SETTINGS & APPEARANCE (with all 8 vanilla TachiyomiDNP themes!)
    // -------------------------------------------------------------------------
    fn draw_settings(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let p = self.palette;
        let mut go_back = false;
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), TOP_BAR_HEIGHT),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                if icon_button(ui, Icon::Back, p.on_background, 40.0, "Back").clicked() {
                    go_back = true;
                }
                ui.label(
                    RichText::new("Settings")
                        .size(20.0)
                        .strong()
                        .color(p.on_background),
                );
            },
        );
        if go_back {
            self.navigate_to(ActiveView::Library);
            return;
        }

        let mut theme_dirty = false;
        let mut library_dirty = false;

        egui::ScrollArea::vertical()
            .id_salt("settings_scroll")
            .show(ui, |ui| {
                // Appearance section
                ui.label(
                    RichText::new("APPEARANCE")
                        .size(11.5)
                        .strong()
                        .color(p.secondary),
                );
                ui.add_space(4.0);
                container_card(p, 12.0).show(ui, |ui| {
                    ui.label(RichText::new("Theme mode").size(14.0).strong());
                    ui.add_space(6.0);
                    let mut mode = self.settings.theme_mode;
                    if segmented_pill_tabs(
                        ui,
                        p,
                        &mut mode,
                        &[
                            (ThemeMode::Dark, "Dark"),
                            (ThemeMode::Amoled, "AMOLED"),
                            (ThemeMode::Light, "Light"),
                        ],
                    ) {
                        self.settings.theme_mode = mode;
                        theme_dirty = true;
                    }
                    ui.add_space(12.0);
                    ui.label(RichText::new("App theme").size(14.0).strong());
                    ui.add_space(6.0);
                    egui::ScrollArea::horizontal()
                        .id_salt("theme_swatches")
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 10.0;
                                for &th in AppTheme::all() {
                                    if theme_swatch_card(
                                        ui,
                                        th,
                                        self.settings.theme_mode,
                                        self.settings.app_theme == th,
                                        p,
                                    )
                                    .clicked()
                                    {
                                        self.settings.app_theme = th;
                                        theme_dirty = true;
                                    }
                                }
                            });
                        });
                });

                ui.add_space(12.0);
                ui.label(
                    RichText::new("LIBRARY & READER")
                        .size(11.5)
                        .strong()
                        .color(p.secondary),
                );
                ui.add_space(4.0);
                container_card(p, 12.0).show(ui, |ui| {
                    ui.label(RichText::new("Display mode").size(14.0).strong());
                    ui.add_space(6.0);
                    let mut disp = self.settings.library_display;
                    if segmented_pill_tabs(
                        ui,
                        p,
                        &mut disp,
                        &[
                            (LibraryDisplayMode::CompactGrid, "Compact"),
                            (LibraryDisplayMode::ComfortableGrid, "Comfortable"),
                            (LibraryDisplayMode::List, "List"),
                        ],
                    ) {
                        self.settings.library_display = disp;
                        library_dirty = true;
                    }
                    ui.add_space(10.0);
                    ui.label(RichText::new("Default reading mode").size(14.0).strong());
                    ui.add_space(6.0);
                    let mut rmode = self.settings.reading_mode;
                    if segmented_pill_tabs(
                        ui,
                        p,
                        &mut rmode,
                        &[
                            (ReadingMode::VerticalScroll, "Vertical scroll"),
                            (ReadingMode::SinglePage, "Single page"),
                        ],
                    ) {
                        self.settings.reading_mode = rmode;
                        self.save_settings_quiet();
                    }
                });

                ui.add_space(12.0);
                ui.label(
                    RichText::new("AIDOKU SOURCES")
                        .size(11.5)
                        .strong()
                        .color(p.secondary),
                );
                ui.add_space(4.0);
                container_card(p, 12.0).show(ui, |ui| {
                    ui.label(
                        RichText::new("Index JSON URL (Indonesian & English WASM .aix packages)")
                            .size(12.5)
                            .color(p.text_muted),
                    );
                    ui.add_space(4.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings.aidoku_repo_url)
                            .desired_width(ui.available_width()),
                    );
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        if pill_button(
                            ui,
                            "Save",
                            Some(Icon::Check),
                            p.secondary,
                            p.on_secondary,
                            None,
                            34.0,
                        )
                        .clicked()
                        {
                            match self.db.save_settings(&self.settings) {
                                Ok(_) => {
                                    self.settings_message = Some("Settings saved.".to_string())
                                }
                                Err(err) => {
                                    self.settings_message =
                                        Some(format!("Failed to save settings: {err}"))
                                }
                            }
                        }
                        if pill_button(
                            ui,
                            "Reload repo",
                            Some(Icon::Refresh),
                            p.secondary_container,
                            p.secondary,
                            None,
                            34.0,
                        )
                        .clicked()
                        {
                            self.save_settings_quiet();
                            self.fetch_aidoku_repo(ctx);
                        }
                    });
                });

                ui.add_space(12.0);
                ui.label(
                    RichText::new("SUWAYOMI COMPANION (OPTIONAL)")
                        .size(11.5)
                        .strong()
                        .color(p.secondary),
                );
                ui.add_space(4.0);
                container_card(p, 12.0).show(ui, |ui| {
                    ui.label(RichText::new("Server URL").size(12.5).color(p.text_muted));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings.suwayomi_url)
                            .desired_width(ui.available_width()),
                    );
                    ui.add_space(4.0);
                    ui.label(RichText::new("Username").size(12.5).color(p.text_muted));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings.suwayomi_username)
                            .desired_width(ui.available_width()),
                    );
                    ui.add_space(4.0);
                    ui.label(RichText::new("Password").size(12.5).color(p.text_muted));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings.suwayomi_password)
                            .password(true)
                            .desired_width(ui.available_width()),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if pill_button(
                            ui,
                            "Test & Load Sources",
                            None,
                            p.secondary_container,
                            p.secondary,
                            None,
                            34.0,
                        )
                        .clicked()
                            && !self.suwayomi_loading
                        {
                            self.save_settings_quiet();
                            self.load_suwayomi_sources(ctx);
                        }
                        if self.suwayomi_loading {
                            ui.spinner();
                        }
                    });
                });

                if let Some(msg) = &self.settings_message {
                    ui.add_space(8.0);
                    let col = if msg.contains("failed") || msg.contains("Failed") {
                        p.error
                    } else {
                        p.read_green
                    };
                    ui.label(RichText::new(msg).color(col).size(13.0));
                }

                ui.add_space(12.0);
                ui.label(
                    RichText::new("ABOUT & DIAGNOSTICS")
                        .size(11.5)
                        .strong()
                        .color(p.secondary),
                );
                ui.add_space(4.0);
                container_card(p, 12.0).show(ui, |ui| {
                    ui.label(
                        RichText::new(format!("TachiyomiDNP Rust v{}", env!("CARGO_PKG_VERSION")))
                            .strong(),
                    );
                    ui.label(
                        RichText::new(format!("DB: {}", self.db_path.display()))
                            .size(11.5)
                            .color(p.text_muted),
                    );
                    ui.label(
                        RichText::new(format!("Sources: {}", self.sources_dir().display()))
                            .size(11.5)
                            .color(p.text_muted),
                    );
                    ui.label(
                        RichText::new(format!("Log: {}", self.log_path.display()))
                            .size(11.5)
                            .color(p.text_muted),
                    );
                    ui.add_space(8.0);
                    if pill_button(
                        ui,
                        "Clear image cache",
                        Some(Icon::Trash),
                        p.surface_variant,
                        p.on_background,
                        None,
                        32.0,
                    )
                    .clicked()
                    {
                        self.textures.clear();
                        self.failed_images.clear();
                        self.settings_message = Some("Image cache cleared.".to_string());
                    }
                });
                ui.add_space(20.0);
            });

        if theme_dirty {
            self.apply_and_save_theme(ctx);
        }
        if library_dirty {
            self.save_settings_quiet();
            self.refresh_library();
        }
    }

    // -------------------------------------------------------------------------
    // Bottom Sheets (`bottom_menu_sheet.xml`, Display Sheet, Categories Sheet)
    // -------------------------------------------------------------------------
    fn draw_active_sheet(&mut self, ctx: &egui::Context) {
        let p = self.palette;
        let current = self.sheet;
        let mut next_nav: Option<ActiveView> = None;
        let mut open_extensions = false;
        let mut open_sheet: Option<ActiveSheet> = None;
        let mut library_dirty = false;
        let mut clear_history = false;

        let keep = match current {
            ActiveSheet::None => return,
            ActiveSheet::MoreMenu => show_bottom_sheet(ctx, p, "more_menu", "TachiyomiDNP", |ui, open| {
                if sheet_row(ui, p, Icon::Palette, "Appearance & Themes", Some("Dark, AMOLED, Light & 8 Tachiyomi themes")).clicked() {
                    next_nav = Some(ActiveView::Settings);
                    *open = false;
                }
                if sheet_row(ui, p, Icon::Category, "Categories", Some("Create or remove library categories")).clicked() {
                    open_sheet = Some(ActiveSheet::Categories);
                }
                if sheet_row(ui, p, Icon::Extension, "Aidoku Extensions", Some("Install Indonesian & English sources")).clicked() {
                    open_extensions = true;
                    *open = false;
                }
                if sheet_row(ui, p, Icon::Settings, "Settings", Some("Reader, repo URL & Suwayomi bridge")).clicked() {
                    next_nav = Some(ActiveView::Settings);
                    *open = false;
                }
            }),
            ActiveSheet::LibraryDisplay => {
                show_bottom_sheet(ctx, p, "lib_display", "Display & Sort", |ui, _open| {
                    ui.label(RichText::new("Display mode").size(13.0).color(p.text_muted));
                    ui.add_space(4.0);
                    let mut disp = self.settings.library_display;
                    if segmented_pill_tabs(
                        ui,
                        p,
                        &mut disp,
                        &[
                            (LibraryDisplayMode::CompactGrid, "Compact"),
                            (LibraryDisplayMode::ComfortableGrid, "Comfortable"),
                            (LibraryDisplayMode::List, "List"),
                        ],
                    ) {
                        self.settings.library_display = disp;
                        library_dirty = true;
                    }
                    ui.add_space(10.0);
                    ui.label(RichText::new("Sort by").size(13.0).color(p.text_muted));
                    ui.add_space(4.0);
                    let mut sort = self.settings.library_sort;
                    if segmented_pill_tabs(
                        ui,
                        p,
                        &mut sort,
                        &[
                            (LibrarySort::Alphabetical, "A–Z"),
                            (LibrarySort::LastRead, "Last read"),
                            (LibrarySort::DateAdded, "Added"),
                        ],
                    ) {
                        self.settings.library_sort = sort;
                        library_dirty = true;
                    }
                    ui.add_space(10.0);
                    ui.label(RichText::new("Grid columns").size(13.0).color(p.text_muted));
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for (val, label) in [(0u8, "Auto"), (2, "2"), (3, "3"), (4, "4"), (5, "5")] {
                            let sel = self.settings.library_columns == val;
                            if pill_button(
                                ui,
                                label,
                                None,
                                if sel {
                                    p.secondary_container
                                } else {
                                    p.card_container
                                },
                                if sel { p.secondary } else { p.text_secondary },
                                None,
                                32.0,
                            )
                            .clicked()
                            {
                                self.settings.library_columns = val;
                                library_dirty = true;
                            }
                        }
                    });
                })
            }
            ActiveSheet::Categories => show_bottom_sheet(ctx, p, "categories_sheet", "Manage Categories", |ui, _open| {
                ui.horizontal(|ui| {
                    let iw = (ui.available_width() - 88.0).max(120.0);
                    egui::Frame::new()
                        .fill(p.card_container)
                        .corner_radius(CornerRadius::same(18))
                        .inner_margin(Margin::symmetric(12, 6))
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.new_category_name)
                                    .frame(false)
                                    .hint_text("New category name…")
                                    .desired_width(iw - 24.0),
                            );
                        });
                    if pill_button(ui, "Add", Some(Icon::Plus), p.secondary, p.on_secondary, None, 34.0)
                        .clicked()
                        && !self.new_category_name.trim().is_empty()
                    {
                        match self.db.create_category(&self.new_category_name) {
                            Ok(_) => {
                                self.new_category_name.clear();
                                self.library_status = None;
                                library_dirty = true;
                            }
                            Err(err) => self.library_status = Some(err.to_string()),
                        }
                    }
                });
                if let Some(msg) = &self.library_status {
                    ui.add_space(4.0);
                    ui.label(RichText::new(msg).color(p.error).size(12.0));
                }
                ui.add_space(8.0);
                let cats = self.categories.clone();
                if cats.is_empty() {
                    ui.label(RichText::new("No categories yet.").color(p.text_muted).size(13.0));
                }
                for cat in cats {
                    container_card(p, 8.0).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&cat.name).size(14.0).color(p.on_background));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if icon_button(ui, Icon::Trash, p.error, 30.0, "Delete").clicked() {
                                    let _ = self.db.delete_category(cat.id);
                                    if self.selected_category_id == Some(cat.id) {
                                        self.selected_category_id = None;
                                    }
                                    library_dirty = true;
                                }
                            });
                        });
                    });
                    ui.add_space(4.0);
                }
            }),
            ActiveSheet::MangaCategories => {
                show_bottom_sheet(ctx, p, "manga_cats_sheet", "Set Categories", |ui, _open| {
                    if let Some(entry) = self.detail_library_entry.clone() {
                        let cats = self.categories.clone();
                        if cats.is_empty() {
                            ui.label(
                                RichText::new("Create a category first from Library → More → Categories.")
                                    .color(p.text_muted)
                                    .size(13.0),
                            );
                        } else {
                            for cat in cats {
                                let mut checked = entry.category_ids.contains(&cat.id);
                                if ui.checkbox(&mut checked, &cat.name).changed() {
                                    let _ = self.db.set_manga_category(entry.id, cat.id, checked);
                                    self.refresh_detail_db_state();
                                    library_dirty = true;
                                }
                            }
                        }
                    }
                })
            }
            ActiveSheet::ConfirmClearHistory => {
                show_bottom_sheet(ctx, p, "clear_hist_sheet", "Clear History?", |ui, open| {
                    ui.label(
                        RichText::new("This removes all reading history entries from this device.")
                            .size(13.5)
                            .color(p.text_secondary),
                    );
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if pill_button(
                            ui,
                            "Cancel",
                            None,
                            p.card_container,
                            p.on_background,
                            None,
                            36.0,
                        )
                        .clicked()
                        {
                            *open = false;
                        }
                        if pill_button(ui, "Clear all", Some(Icon::Trash), p.error, Color32::WHITE, None, 36.0)
                            .clicked()
                        {
                            clear_history = true;
                            *open = false;
                        }
                    });
                })
            }
        };

        if let Some(next_sheet) = open_sheet {
            self.sheet = next_sheet;
        } else if !keep {
            self.sheet = ActiveSheet::None;
        }
        if library_dirty {
            self.save_settings_quiet();
            self.refresh_library();
        }
        if clear_history {
            let _ = self.db.clear_history();
            self.refresh_history();
        }
        if open_extensions {
            self.browse_tab = BrowseTab::Extensions;
            if self.repo_sources.is_empty() && !self.repo_loading {
                self.fetch_aidoku_repo(ctx);
            }
            self.navigate_to(ActiveView::Browse);
        } else if let Some(target) = next_nav {
            self.navigate_to(target);
        }
    }
}

impl eframe::App for TachiyomiApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.process_events(ctx);

        if self.view == ActiveView::Reader {
            self.draw_reader(ctx);
            return;
        }

        let p = self.palette;
        let is_mobile = ctx.screen_rect().width() < MOBILE_BREAKPOINT_WIDTH;
        if is_mobile {
            self.draw_bottom_nav(ctx);
        } else {
            self.draw_nav_rail(ctx);
        }

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(p.background)
                    .inner_margin(Margin::symmetric(12, 4)),
            )
            .show(ctx, |ui| match self.view {
                ActiveView::Library => self.draw_library(ui, ctx),
                ActiveView::Recents => self.draw_recents(ui, ctx),
                ActiveView::Browse => self.draw_browse(ui, ctx),
                ActiveView::SourceSearch => self.draw_source_search(ui, ctx),
                ActiveView::Details => self.draw_details(ui, ctx),
                ActiveView::Settings => self.draw_settings(ui, ctx),
                ActiveView::Reader => {}
            });

        self.draw_active_sheet(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.persist_current_reader_progress();
    }
}

fn summary_from_library(item: &LibraryManga) -> MangaSummary {
    MangaSummary {
        source_type: item.source_type.clone(),
        source_id: item.source_id.clone(),
        source_name: item.source_name.clone(),
        remote_id: item.remote_id.clone(),
        title: item.title.clone(),
        url: item.url.clone(),
        cover_url: item.cover_url.clone(),
        description: item.description.clone(),
    }
}

fn sort_library(items: &mut [LibraryManga], sort: LibrarySort) {
    match sort {
        LibrarySort::Alphabetical => items.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase())),
        LibrarySort::LastRead => items.sort_by(|a, b| {
            b.last_read_at
                .unwrap_or(0)
                .cmp(&a.last_read_at.unwrap_or(0))
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
        }),
        LibrarySort::DateAdded => items.sort_by(|a, b| {
            b.date_added
                .cmp(&a.date_added)
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
        }),
    }
}

fn compare_chapter_num_desc(a: &ChapterInfo, b: &ChapterInfo) -> std::cmp::Ordering {
    let parse = |c: &ChapterInfo| -> f64 {
        c.chapter_number
            .as_deref()
            .and_then(|s| s.trim().parse::<f64>().ok())
            .unwrap_or(-1.0)
    };
    parse(b)
        .partial_cmp(&parse(a))
        .unwrap_or(std::cmp::Ordering::Equal)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TapZone {
    Left,
    Center,
    Right,
}

fn tap_zone(tap_x: f32, left: f32, width: f32) -> TapZone {
    if width <= 0.0 {
        return TapZone::Center;
    }
    let rel = (tap_x - left) / width;
    if rel < 0.33 {
        TapZone::Left
    } else if rel > 0.67 {
        TapZone::Right
    } else {
        TapZone::Center
    }
}

fn decode_color_image(bytes: &[u8]) -> anyhow::Result<ColorImage> {
    let decoded = image::load_from_memory(bytes)?.to_rgba8();
    let size = [decoded.width() as usize, decoded.height() as usize];
    let pixels = decoded.into_raw();
    Ok(ColorImage::from_rgba_unmultiplied(size, &pixels))
}

fn fit_within(original: Vec2, max_bounds: Vec2) -> Vec2 {
    if original.x <= 0.0 || original.y <= 0.0 {
        return max_bounds;
    }
    let scale = (max_bounds.x / original.x).min(max_bounds.y / original.y);
    original * scale
}

fn format_relative_time(millis: i64) -> String {
    if millis <= 0 {
        return "Unknown".to_string();
    }
    let now = Utc::now().timestamp_millis();
    let diff_secs = ((now - millis) / 1000).max(0);
    if diff_secs < 60 {
        "Just now".to_string()
    } else if diff_secs < 3600 {
        format!("{}m ago", diff_secs / 60)
    } else if diff_secs < 86_400 {
        format!("{}h ago", diff_secs / 3600)
    } else if diff_secs < 604_800 {
        format!("{}d ago", diff_secs / 86_400)
    } else {
        DateTime::from_timestamp_millis(millis)
            .map(|dt| dt.with_timezone(&Local).format("%b %d").to_string())
            .unwrap_or_else(|| "Unknown".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_within_preserves_aspect_ratio() {
        let fitted = fit_within(Vec2::new(1000.0, 2000.0), Vec2::new(200.0, 200.0));
        assert!((fitted.x - 100.0).abs() < 0.01);
        assert!((fitted.y - 200.0).abs() < 0.01);
    }

    #[test]
    fn reader_tap_zones_split_thirds() {
        assert_eq!(tap_zone(40.0, 0.0, 300.0), TapZone::Left);
        assert_eq!(tap_zone(150.0, 0.0, 300.0), TapZone::Center);
        assert_eq!(tap_zone(270.0, 0.0, 300.0), TapZone::Right);
    }

    #[test]
    fn relative_time_formats_human_readable() {
        let now = Utc::now().timestamp_millis();
        assert_eq!(format_relative_time(now - 5_000), "Just now");
        assert_eq!(format_relative_time(now - 180_000), "3m ago");
        assert_eq!(format_relative_time(now - 7_200_000), "2h ago");
        assert_eq!(format_relative_time(now - 172_800_000), "2d ago");
    }
}
