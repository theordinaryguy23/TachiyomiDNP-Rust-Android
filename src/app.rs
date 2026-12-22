use crate::db::Database;
use crate::model::{
    AppSettings, Category, ChapterInfo, HistoryEntry, LibraryManga, MangaDetails, MangaSummary,
    ReadingMode, ResolvedPage, SuwayomiSource, SOURCE_SUWAYOMI,
};
use crate::sources::aidoku::types::{AidokuSourceEntry, InstalledAidokuSource};
use crate::sources::aidoku::{self, repo};
use crate::sources::suwayomi::SuwayomiClient;
use chrono::{DateTime, Local};
use eframe::egui::{self, Color32, ColorImage, RichText, Sense, TextureHandle, TextureOptions, Vec2};
use reqwest::Client;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use tokio::runtime::Runtime;

const MOBILE_BREAKPOINT_WIDTH: f32 = 720.0;

#[derive(Debug, Clone, PartialEq, Eq)]
enum ActiveView {
    Library,
    Browse,
    History,
    Settings,
    Details,
    Reader,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BrowseTab {
    Search,
    Extensions,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum SelectedSource {
    Aidoku(InstalledAidokuSource),
    Suwayomi { id: String, name: String },
}

impl SelectedSource {
    fn label(&self) -> String {
        match self {
            SelectedSource::Aidoku(s) => {
                let langs = if s.languages.is_empty() {
                    String::new()
                } else {
                    format!(" [{}]", s.languages.join(","))
                };
                format!("{}{langs}", s.name)
            }
            SelectedSource::Suwayomi { name, .. } => format!("Suwayomi • {name}"),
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
    pages: Vec<ResolvedPage>,
    current_page: usize,
    loading: bool,
    error: Option<String>,
    request_id: u64,
    mode: ReadingMode,
    pending_resume_page: usize,
}

pub struct TachiyomiApp {
    db: Database,
    http: Client,
    runtime: Arc<Runtime>,
    tx: Sender<AppEvent>,
    rx: Receiver<AppEvent>,

    settings: AppSettings,
    data_dir: PathBuf,
    db_path: PathBuf,
    log_path: PathBuf,

    view: ActiveView,
    previous_view: ActiveView,
    browse_tab: BrowseTab,
    next_request_id: u64,

    // Library state
    library_items: Vec<LibraryManga>,
    categories: Vec<Category>,
    selected_category_id: Option<i64>,
    library_filter: String,
    new_category_name: String,
    library_status: Option<String>,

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

    // Reader state
    reader: Option<ReaderState>,

    // History state
    history: Vec<HistoryEntry>,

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
        configure_theme(&cc.egui_ctx);

        let http = crate::sources::build_http_client()?;
        let runtime = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(4)
                .enable_all()
                .build()?,
        );
        let (tx, rx) = mpsc::channel();
        let settings = db.load_settings().unwrap_or_default();
        let categories = db.list_categories().unwrap_or_default();
        let library_items = db.list_favorites(None, "").unwrap_or_default();
        let history = db.list_history(100).unwrap_or_default();
        let installed_sources = repo::load_installed_sources(&data_dir.join("aidoku_sources"));
        let selected_source = installed_sources.first().cloned().map(SelectedSource::Aidoku);
        let browse_tab = if installed_sources.is_empty() {
            BrowseTab::Extensions
        } else {
            BrowseTab::Search
        };

        let mut app = Self {
            db,
            http,
            runtime,
            tx,
            rx,
            settings,
            data_dir,
            db_path,
            log_path,
            view: if library_items.is_empty() {
                ActiveView::Browse
            } else {
                ActiveView::Library
            },
            previous_view: ActiveView::Browse,
            browse_tab,
            next_request_id: 1,
            library_items,
            categories,
            selected_category_id: None,
            library_filter: String::new(),
            new_category_name: String::new(),
            library_status: None,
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
            reader: None,
            history,
            textures: HashMap::new(),
            inflight_images: HashSet::new(),
            failed_images: HashSet::new(),
            settings_message: None,
        };

        // Load Aidoku Community index immediately if no sources are installed yet.
        if app.installed_sources.is_empty() {
            app.fetch_aidoku_repo(&cc.egui_ctx);
        }

        Ok(app)
    }

    fn sources_dir(&self) -> PathBuf {
        self.data_dir.join("aidoku_sources")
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
        self.library_items = self
            .db
            .list_favorites(self.selected_category_id, &self.library_filter)
            .unwrap_or_default();
    }

    fn refresh_history(&mut self) {
        self.history = self.db.list_history(100).unwrap_or_default();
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
        if target == ActiveView::Library {
            self.refresh_library();
        } else if target == ActiveView::History {
            self.refresh_history();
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
            self.search_error = Some("Install an Aidoku source from the Extensions tab first.".to_string());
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

    fn open_details_for_summary(&mut self, summary: MangaSummary, ctx: &egui::Context) {
        if self.view != ActiveView::Details && self.view != ActiveView::Reader {
            self.previous_view = self.view.clone();
        }
        self.view = ActiveView::Details;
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
                    aidoku::details_and_chapters_blocking(&src, &remote_id, &title, &url, cover.as_deref())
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

    fn open_reader(&mut self, manga: MangaDetails, chapter: ChapterInfo, ctx: &egui::Context) {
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
            pages: Vec::new(),
            current_page: resume_page,
            loading: true,
            error: None,
            request_id: req_id,
            mode,
            pending_resume_page: resume_page,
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
                            self.settings_message = Some(format!("Installed Aidoku source: {name}"));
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
                                self.search_error = Some("No manga found. Try another query.".to_string());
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
                                    reader.error = Some("This chapter returned no image pages.".to_string());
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
                                Some(format!("Connected to Suwayomi ({count} sources available)."));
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

    fn draw_sidebar(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("sidebar")
            .resizable(false)
            .exact_width(210.0)
            .show(ctx, |ui| {
                ui.add_space(10.0);
                ui.heading(
                    RichText::new("TachiyomiDNP")
                        .strong()
                        .color(Color32::from_rgb(120, 170, 255)),
                );
                ui.label(
                    RichText::new(format!("Rust + Aidoku • v{}", env!("CARGO_PKG_VERSION")))
                        .small()
                        .color(Color32::GRAY),
                );
                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);

                let nav = [
                    (ActiveView::Library, "Library"),
                    (ActiveView::Browse, "Browse"),
                    (ActiveView::History, "History"),
                    (ActiveView::Settings, "Settings"),
                ];
                let mut target_nav = None;
                for (target, label) in nav {
                    let selected = self.view == target
                        || (self.view == ActiveView::Details && self.previous_view == target);
                    let btn = egui::Button::new(RichText::new(label).size(15.0))
                        .min_size(Vec2::new(ui.available_width(), 38.0))
                        .selected(selected);
                    if ui.add(btn).clicked() {
                        target_nav = Some(target);
                    }
                    ui.add_space(4.0);
                }
                if let Some(target) = target_nav {
                    self.navigate_to(target);
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(format!(
                            "Aidoku: {} installed",
                            self.installed_sources.len()
                        ))
                        .small()
                        .color(if self.installed_sources.is_empty() {
                            Color32::GRAY
                        } else {
                            Color32::from_rgb(120, 220, 150)
                        }),
                    );
                    ui.label(
                        RichText::new(format!("Library: {} titles", self.library_items.len()))
                            .small()
                            .color(Color32::GRAY),
                    );
                    ui.separator();
                });
            });
    }

    fn draw_bottom_nav(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("mobile_nav")
            .exact_height(56.0)
            .show(ctx, |ui| {
                let nav = [
                    (ActiveView::Library, "Library"),
                    (ActiveView::Browse, "Browse"),
                    (ActiveView::History, "History"),
                    (ActiveView::Settings, "Settings"),
                ];
                let mut target_nav = None;
                ui.columns(nav.len(), |cols| {
                    for (idx, (target, label)) in nav.into_iter().enumerate() {
                        let selected = self.view == target
                            || (self.view == ActiveView::Details && self.previous_view == target);
                        cols[idx].centered_and_justified(|ui| {
                            let btn = egui::Button::new(RichText::new(label).size(14.0))
                                .min_size(Vec2::new(ui.available_width() - 4.0, 42.0))
                                .selected(selected);
                            if ui.add(btn).clicked() {
                                target_nav = Some(target);
                            }
                        });
                    }
                });
                if let Some(target) = target_nav {
                    self.navigate_to(target);
                }
            });
    }

    fn draw_library(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.heading("Library");
        ui.add_space(6.0);

        ui.horizontal_wrapped(|ui| {
            if ui
                .selectable_label(self.selected_category_id.is_none(), "All")
                .clicked()
            {
                self.selected_category_id = None;
                self.refresh_library();
            }
            let cats = self.categories.clone();
            for cat in cats {
                if ui
                    .selectable_label(self.selected_category_id == Some(cat.id), &cat.name)
                    .clicked()
                {
                    self.selected_category_id = Some(cat.id);
                    self.refresh_library();
                }
            }
            if let Some(selected_cat) = self.selected_category_id {
                if ui.button("Delete category").clicked() {
                    if let Err(err) = self.db.delete_category(selected_cat) {
                        self.library_status = Some(err.to_string());
                    } else {
                        self.selected_category_id = None;
                        self.refresh_library();
                    }
                }
            }
        });

        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            let resp = ui.add(
                egui::TextEdit::singleline(&mut self.library_filter)
                    .hint_text("Filter library…")
                    .desired_width(190.0),
            );
            if resp.changed() {
                self.refresh_library();
            }
            ui.add(
                egui::TextEdit::singleline(&mut self.new_category_name)
                    .hint_text("New category")
                    .desired_width(130.0),
            );
            if ui.button("+ Add").clicked() && !self.new_category_name.trim().is_empty() {
                match self.db.create_category(&self.new_category_name) {
                    Ok(_) => {
                        self.new_category_name.clear();
                        self.library_status = None;
                        self.refresh_library();
                    }
                    Err(err) => self.library_status = Some(err.to_string()),
                }
            }
        });

        if let Some(msg) = &self.library_status {
            ui.colored_label(Color32::from_rgb(255, 120, 120), msg);
        }

        ui.add_space(8.0);
        if self.library_items.is_empty() {
            ui.label(
                RichText::new("Your library is empty. Open Browse → Extensions to install Aidoku sources (Indonesian & English).")
                    .color(Color32::GRAY),
            );
            return;
        }

        let items = self.library_items.clone();
        egui::ScrollArea::vertical().show(ui, |ui| {
            let mut open_target: Option<MangaSummary> = None;
            let mut remove_target: Option<LibraryManga> = None;

            for item in items {
                let use_auth = item.source_type == SOURCE_SUWAYOMI;
                if let Some(cover) = &item.cover_url {
                    self.request_image(cover, Some(&item.url), use_auth, ctx);
                }

                egui::Frame::group(ui.style())
                    .inner_margin(10.0)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            self.draw_thumbnail(ui, item.cover_url.as_deref(), Vec2::new(64.0, 92.0));
                            ui.add_space(8.0);
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&item.title).strong().size(16.0));
                                ui.label(
                                    RichText::new(format!(
                                        "{}{}",
                                        item.source_name,
                                        if item.authors.is_empty() {
                                            String::new()
                                        } else {
                                            format!("  •  {}", item.authors)
                                        }
                                    ))
                                    .small()
                                    .color(Color32::GRAY),
                                );
                                if let Some(ts) = item.last_read_at {
                                    ui.label(
                                        RichText::new(format!("Last read: {}", format_timestamp(ts)))
                                            .small()
                                            .color(Color32::from_rgb(130, 190, 255)),
                                    );
                                }
                                ui.add_space(6.0);
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .add(egui::Button::new("Details").min_size(Vec2::new(80.0, 32.0)))
                                        .clicked()
                                    {
                                        open_target = Some(MangaSummary {
                                            source_type: item.source_type.clone(),
                                            source_id: item.source_id.clone(),
                                            source_name: item.source_name.clone(),
                                            remote_id: item.remote_id.clone(),
                                            title: item.title.clone(),
                                            url: item.url.clone(),
                                            cover_url: item.cover_url.clone(),
                                            description: item.description.clone(),
                                        });
                                    }
                                    if ui
                                        .add(egui::Button::new("Remove").min_size(Vec2::new(76.0, 32.0)))
                                        .clicked()
                                    {
                                        remove_target = Some(item.clone());
                                    }
                                });
                            });
                        });
                    });
                ui.add_space(6.0);
            }

            if let Some(summary) = open_target {
                self.open_details_for_summary(summary, ctx);
            }
            if let Some(item) = remove_target {
                let details = MangaDetails {
                    source_type: item.source_type,
                    source_id: item.source_id,
                    source_name: item.source_name,
                    remote_id: item.remote_id,
                    title: item.title,
                    url: item.url,
                    description: item.description,
                    status: item.status,
                    authors: if item.authors.is_empty() {
                        Vec::new()
                    } else {
                        vec![item.authors]
                    },
                    artists: if item.artists.is_empty() {
                        Vec::new()
                    } else {
                        vec![item.artists]
                    },
                    cover_url: item.cover_url,
                };
                let _ = self.db.set_favorite(&details, false);
                self.refresh_library();
            }
        });
    }

    fn draw_browse(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            ui.heading("Browse");
            ui.separator();
            if ui
                .selectable_label(self.browse_tab == BrowseTab::Search, "Search")
                .clicked()
            {
                self.browse_tab = BrowseTab::Search;
            }
            if ui
                .selectable_label(
                    self.browse_tab == BrowseTab::Extensions,
                    format!("Extensions ({})", self.installed_sources.len()),
                )
                .clicked()
            {
                self.browse_tab = BrowseTab::Extensions;
                if self.repo_sources.is_empty() && !self.repo_loading {
                    self.fetch_aidoku_repo(ctx);
                }
            }
        });
        ui.add_space(8.0);

        match self.browse_tab {
            BrowseTab::Search => self.draw_search_tab(ui, ctx),
            BrowseTab::Extensions => self.draw_extensions_tab(ui, ctx),
        }
    }

    fn draw_search_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if self.installed_sources.is_empty() && self.suwayomi_sources.is_empty() {
            ui.label(
                RichText::new("No sources installed yet. Switch to the Extensions tab to install Indonesian or English Aidoku sources.")
                    .color(Color32::GRAY),
            );
            ui.add_space(8.0);
            if ui.button("Open Aidoku Extensions").clicked() {
                self.browse_tab = BrowseTab::Extensions;
                if self.repo_sources.is_empty() && !self.repo_loading {
                    self.fetch_aidoku_repo(ctx);
                }
            }
            return;
        }

        ui.horizontal_wrapped(|ui| {
            ui.label("Source:");
            let selected_text = self
                .selected_source
                .as_ref()
                .map(|s| s.label())
                .unwrap_or_else(|| "Select source".to_string());
            egui::ComboBox::from_id_salt("source_selector")
                .selected_text(selected_text)
                .width(240.0)
                .show_ui(ui, |ui| {
                    for src in &self.installed_sources {
                        let cand = SelectedSource::Aidoku(src.clone());
                        let label = cand.label();
                        ui.selectable_value(&mut self.selected_source, Some(cand), label);
                    }
                    for src in &self.suwayomi_sources {
                        let cand = SelectedSource::Suwayomi {
                            id: src.id.clone(),
                            name: src.name.clone(),
                        };
                        let label = cand.label();
                        ui.selectable_value(&mut self.selected_source, Some(cand), label);
                    }
                });
        });

        ui.add_space(8.0);
        let mut trigger_search = false;
        ui.horizontal(|ui| {
            let input_w = (ui.available_width() - 104.0).max(120.0);
            let edit = ui.add(
                egui::TextEdit::singleline(&mut self.search_query)
                    .hint_text("Search manga title…")
                    .desired_width(input_w),
            );
            if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                trigger_search = true;
            }
            let enabled = !self.search_query.trim().is_empty() && !self.search_loading;
            if ui
                .add_enabled(
                    enabled,
                    egui::Button::new("Search").min_size(Vec2::new(76.0, 32.0)),
                )
                .clicked()
            {
                trigger_search = true;
            }
            if self.search_loading {
                ui.spinner();
            }
        });
        if trigger_search {
            self.start_search(ctx);
        }

        if let Some(err) = &self.search_error {
            ui.add_space(6.0);
            ui.colored_label(Color32::from_rgb(255, 130, 130), err);
        }

        ui.add_space(10.0);
        let results = self.search_results.clone();
        let mut open_target: Option<MangaSummary> = None;

        egui::ScrollArea::vertical().show(ui, |ui| {
            for manga in results {
                let use_auth = manga.source_type == SOURCE_SUWAYOMI;
                if let Some(cover) = &manga.cover_url {
                    self.request_image(cover, Some(&manga.url), use_auth, ctx);
                }

                egui::Frame::group(ui.style())
                    .inner_margin(10.0)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            self.draw_thumbnail(ui, manga.cover_url.as_deref(), Vec2::new(64.0, 92.0));
                            ui.add_space(8.0);
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&manga.title).strong().size(16.0));
                                ui.label(
                                    RichText::new(&manga.source_name)
                                        .small()
                                        .color(Color32::from_rgb(130, 180, 255)),
                                );
                                if let Some(desc) = &manga.description {
                                    let snippet: String = desc.chars().take(140).collect();
                                    let suffix = if desc.chars().count() > 140 { "…" } else { "" };
                                    ui.label(
                                        RichText::new(format!("{snippet}{suffix}"))
                                            .small()
                                            .color(Color32::LIGHT_GRAY),
                                    );
                                }
                                ui.add_space(4.0);
                                if ui
                                    .add(
                                        egui::Button::new("Details & Chapters")
                                            .min_size(Vec2::new(136.0, 32.0)),
                                    )
                                    .clicked()
                                {
                                    open_target = Some(manga);
                                }
                            });
                        });
                    });
                ui.add_space(6.0);
            }
        });

        if let Some(summary) = open_target {
            self.open_details_for_summary(summary, ctx);
        }
    }

    fn draw_extensions_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal_wrapped(|ui| {
            if ui
                .selectable_label(self.repo_lang_filter == "id", "Indonesian (id)")
                .clicked()
            {
                self.repo_lang_filter = "id".to_string();
            }
            if ui
                .selectable_label(self.repo_lang_filter == "en", "English (en)")
                .clicked()
            {
                self.repo_lang_filter = "en".to_string();
            }
            if ui
                .selectable_label(self.repo_lang_filter == "all", "All")
                .clicked()
            {
                self.repo_lang_filter = "all".to_string();
            }
            if ui
                .add_enabled(!self.repo_loading, egui::Button::new("Refresh Repo"))
                .clicked()
            {
                self.fetch_aidoku_repo(ctx);
            }
            if self.repo_loading {
                ui.spinner();
            }
        });

        ui.add_space(6.0);
        ui.add(
            egui::TextEdit::singleline(&mut self.repo_filter_text)
                .hint_text("Filter Aidoku sources by name or ID…")
                .desired_width(ui.available_width().min(320.0)),
        );

        if let Some(err) = &self.repo_error {
            ui.add_space(4.0);
            ui.colored_label(Color32::from_rgb(255, 130, 130), err);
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
            ui.label(
                RichText::new("No matching sources loaded. Tap Refresh Repo to fetch from Aidoku-Community/sources.")
                    .color(Color32::GRAY),
            );
            return;
        }

        let mut to_install: Option<AidokuSourceEntry> = None;
        let mut to_uninstall: Option<String> = None;
        let mut to_open_search: Option<InstalledAidokuSource> = None;

        egui::ScrollArea::vertical().show(ui, |ui| {
            for entry in entries {
                if !entry.icon_url.is_empty() {
                    self.request_image(&entry.icon_url, None, false, ctx);
                }
                let installed = self.find_installed_source(&entry.id);
                let installing = self.installing_source_ids.contains(&entry.id);

                egui::Frame::group(ui.style())
                    .inner_margin(10.0)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            self.draw_thumbnail(
                                ui,
                                (!entry.icon_url.is_empty()).then_some(entry.icon_url.as_str()),
                                Vec2::new(44.0, 44.0),
                            );
                            ui.add_space(8.0);
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&entry.name).strong().size(15.0));
                                ui.label(
                                    RichText::new(format!(
                                        "{}  •  v{}  •  {}",
                                        entry.id,
                                        entry.version,
                                        entry.languages.join(", ")
                                    ))
                                    .small()
                                    .color(Color32::GRAY),
                                );
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if installing {
                                    ui.spinner();
                                } else if let Some(inst) = installed {
                                    if ui
                                        .add(egui::Button::new("Remove").min_size(Vec2::new(68.0, 32.0)))
                                        .clicked()
                                    {
                                        to_uninstall = Some(inst.id.clone());
                                    }
                                    if ui
                                        .add(egui::Button::new("Use").min_size(Vec2::new(54.0, 32.0)))
                                        .clicked()
                                    {
                                        to_open_search = Some(inst);
                                    }
                                } else if ui
                                    .add(egui::Button::new("Install").min_size(Vec2::new(68.0, 32.0)))
                                    .clicked()
                                {
                                    to_install = Some(entry.clone());
                                }
                            });
                        });
                    });
                ui.add_space(4.0);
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
            self.selected_source = Some(SelectedSource::Aidoku(src));
            self.browse_tab = BrowseTab::Search;
        }
    }

    fn draw_details(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if ui
            .add(egui::Button::new("← Back").min_size(Vec2::new(82.0, 34.0)))
            .clicked()
        {
            self.view = self.previous_view.clone();
            if self.view == ActiveView::Library {
                self.refresh_library();
            }
            return;
        }
        ui.add_space(8.0);

        let Some(details) = self.detail_manga.clone() else {
            ui.label("No manga selected.");
            return;
        };

        let use_auth = details.source_type == SOURCE_SUWAYOMI;
        if let Some(cover) = &details.cover_url {
            self.request_image(cover, Some(&details.url), use_auth, ctx);
        }

        let mut chapter_to_open: Option<ChapterInfo> = None;

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.horizontal(|ui| {
                self.draw_thumbnail(ui, details.cover_url.as_deref(), Vec2::new(112.0, 164.0));
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.heading(&details.title);
                    let mut meta = vec![details.source_name.clone()];
                    if let Some(st) = &details.status {
                        meta.push(st.clone());
                    }
                    ui.label(
                        RichText::new(meta.join("  •  ")).color(Color32::from_rgb(130, 180, 255)),
                    );
                    if !details.authors.is_empty() {
                        ui.label(format!("Author: {}", details.authors.join(", ")));
                    }
                    if !details.artists.is_empty() {
                        ui.label(format!("Artist: {}", details.artists.join(", ")));
                    }

                    ui.add_space(8.0);
                    let is_fav = self
                        .detail_library_entry
                        .as_ref()
                        .map(|m| m.favorite)
                        .unwrap_or(false);
                    let fav_label = if is_fav {
                        "★ In Library"
                    } else {
                        "☆ Add to Library"
                    };
                    if ui
                        .add(egui::Button::new(fav_label).min_size(Vec2::new(136.0, 34.0)))
                        .clicked()
                    {
                        let _ = self.db.set_favorite(&details, !is_fav);
                        self.refresh_detail_db_state();
                        self.refresh_library();
                    }

                    if is_fav && !self.categories.is_empty() {
                        if let Some(entry) = self.detail_library_entry.clone() {
                            let cats = self.categories.clone();
                            let mut changed = false;
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new("Categories:").small().color(Color32::GRAY));
                                for cat in &cats {
                                    let mut checked = entry.category_ids.contains(&cat.id);
                                    if ui.checkbox(&mut checked, &cat.name).changed() {
                                        let _ = self.db.set_manga_category(entry.id, cat.id, checked);
                                        changed = true;
                                    }
                                }
                            });
                            if changed {
                                self.refresh_detail_db_state();
                                self.refresh_library();
                            }
                        }
                    }
                });
            });

            if let Some(desc) = &details.description {
                ui.add_space(10.0);
                ui.label(desc);
            }

            ui.add_space(12.0);
            ui.separator();
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.heading(format!("Chapters ({})", self.detail_chapters.len()));
                if self.detail_loading {
                    ui.spinner();
                }
            });

            if let Some(err) = &self.detail_error {
                ui.colored_label(Color32::from_rgb(255, 130, 130), err);
            }

            if self.detail_chapters.is_empty()
                && !self.detail_loading
                && self.detail_error.is_none()
            {
                ui.label(RichText::new("No chapters returned.").color(Color32::GRAY));
            }

            ui.add_space(4.0);
            for chapter in &self.detail_chapters {
                let progress = self.detail_progress.get(&chapter.remote_id);
                egui::Frame::group(ui.style())
                    .inner_margin(8.0)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(RichText::new(chapter.display_label()).strong());
                                let mut sub = Vec::new();
                                if let Some(pc) = chapter.page_count {
                                    sub.push(format!("{pc} pages"));
                                }
                                if let Some(p) = progress {
                                    if p.completed {
                                        sub.push("Read ✓".to_string());
                                    } else if p.total_pages > 0 {
                                        sub.push(format!(
                                            "Page {} / {}",
                                            p.last_page_index + 1,
                                            p.total_pages
                                        ));
                                    }
                                }
                                if !sub.is_empty() {
                                    ui.label(
                                        RichText::new(sub.join("  •  "))
                                            .small()
                                            .color(Color32::GRAY),
                                    );
                                }
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let btn_text = if progress
                                    .is_some_and(|p| !p.completed && p.last_page_index > 0)
                                {
                                    "Resume"
                                } else {
                                    "Read"
                                };
                                if ui
                                    .add(egui::Button::new(btn_text).min_size(Vec2::new(72.0, 34.0)))
                                    .clicked()
                                {
                                    chapter_to_open = Some(chapter.clone());
                                }
                            });
                        });
                    });
                ui.add_space(3.0);
            }
        });

        if let Some(chapter) = chapter_to_open {
            self.open_reader(details, chapter, ctx);
        }
    }

    fn draw_reader(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut exit_reader = false;
        let mut page_changed = false;

        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            exit_reader = true;
        }
        let go_prev_key =
            ui.input(|i| i.key_pressed(egui::Key::ArrowLeft) || i.key_pressed(egui::Key::A));
        let go_next_key = ui.input(|i| {
            i.key_pressed(egui::Key::ArrowRight)
                || i.key_pressed(egui::Key::D)
                || i.key_pressed(egui::Key::Space)
        });

        let mut images_to_fetch: Vec<(String, Option<String>, bool)> = Vec::new();

        if let Some(reader) = &mut self.reader {
            let use_auth = reader.manga.source_type == SOURCE_SUWAYOMI;
            let referer = Some(reader.manga.url.clone());

            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(egui::Button::new("← Back").min_size(Vec2::new(68.0, 34.0)))
                    .clicked()
                {
                    exit_reader = true;
                }
                let mode_label = match reader.mode {
                    ReadingMode::SinglePage => "Paged",
                    ReadingMode::VerticalScroll => "Scroll",
                };
                if ui
                    .add(egui::Button::new(mode_label).min_size(Vec2::new(62.0, 34.0)))
                    .clicked()
                {
                    reader.mode = match reader.mode {
                        ReadingMode::SinglePage => ReadingMode::VerticalScroll,
                        ReadingMode::VerticalScroll => ReadingMode::SinglePage,
                    };
                }
                if !reader.pages.is_empty() {
                    ui.label(
                        RichText::new(format!(
                            "{} / {}",
                            reader.current_page + 1,
                            reader.pages.len()
                        ))
                        .strong(),
                    );
                }
            });
            ui.separator();

            if reader.loading {
                ui.centered_and_justified(|ui| {
                    ui.spinner();
                });
            } else if let Some(err) = &reader.error {
                ui.colored_label(Color32::from_rgb(255, 130, 130), err);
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

                        let footer_h = 44.0;
                        let avail = Vec2::new(
                            ui.available_width().max(200.0),
                            (ui.available_height() - footer_h).max(200.0),
                        );
                        let (area_rect, resp) = ui.allocate_exact_size(avail, Sense::click());
                        if resp.clicked() {
                            if let Some(pos) = resp.interact_pointer_pos() {
                                if tap_turns_prev(pos.x, area_rect.left(), area_rect.width()) {
                                    if reader.current_page > 0 {
                                        reader.current_page -= 1;
                                        page_changed = true;
                                    }
                                } else if reader.current_page + 1 < total {
                                    reader.current_page += 1;
                                    page_changed = true;
                                }
                            }
                        }

                        if let Some(tex) = self.textures.get(&current_url) {
                            let size = fit_within(tex.size_vec2(), avail);
                            let image_rect = egui::Rect::from_center_size(area_rect.center(), size);
                            ui.painter().image(
                                tex.id(),
                                image_rect,
                                egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                                Color32::WHITE,
                            );
                        } else if self.failed_images.contains(&current_url) {
                            ui.painter().text(
                                area_rect.center(),
                                egui::Align2::CENTER_CENTER,
                                "Failed to load page image",
                                egui::FontId::proportional(15.0),
                                Color32::from_rgb(255, 130, 130),
                            );
                        } else {
                            ui.painter().text(
                                area_rect.center(),
                                egui::Align2::CENTER_CENTER,
                                "Loading page…",
                                egui::FontId::proportional(15.0),
                                Color32::LIGHT_GRAY,
                            );
                        }

                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(
                                    reader.current_page > 0,
                                    egui::Button::new("← Prev").min_size(Vec2::new(68.0, 34.0)),
                                )
                                .clicked()
                            {
                                reader.current_page -= 1;
                                page_changed = true;
                            }
                            let mut page_num = reader.current_page + 1;
                            if ui
                                .add(egui::Slider::new(&mut page_num, 1..=total).show_value(false))
                                .changed()
                            {
                                reader.current_page = page_num - 1;
                                page_changed = true;
                            }
                            if ui
                                .add_enabled(
                                    reader.current_page + 1 < total,
                                    egui::Button::new("Next →").min_size(Vec2::new(68.0, 34.0)),
                                )
                                .clicked()
                            {
                                reader.current_page += 1;
                                page_changed = true;
                            }
                        });
                    }
                    ReadingMode::VerticalScroll => {
                        let page_urls: Vec<String> =
                            reader.pages.iter().map(|p| p.url.clone()).collect();
                        for url in &page_urls {
                            images_to_fetch.push((url.clone(), referer.clone(), use_auth));
                        }
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            let max_w = ui.available_width().min(980.0);
                            for (idx, url) in page_urls.iter().enumerate() {
                                ui.vertical_centered(|ui| {
                                    if let Some(tex) = self.textures.get(url) {
                                        let orig = tex.size_vec2();
                                        let scale = (max_w / orig.x.max(1.0)).min(2.0);
                                        ui.image((tex.id(), orig * scale));
                                    } else if self.failed_images.contains(url) {
                                        ui.colored_label(
                                            Color32::from_rgb(255, 130, 130),
                                            format!("Failed to load page {}", idx + 1),
                                        );
                                    } else {
                                        ui.add_space(16.0);
                                        ui.spinner();
                                        ui.label(format!("Loading page {}…", idx + 1));
                                        ui.add_space(16.0);
                                    }
                                });
                                ui.add_space(4.0);
                            }
                        });
                    }
                }
            }
        }

        for (url, referer, auth) in images_to_fetch {
            self.request_image(&url, referer.as_deref(), auth, ctx);
        }

        if page_changed {
            self.persist_current_reader_progress();
        }

        if exit_reader {
            self.persist_current_reader_progress();
            self.reader = None;
            self.refresh_detail_db_state();
            self.refresh_history();
            self.view = ActiveView::Details;
        }
    }

    fn draw_history(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            ui.heading("History");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Clear History").clicked() {
                    let _ = self.db.clear_history();
                    self.refresh_history();
                }
            });
        });
        ui.add_space(8.0);

        if self.history.is_empty() {
            ui.label(RichText::new("No reading history yet.").color(Color32::GRAY));
            return;
        }

        let items = self.history.clone();
        let mut open_target: Option<MangaSummary> = None;

        egui::ScrollArea::vertical().show(ui, |ui| {
            for entry in items {
                let use_auth = entry.source_type == SOURCE_SUWAYOMI;
                if let Some(cover) = &entry.cover_url {
                    self.request_image(cover, Some(&entry.manga_url), use_auth, ctx);
                }

                egui::Frame::group(ui.style())
                    .inner_margin(10.0)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            self.draw_thumbnail(ui, entry.cover_url.as_deref(), Vec2::new(56.0, 80.0));
                            ui.add_space(8.0);
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&entry.manga_title).strong().size(15.0));
                                ui.label(&entry.chapter_label);
                                let status_text = if entry.completed {
                                    "Completed ✓".to_string()
                                } else if entry.total_pages > 0 {
                                    format!(
                                        "Page {} / {}",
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
                                        status_text,
                                        format_timestamp(entry.last_read_at)
                                    ))
                                    .small()
                                    .color(Color32::GRAY),
                                );
                                ui.add_space(4.0);
                                if ui
                                    .add(
                                        egui::Button::new("Open Manga")
                                            .min_size(Vec2::new(104.0, 32.0)),
                                    )
                                    .clicked()
                                {
                                    open_target = Some(MangaSummary {
                                        source_type: entry.source_type,
                                        source_id: entry.source_id,
                                        source_name: entry.source_name,
                                        remote_id: entry.manga_remote_id,
                                        title: entry.manga_title,
                                        url: entry.manga_url,
                                        cover_url: entry.cover_url,
                                        description: None,
                                    });
                                }
                            });
                        });
                    });
                ui.add_space(6.0);
            }
        });

        if let Some(summary) = open_target {
            self.open_details_for_summary(summary, ctx);
        }
    }

    fn draw_settings(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.heading("Settings");
        ui.add_space(10.0);

        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Frame::group(ui.style())
                .inner_margin(12.0)
                .show(ui, |ui| {
                    ui.label(RichText::new("Aidoku Community Sources").strong());
                    ui.label(
                        RichText::new("Default repo uses Aidoku-Community/sources (Indonesian & English WASM .aix packages, no MangaDex required).")
                            .small()
                            .color(Color32::GRAY),
                    );
                    ui.add_space(6.0);
                    ui.label("Index JSON URL:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings.aidoku_repo_url)
                            .desired_width(ui.available_width().min(360.0)),
                    );
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Default reading mode:");
                        egui::ComboBox::from_id_salt("default_reading_mode")
                            .selected_text(self.settings.reading_mode.label())
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut self.settings.reading_mode,
                                    ReadingMode::VerticalScroll,
                                    "Vertical scroll",
                                );
                                ui.selectable_value(
                                    &mut self.settings.reading_mode,
                                    ReadingMode::SinglePage,
                                    "Single page",
                                );
                            });
                    });
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add(egui::Button::new("Save Settings").min_size(Vec2::new(112.0, 34.0)))
                            .clicked()
                        {
                            match self.db.save_settings(&self.settings) {
                                Ok(_) => self.settings_message = Some("Settings saved.".to_string()),
                                Err(err) => {
                                    self.settings_message =
                                        Some(format!("Failed to save settings: {err}"))
                                }
                            }
                        }
                        if ui
                            .add(egui::Button::new("Reload Aidoku Repo").min_size(Vec2::new(140.0, 34.0)))
                            .clicked()
                        {
                            let _ = self.db.save_settings(&self.settings);
                            self.fetch_aidoku_repo(ctx);
                        }
                    });
                });

            ui.add_space(10.0);
            egui::Frame::group(ui.style())
                .inner_margin(12.0)
                .show(ui, |ui| {
                    ui.label(RichText::new("Suwayomi / Companion Server (Optional)").strong());
                    ui.add_space(4.0);
                    ui.label("Server URL:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings.suwayomi_url)
                            .desired_width(ui.available_width().min(320.0)),
                    );
                    ui.label("Username (optional):");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings.suwayomi_username)
                            .desired_width(ui.available_width().min(220.0)),
                    );
                    ui.label("Password (optional):");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings.suwayomi_password)
                            .password(true)
                            .desired_width(ui.available_width().min(220.0)),
                    );
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(
                                !self.suwayomi_loading,
                                egui::Button::new("Test & Load Sources")
                                    .min_size(Vec2::new(148.0, 34.0)),
                            )
                            .clicked()
                        {
                            let _ = self.db.save_settings(&self.settings);
                            self.load_suwayomi_sources(ctx);
                        }
                        if self.suwayomi_loading {
                            ui.spinner();
                        }
                    });
                });

            if let Some(msg) = &self.settings_message {
                ui.add_space(6.0);
                let color = if msg.contains("failed") || msg.contains("Failed") {
                    Color32::from_rgb(255, 130, 130)
                } else {
                    Color32::from_rgb(130, 220, 150)
                };
                ui.colored_label(color, msg);
            }

            ui.add_space(10.0);
            egui::Frame::group(ui.style())
                .inner_margin(12.0)
                .show(ui, |ui| {
                    ui.label(RichText::new("Diagnostics").strong());
                    ui.label(
                        RichText::new(format!("Database: {}", self.db_path.display()))
                            .small()
                            .color(Color32::GRAY),
                    );
                    ui.label(
                        RichText::new(format!("Aidoku dir: {}", self.sources_dir().display()))
                            .small()
                            .color(Color32::GRAY),
                    );
                    ui.label(
                        RichText::new(format!("Startup log: {}", self.log_path.display()))
                            .small()
                            .color(Color32::GRAY),
                    );
                    if ui.button("Clear image cache").clicked() {
                        self.textures.clear();
                        self.failed_images.clear();
                        self.settings_message = Some("Image cache cleared.".to_string());
                    }
                });
        });
    }

    fn draw_thumbnail(&self, ui: &mut egui::Ui, cover_url: Option<&str>, size: Vec2) {
        if let Some(url) = cover_url {
            if let Some(tex) = self.textures.get(url) {
                let draw_size = fit_within(tex.size_vec2(), size);
                ui.image((tex.id(), draw_size));
                return;
            }
        }
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        ui.painter()
            .rect_filled(rect, 4.0, Color32::from_rgb(45, 50, 62));
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "No Cover",
            egui::FontId::proportional(11.0),
            Color32::from_rgb(140, 148, 165),
        );
    }
}

