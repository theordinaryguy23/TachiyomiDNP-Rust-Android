use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const DEFAULT_AIDOKU_REPO_URL: &str = "https://aidoku-community.github.io/sources/index.min.json";

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AidokuRepoIndex {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub sources: Vec<AidokuSourceEntry>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct AidokuSourceEntry {
    pub id: String,
    pub name: String,
    pub version: u32,
    #[serde(rename = "iconURL", default)]
    pub icon_url: String,
    #[serde(rename = "downloadURL", default)]
    pub download_url: String,
    #[serde(default)]
    pub languages: Vec<String>,
    #[serde(rename = "contentRating", default)]
    pub content_rating: u8,
    #[serde(rename = "baseURL", default)]
    pub base_url: String,
    #[serde(rename = "minAppVersion", default)]
    pub min_app_version: String,
}

impl AidokuSourceEntry {
    pub fn supports_language(&self, lang_filter: &str) -> bool {
        if lang_filter.is_empty() || lang_filter == "all" {
            return true;
        }
        self.languages.iter().any(|l| l.eq_ignore_ascii_case(lang_filter))
    }

    pub fn is_indonesian(&self) -> bool {
        self.languages.iter().any(|l| l.eq_ignore_ascii_case("id"))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InstalledAidokuSource {
    pub id: String,
    pub name: String,
    pub version: u32,
    pub base_url: String,
    pub languages: Vec<String>,
    pub wasm_path: String,
    pub icon_url: Option<String>,
}

// --- Aidoku 0.8+ wire types (must match aidoku-rs field order for postcard!) ---

pub type PageContext = HashMap<String, String>;

#[derive(Default, PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
pub enum MangaStatus {
    #[default]
    Unknown = 0,
    Ongoing,
    Completed,
    Cancelled,
    Hiatus,
}

impl MangaStatus {
    pub fn label(&self) -> &'static str {
        match self {
            MangaStatus::Unknown => "Unknown",
            MangaStatus::Ongoing => "Ongoing",
            MangaStatus::Completed => "Completed",
            MangaStatus::Cancelled => "Cancelled",
            MangaStatus::Hiatus => "Hiatus",
        }
    }
}

#[derive(Default, PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ContentRating {
    #[default]
    Unknown = 0,
    Safe,
    Suggestive,
    Nsfw,
}

#[derive(Default, PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
pub enum Viewer {
    #[default]
    Unknown = 0,
    LeftToRight,
    RightToLeft,
    Vertical,
    Webtoon,
}

#[derive(Default, PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
pub enum UpdateStrategy {
    #[default]
    Always,
    Never,
}

#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AidokuManga {
    pub key: String,
    pub title: String,
    pub cover: Option<String>,
    pub artists: Option<Vec<String>>,
    pub authors: Option<Vec<String>>,
    pub description: Option<String>,
    pub url: Option<String>,
    pub tags: Option<Vec<String>>,
    pub status: MangaStatus,
    pub content_rating: ContentRating,
    pub viewer: Viewer,
    pub update_strategy: UpdateStrategy,
    pub next_update_time: Option<i64>,
    pub chapters: Option<Vec<AidokuChapter>>,
}

#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AidokuMangaPageResult {
    pub entries: Vec<AidokuManga>,
    pub has_next_page: bool,
}

#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AidokuChapter {
    pub key: String,
    pub title: Option<String>,
    pub chapter_number: Option<f32>,
    pub volume_number: Option<f32>,
    pub date_uploaded: Option<i64>,
    pub scanlators: Option<Vec<String>>,
    pub url: Option<String>,
    pub language: Option<String>,
    pub thumbnail: Option<String>,
    pub locked: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AidokuImageRef {
    pub rid: i32,
    pub externally_managed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AidokuPageContent {
    Url(String, Option<PageContext>),
    Text(String),
    Image(AidokuImageRef),
    Zip(String, String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AidokuPage {
    pub content: AidokuPageContent,
    pub thumbnail: Option<String>,
    pub has_description: bool,
    pub description: Option<String>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AidokuFilterValue {
    Text { id: String, value: String },
    Sort { id: String, index: i32, ascending: bool },
    Check { id: String, value: i32 },
    Select { id: String, value: String },
    MultiSelect {
        id: String,
        included: Vec<String>,
        excluded: Vec<String>,
    },
    Range {
        id: String,
        from: Option<f32>,
        to: Option<f32>,
    },
}

#[allow(dead_code)]
#[derive(Default, PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ListingKind {
    #[default]
    Default,
    List,
}

#[allow(dead_code)]
#[derive(Default, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Listing {
    pub id: String,
    pub name: String,
    pub kind: ListingKind,
}
