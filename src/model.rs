use serde::{Deserialize, Serialize};

pub const SOURCE_AIDOKU: &str = "aidoku";
pub const SOURCE_SUWAYOMI: &str = "suwayomi";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadingMode {
    SinglePage,
    VerticalScroll,
}

impl ReadingMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            ReadingMode::SinglePage => "single",
            ReadingMode::VerticalScroll => "vertical",
        }
    }

    pub fn from_db(value: &str) -> Self {
        match value {
            "vertical" => ReadingMode::VerticalScroll,
            _ => ReadingMode::SinglePage,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            ReadingMode::SinglePage => "Single page",
            ReadingMode::VerticalScroll => "Vertical scroll",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MangaSummary {
    pub source_type: String,
    pub source_id: String,
    pub source_name: String,
    pub remote_id: String,
    pub title: String,
    pub url: String,
    pub cover_url: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MangaDetails {
    pub source_type: String,
    pub source_id: String,
    pub source_name: String,
    pub remote_id: String,
    pub title: String,
    pub url: String,
    pub description: Option<String>,
    pub status: Option<String>,
    pub authors: Vec<String>,
    pub artists: Vec<String>,
    pub cover_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChapterInfo {
    pub remote_id: String,
    pub title: String,
    pub chapter_number: Option<String>,
    pub volume: Option<String>,
    pub language: Option<String>,
    pub scanlator: Option<String>,
    pub page_count: Option<u32>,
}

impl ChapterInfo {
    pub fn display_label(&self) -> String {
        let mut parts = Vec::new();
        match &self.chapter_number {
            Some(num) if !num.trim().is_empty() => parts.push(format!("Chapter {}", num.trim())),
            _ => parts.push("Chapter —".to_string()),
        }
        if let Some(vol) = &self.volume {
            if !vol.trim().is_empty() {
                parts.push(format!("Vol. {}", vol.trim()));
            }
        }
        if !self.title.trim().is_empty() {
            parts.push(self.title.trim().to_string());
        }
        if let Some(group) = &self.scanlator {
            if !group.trim().is_empty() {
                parts.push(format!("[{}]", group.trim()));
            }
        }
        parts.join("  •  ")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LibraryManga {
    pub id: i64,
    pub source_type: String,
    pub source_id: String,
    pub source_name: String,
    pub remote_id: String,
    pub title: String,
    pub url: String,
    pub cover_url: Option<String>,
    pub description: Option<String>,
    pub status: Option<String>,
    pub authors: String,
    pub artists: String,
    pub favorite: bool,
    pub date_added: i64,
    pub last_read_at: Option<i64>,
    pub category_ids: Vec<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Category {
    pub id: i64,
    pub name: String,
    pub sort_order: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReadingProgress {
    pub source_type: String,
    pub manga_remote_id: String,
    pub chapter_remote_id: String,
    pub manga_title: String,
    pub chapter_label: String,
    pub last_page_index: u32,
    pub total_pages: u32,
    pub completed: bool,
    pub last_read_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HistoryEntry {
    pub source_type: String,
    pub source_id: String,
    pub source_name: String,
    pub manga_remote_id: String,
    pub manga_title: String,
    pub manga_url: String,
    pub cover_url: Option<String>,
    pub chapter_remote_id: String,
    pub chapter_label: String,
    pub last_page_index: u32,
    pub total_pages: u32,
    pub completed: bool,
    pub last_read_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeMode {
    Dark,
    Amoled,
    Light,
}

impl ThemeMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            ThemeMode::Dark => "dark",
            ThemeMode::Amoled => "amoled",
            ThemeMode::Light => "light",
        }
    }

    pub fn from_db(value: &str) -> Self {
        match value {
            "amoled" => ThemeMode::Amoled,
            "light" => ThemeMode::Light,
            _ => ThemeMode::Dark,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            ThemeMode::Dark => "Dark",
            ThemeMode::Amoled => "AMOLED",
            ThemeMode::Light => "Light",
        }
    }

    pub fn all() -> &'static [ThemeMode] {
        &[ThemeMode::Dark, ThemeMode::Amoled, ThemeMode::Light]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppTheme {
    Default,
    MidnightDusk,
    Tako,
    SapphireDusk,
    FlatLime,
    Strawberries,
    Lavender,
    YinYang,
}

impl AppTheme {
    pub fn as_str(&self) -> &'static str {
        match self {
            AppTheme::Default => "default",
            AppTheme::MidnightDusk => "midnight_dusk",
            AppTheme::Tako => "tako",
            AppTheme::SapphireDusk => "sapphire_dusk",
            AppTheme::FlatLime => "flat_lime",
            AppTheme::Strawberries => "strawberries",
            AppTheme::Lavender => "lavender",
            AppTheme::YinYang => "yin_yang",
        }
    }

    pub fn from_db(value: &str) -> Self {
        match value {
            "midnight_dusk" => AppTheme::MidnightDusk,
            "tako" => AppTheme::Tako,
            "sapphire_dusk" => AppTheme::SapphireDusk,
            "flat_lime" => AppTheme::FlatLime,
            "strawberries" => AppTheme::Strawberries,
            "lavender" => AppTheme::Lavender,
            "yin_yang" => AppTheme::YinYang,
            _ => AppTheme::Default,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            AppTheme::Default => "Default",
            AppTheme::MidnightDusk => "Midnight Dusk",
            AppTheme::Tako => "Tako",
            AppTheme::SapphireDusk => "Sapphire Dusk",
            AppTheme::FlatLime => "Flat Lime",
            AppTheme::Strawberries => "Strawberries",
            AppTheme::Lavender => "Lavender",
            AppTheme::YinYang => "Yin Yang",
        }
    }

    pub fn all() -> &'static [AppTheme] {
        &[
            AppTheme::Default,
            AppTheme::MidnightDusk,
            AppTheme::Tako,
            AppTheme::SapphireDusk,
            AppTheme::FlatLime,
            AppTheme::Strawberries,
            AppTheme::Lavender,
            AppTheme::YinYang,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LibraryDisplayMode {
    CompactGrid,
    ComfortableGrid,
    List,
}

impl LibraryDisplayMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            LibraryDisplayMode::CompactGrid => "compact_grid",
            LibraryDisplayMode::ComfortableGrid => "comfortable_grid",
            LibraryDisplayMode::List => "list",
        }
    }

    pub fn from_db(value: &str) -> Self {
        match value {
            "comfortable_grid" => LibraryDisplayMode::ComfortableGrid,
            "list" => LibraryDisplayMode::List,
            _ => LibraryDisplayMode::CompactGrid,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            LibraryDisplayMode::CompactGrid => "Compact grid",
            LibraryDisplayMode::ComfortableGrid => "Comfortable grid",
            LibraryDisplayMode::List => "List",
        }
    }

    pub fn all() -> &'static [LibraryDisplayMode] {
        &[
            LibraryDisplayMode::CompactGrid,
            LibraryDisplayMode::ComfortableGrid,
            LibraryDisplayMode::List,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LibrarySort {
    Alphabetical,
    LastRead,
    DateAdded,
}

impl LibrarySort {
    pub fn as_str(&self) -> &'static str {
        match self {
            LibrarySort::Alphabetical => "alpha",
            LibrarySort::LastRead => "last_read",
            LibrarySort::DateAdded => "date_added",
        }
    }

    pub fn from_db(value: &str) -> Self {
        match value {
            "last_read" => LibrarySort::LastRead,
            "date_added" => LibrarySort::DateAdded,
            _ => LibrarySort::Alphabetical,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            LibrarySort::Alphabetical => "Alphabetically",
            LibrarySort::LastRead => "Last read",
            LibrarySort::DateAdded => "Date added",
        }
    }

    pub fn all() -> &'static [LibrarySort] {
        &[
            LibrarySort::Alphabetical,
            LibrarySort::LastRead,
            LibrarySort::DateAdded,
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChapterSort {
    SourceOrder,
    NewestFirst,
    OldestFirst,
}

impl ChapterSort {
    pub fn as_str(&self) -> &'static str {
        match self {
            ChapterSort::SourceOrder => "source",
            ChapterSort::NewestFirst => "newest",
            ChapterSort::OldestFirst => "oldest",
        }
    }

    pub fn from_db(value: &str) -> Self {
        match value {
            "newest" => ChapterSort::NewestFirst,
            "oldest" => ChapterSort::OldestFirst,
            _ => ChapterSort::SourceOrder,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            ChapterSort::SourceOrder => "Source order",
            ChapterSort::NewestFirst => "Newest first",
            ChapterSort::OldestFirst => "Oldest first",
        }
    }

    pub fn cycle(&self) -> Self {
        match self {
            ChapterSort::SourceOrder => ChapterSort::NewestFirst,
            ChapterSort::NewestFirst => ChapterSort::OldestFirst,
            ChapterSort::OldestFirst => ChapterSort::SourceOrder,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppSettings {
    pub aidoku_repo_url: String,
    pub reading_mode: ReadingMode,
    pub suwayomi_url: String,
    pub suwayomi_username: String,
    pub suwayomi_password: String,
    pub preferred_language: String,
    pub theme_mode: ThemeMode,
    pub app_theme: AppTheme,
    pub library_display: LibraryDisplayMode,
    pub library_sort: LibrarySort,
    pub library_columns: u8, // 0 = auto
    pub chapter_sort: ChapterSort,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            aidoku_repo_url: "https://aidoku-community.github.io/sources/index.min.json".to_string(),
            reading_mode: ReadingMode::VerticalScroll,
            suwayomi_url: "http://127.0.0.1:4567".to_string(),
            suwayomi_username: String::new(),
            suwayomi_password: String::new(),
            preferred_language: "id".to_string(),
            theme_mode: ThemeMode::Dark,
            app_theme: AppTheme::Default,
            library_display: LibraryDisplayMode::CompactGrid,
            library_sort: LibrarySort::Alphabetical,
            library_columns: 0,
            chapter_sort: ChapterSort::SourceOrder,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SuwayomiSource {
    pub id: String,
    pub name: String,
    pub lang: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPage {
    pub index: usize,
    pub url: String,
}