impl eframe::App for TachiyomiApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.process_events(ctx);

        let is_mobile_layout = ctx.screen_rect().width() < MOBILE_BREAKPOINT_WIDTH;
        if self.view != ActiveView::Reader {
            if is_mobile_layout {
                self.draw_bottom_nav(ctx);
            } else {
                self.draw_sidebar(ctx);
            }
        }

        egui::CentralPanel::default().show(ctx, |ui| match self.view {
            ActiveView::Library => self.draw_library(ui, ctx),
            ActiveView::Browse => self.draw_browse(ui, ctx),
            ActiveView::History => self.draw_history(ui, ctx),
            ActiveView::Settings => self.draw_settings(ui, ctx),
            ActiveView::Details => self.draw_details(ui, ctx),
            ActiveView::Reader => self.draw_reader(ui, ctx),
        });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.persist_current_reader_progress();
    }
}

fn configure_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = Color32::from_rgb(20, 23, 30);
    visuals.panel_fill = Color32::from_rgb(24, 28, 36);
    visuals.selection.bg_fill = Color32::from_rgb(66, 118, 224);
    ctx.set_visuals(visuals);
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

fn tap_turns_prev(tap_x: f32, left: f32, width: f32) -> bool {
    width > 0.0 && tap_x < left + width * 0.33
}

fn format_timestamp(millis: i64) -> String {
    DateTime::from_timestamp_millis(millis)
        .map(|dt| dt.with_timezone(&Local).format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_else(|| "Unknown".to_string())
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
    fn reader_tap_zone_splits_left_third_for_prev() {
        assert!(tap_turns_prev(50.0, 0.0, 300.0));
        assert!(!tap_turns_prev(150.0, 0.0, 300.0));
        assert!(!tap_turns_prev(280.0, 0.0, 300.0));
    }
}
