use super::types::{AidokuRepoIndex, AidokuSourceEntry, InstalledAidokuSource};
use anyhow::{anyhow, Context, Result};
use reqwest::Client;
use serde::Deserialize;
use std::fs;
use std::io::{Cursor, Read};
use std::path::Path;
use zip::ZipArchive;

pub fn resolve_asset_url(index_url: &str, relative_or_absolute: &str) -> String {
    if relative_or_absolute.starts_with("http://") || relative_or_absolute.starts_with("https://") {
        return relative_or_absolute.to_string();
    }
    let base = index_url
        .rsplit_once('/')
        .map(|(dir, _)| dir)
        .unwrap_or(index_url)
        .trim_end_matches('/');
    format!("{base}/{}", relative_or_absolute.trim_start_matches('/'))
}

pub async fn fetch_repo_index(client: &Client, index_url: &str) -> Result<AidokuRepoIndex> {
    let trimmed = index_url.trim();
    anyhow::ensure!(!trimmed.is_empty(), "Aidoku repository URL is empty");
    let resp = client
        .get(trimmed)
        .header("Accept", "application/json")
        .send()
        .await?;
    if !resp.status().is_success() {
        return Err(anyhow!(
            "Aidoku repo returned HTTP {} for {}",
            resp.status().as_u16(),
            trimmed
        ));
    }
    let mut index: AidokuRepoIndex = resp
        .json()
        .await
        .with_context(|| format!("failed to parse Aidoku index JSON from {trimmed}"))?;
    for src in &mut index.sources {
        if !src.icon_url.is_empty() {
            src.icon_url = resolve_asset_url(trimmed, &src.icon_url);
        }
        if !src.download_url.is_empty() {
            src.download_url = resolve_asset_url(trimmed, &src.download_url);
        }
    }
    Ok(index)
}

#[derive(Deserialize)]
struct AixSourceManifest {
    info: AixSourceInfo,
}

#[derive(Deserialize)]
struct AixSourceInfo {
    id: String,
    name: String,
    version: u32,
    #[serde(default)]
    url: String,
    #[serde(default)]
    languages: Vec<String>,
}

pub async fn install_aix_source(
    client: &Client,
    install_dir: &Path,
    entry: &AidokuSourceEntry,
) -> Result<InstalledAidokuSource> {
    anyhow::ensure!(
        !entry.download_url.is_empty(),
        "Source {} has no download URL",
        entry.id
    );
    let resp = client.get(&entry.download_url).send().await?;
    if !resp.status().is_success() {
        return Err(anyhow!(
            "Failed to download {} (HTTP {})",
            entry.name,
            resp.status().as_u16()
        ));
    }
    let bytes = resp.bytes().await?;
    extract_aix_bytes(install_dir, entry, &bytes)
}

pub fn extract_aix_bytes(
    install_dir: &Path,
    entry: &AidokuSourceEntry,
    aix_bytes: &[u8],
) -> Result<InstalledAidokuSource> {
    fs::create_dir_all(install_dir)
        .with_context(|| format!("failed to create {}", install_dir.display()))?;

    let mut archive = ZipArchive::new(Cursor::new(aix_bytes))
        .context("failed to open .aix zip archive")?;

    let mut wasm_bytes: Option<Vec<u8>> = None;
    let mut manifest: Option<AixSourceManifest> = None;

    for i in 0..archive.len() {
        let mut file = archive.by_index(i)?;
        let name = file.name().to_string();
        if name.ends_with("Payload/main.wasm") || name == "main.wasm" {
            let mut buf = Vec::new();
            file.read_to_end(&mut buf)?;
            wasm_bytes = Some(buf);
        } else if name.ends_with("Payload/source.json") || name == "source.json" {
            let mut text = String::new();
            file.read_to_string(&mut text)?;
            manifest = serde_json::from_str(&text).ok();
        }
    }

    let wasm = wasm_bytes.ok_or_else(|| anyhow!(".aix package missing Payload/main.wasm"))?;

    let safe_id: String = entry
        .id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' { c } else { '_' })
        .collect();
    let wasm_path = install_dir.join(format!("{safe_id}.wasm"));
    let meta_path = install_dir.join(format!("{safe_id}.json"));

    fs::write(&wasm_path, &wasm)
        .with_context(|| format!("failed to write {}", wasm_path.display()))?;

    let info = manifest.map(|m| m.info);
    let installed = InstalledAidokuSource {
        id: info.as_ref().map(|i| i.id.clone()).unwrap_or_else(|| entry.id.clone()),
        name: info.as_ref().map(|i| i.name.clone()).unwrap_or_else(|| entry.name.clone()),
        version: info.as_ref().map(|i| i.version).unwrap_or(entry.version),
        base_url: info
            .as_ref()
            .map(|i| i.url.clone())
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| entry.base_url.clone()),
        languages: info
            .as_ref()
            .map(|i| i.languages.clone())
            .filter(|l| !l.is_empty())
            .unwrap_or_else(|| entry.languages.clone()),
        wasm_path: wasm_path.to_string_lossy().to_string(),
        icon_url: (!entry.icon_url.is_empty()).then(|| entry.icon_url.clone()),
    };

    let meta_json = serde_json::to_string_pretty(&installed)?;
    fs::write(&meta_path, meta_json)?;
    Ok(installed)
}

pub fn load_installed_sources(install_dir: &Path) -> Vec<InstalledAidokuSource> {
    let Ok(entries) = fs::read_dir(install_dir) else {
        return Vec::new();
    };
    let mut sources = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        if let Ok(text) = fs::read_to_string(&path) {
            if let Ok(src) = serde_json::from_str::<InstalledAidokuSource>(&text) {
                if Path::new(&src.wasm_path).exists() {
                    sources.push(src);
                }
            }
        }
    }
    sources.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    sources
}

pub fn uninstall_source(install_dir: &Path, source_id: &str) -> Result<()> {
    let safe_id: String = source_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' { c } else { '_' })
        .collect();
    let wasm_path = install_dir.join(format!("{safe_id}.wasm"));
    let meta_path = install_dir.join(format!("{safe_id}.json"));
    if wasm_path.exists() {
        let _ = fs::remove_file(wasm_path);
    }
    if meta_path.exists() {
        let _ = fs::remove_file(meta_path);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_relative_and_absolute_asset_urls() {
        let index = "https://aidoku-community.github.io/sources/index.min.json";
        assert_eq!(
            resolve_asset_url(index, "sources/id.komikucom-v6.aix"),
            "https://aidoku-community.github.io/sources/sources/id.komikucom-v6.aix"
        );
        assert_eq!(
            resolve_asset_url(index, "https://cdn.example/a.aix"),
            "https://cdn.example/a.aix"
        );
    }

    #[test]
    fn filters_sources_by_language() {
        let s = AidokuSourceEntry {
            id: "id.komikucom".to_string(),
            name: "Komiku.com".to_string(),
            version: 6,
            icon_url: String::new(),
            download_url: String::new(),
            languages: vec!["id".to_string()],
            content_rating: 0,
            base_url: "https://01.komiku.asia".to_string(),
            min_app_version: "0.8.3".to_string(),
        };
        assert!(s.is_indonesian());
        assert!(s.supports_language("id"));
        assert!(s.supports_language("all"));
        assert!(!s.supports_language("en"));
    }
}
