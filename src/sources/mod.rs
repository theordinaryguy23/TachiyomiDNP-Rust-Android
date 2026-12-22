pub mod aidoku;
pub mod suwayomi;

use anyhow::{anyhow, Result};
use reqwest::Client;
use std::time::Duration;

pub const USER_AGENT: &str = "TachiyomiDNP-Rust-Android/0.1.0";

pub fn build_http_client() -> Result<Client> {
    Ok(Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .build()?)
}

pub async fn fetch_image_bytes(client: &Client, url: &str, referer: Option<&str>) -> Result<Vec<u8>> {
    let mut req = client.get(url);
    if let Some(ref_url) = referer {
        if !ref_url.trim().is_empty() {
            req = req.header("Referer", ref_url.trim());
        }
    }
    let resp = req.send().await?;
    if !resp.status().is_success() {
        return Err(anyhow!("Image HTTP {}", resp.status().as_u16()));
    }
    Ok(resp.bytes().await?.to_vec())
}
