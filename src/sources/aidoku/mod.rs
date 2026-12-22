pub mod repo;
pub mod runtime;
pub mod types;

use crate::model::{ChapterInfo, MangaDetails, MangaSummary, ResolvedPage, SOURCE_AIDOKU};
use anyhow::{Context, Result};
use runtime::AidokuInstance;
use std::fs;
use types::{
    AidokuChapter, AidokuManga, AidokuPageContent, InstalledAidokuSource, MangaStatus,
};

fn load_wasm(source: &InstalledAidokuSource) -> Result<Vec<u8>> {
    fs::read(&source.wasm_path)
        .with_context(|| format!("failed to read WASM file {}", source.wasm_path))
}

fn to_aidoku_manga_stub(remote_id: &str, title: &str, url: &str, cover: Option<&str>) -> AidokuManga {
    AidokuManga {
        key: remote_id.to_string(),
        title: title.to_string(),
        cover: cover.map(ToString::to_string),
        url: (!url.is_empty()).then(|| url.to_string()),
        ..Default::default()
    }
}

pub fn search_blocking(
    source: &InstalledAidokuSource,
    query: &str,
    page: i32,
) -> Result<Vec<MangaSummary>> {
    let wasm = load_wasm(source)?;
    let mut inst = AidokuInstance::load(&wasm)?;
    let res = inst.search(query, page)?;
    Ok(res
        .entries
        .into_iter()
        .map(|m| MangaSummary {
            source_type: SOURCE_AIDOKU.to_string(),
            source_id: source.id.clone(),
            source_name: source.name.clone(),
            remote_id: m.key.clone(),
            title: m.title,
            url: m.url.unwrap_or_else(|| m.key),
            cover_url: m.cover,
            description: m.description,
        })
        .collect())
}

pub fn details_and_chapters_blocking(
    source: &InstalledAidokuSource,
    remote_id: &str,
    title: &str,
    url: &str,
    cover: Option<&str>,
) -> Result<(MangaDetails, Vec<ChapterInfo>)> {
    let wasm = load_wasm(source)?;
    let mut inst = AidokuInstance::load(&wasm)?;
    let stub = to_aidoku_manga_stub(remote_id, title, url, cover);
    let updated = inst.manga_update(&stub, true, true)?;

    let details = MangaDetails {
        source_type: SOURCE_AIDOKU.to_string(),
        source_id: source.id.clone(),
        source_name: source.name.clone(),
        remote_id: updated.key,
        title: updated.title,
        url: updated.url.unwrap_or_else(|| url.to_string()),
        description: updated.description,
        status: match updated.status {
            MangaStatus::Unknown => None,
            s => Some(s.label().to_string()),
        },
        authors: updated.authors.unwrap_or_default(),
        artists: updated.artists.unwrap_or_default(),
        cover_url: updated.cover.or_else(|| cover.map(ToString::to_string)),
    };

    let chapters = updated
        .chapters
        .unwrap_or_default()
        .into_iter()
        .map(|c| ChapterInfo {
            remote_id: c.key,
            title: c.title.unwrap_or_default(),
            chapter_number: c.chapter_number.map(|n| {
                if n.fract() == 0.0 {
                    format!("{}", n as i64)
                } else {
                    format!("{n}")
                }
            }),
            volume: c.volume_number.map(|n| {
                if n.fract() == 0.0 {
                    format!("{}", n as i64)
                } else {
                    format!("{n}")
                }
            }),
            language: c.language,
            scanlator: c.scanlators.and_then(|s| s.into_iter().next()),
            page_count: None,
        })
        .collect();

    Ok((details, chapters))
}

pub fn page_list_blocking(
    source: &InstalledAidokuSource,
    manga_key: &str,
    manga_title: &str,
    manga_url: &str,
    chapter_key: &str,
    chapter_title: &str,
) -> Result<Vec<ResolvedPage>> {
    let wasm = load_wasm(source)?;
    let mut inst = AidokuInstance::load(&wasm)?;
    let manga = to_aidoku_manga_stub(manga_key, manga_title, manga_url, None);
    let chapter = AidokuChapter {
        key: chapter_key.to_string(),
        title: (!chapter_title.is_empty()).then(|| chapter_title.to_string()),
        ..Default::default()
    };
    let pages = inst.page_list(&manga, &chapter)?;
    Ok(pages
        .into_iter()
        .enumerate()
        .filter_map(|(idx, p)| match p.content {
            AidokuPageContent::Url(url, _) => Some(ResolvedPage { index: idx, url }),
            _ => None,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "hits live Aidoku repo and Indonesian source sites"]
    fn live_aidoku_indonesian_source_search_and_details() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let client = crate::sources::build_http_client().unwrap();
        let index = rt
            .block_on(repo::fetch_repo_index(&client, types::DEFAULT_AIDOKU_REPO_URL))
            .expect("fetch Aidoku index");
        let tmp = std::env::temp_dir().join("tdnp_aidoku_live_test");
        let _ = std::fs::remove_dir_all(&tmp);

        let candidates: Vec<_> = index
            .sources
            .iter()
            .filter(|s| s.id.starts_with("id."))
            .collect();
        assert!(!candidates.is_empty(), "expected Indonesian sources in index");

        let mut any_instantiated = false;
        let mut any_results = false;
        for entry in candidates {
            let installed = match rt.block_on(repo::install_aix_source(&client, &tmp, entry)) {
                Ok(i) => i,
                Err(e) => {
                    println!("install {} failed: {e}", entry.id);
                    continue;
                }
            };
            let wasm = match load_wasm(&installed) {
                Ok(w) => w,
                Err(e) => {
                    println!("load_wasm {} failed: {e}", entry.id);
                    continue;
                }
            };
            match AidokuInstance::load(&wasm) {
                Ok(mut inst) => {
                    any_instantiated = true;
                    println!("INSTANTIATED: {} ({})", entry.id, entry.name);
                    match inst.search("one", 1) {
                        Ok(res) => {
                            println!("  SEARCH {} -> {} entries", entry.id, res.entries.len());
                            if let Some(first) = res.entries.first() {
                                any_results = true;
                                println!("  FIRST: {} ({})", first.title, first.key);
                            }
                        }
                        Err(e) => println!("  SEARCH {} err: {e}", entry.id),
                    }
                }
                Err(e) => println!("INSTANTIATE {} ERR: {e:#}", entry.id),
            }
        }
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(any_instantiated, "at least one Indonesian Aidoku WASM source must instantiate");
        println!("any_results={any_results}");
    }
}
