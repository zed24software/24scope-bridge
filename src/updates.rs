use anyhow::Result;
use serde::Deserialize;

use crate::state::AppState;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES_URL: &str = "https://github.com/zed24software/24scope-bridge/releases/latest";
const API_URL: &str = "https://api.github.com/repos/zed24software/24scope-bridge/releases/latest";

#[derive(Deserialize)]
struct Release {
    tag_name: String,
}

pub async fn check(state: AppState) {
    let latest = match fetch_latest_tag().await {
        Ok(tag) => tag,
        Err(err) => {
            eprintln!("[updates] failed to fetch release info: {err:#}");
            return;
        }
    };

    if !is_newer(CURRENT_VERSION, &latest) {
        println!("[updates] up to date ({CURRENT_VERSION}), latest: {latest}");
        return;
    }

    println!("[updates] update available: {CURRENT_VERSION} → {latest}");
    let already_known = state.bridge.read().unwrap().latest_release.as_deref() == Some(&latest);
    state.bridge.write().unwrap().latest_release = Some(latest.clone());
    if !already_known {
        notify(latest).await;
    }
}

async fn fetch_latest_tag() -> Result<String> {
    let release: Release = reqwest::Client::new()
        .get(API_URL)
        .header("User-Agent", "24scope-bridge-update-checker")
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(release.tag_name)
}

async fn notify(latest: String) {
    let shown = tokio::task::spawn_blocking(move || {
        notify_rust::Notification::new()
            .summary("Update Available")
            .body(&format!(
                "24Scope Bridge {latest} is available. Use the tray menu to download it."
            ))
            .show()
            .map(|_| ())
    })
    .await;
    match shown {
        Ok(Ok(())) => {}
        Ok(Err(err)) => eprintln!("[updates] notification failed: {err}"),
        Err(err) => eprintln!("[updates] notification task failed: {err}"),
    }
}

fn parse_version(version: &str) -> Option<(u64, u64, u64)> {
    version
        .split(|c: char| !c.is_ascii_digit() && c != '.')
        .find_map(|chunk| {
            let mut numbers = chunk.split('.').map(str::parse::<u64>);
            match (numbers.next(), numbers.next(), numbers.next()) {
                (Some(Ok(major)), Some(Ok(minor)), Some(Ok(patch))) => Some((major, minor, patch)),
                _ => None,
            }
        })
}

fn is_newer(local: &str, remote: &str) -> bool {
    let local = parse_version(local).unwrap_or_default();
    let remote = parse_version(remote).unwrap_or_default();
    remote > local
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_prefixed_versions() {
        assert_eq!(parse_version("v2.3.1"), Some((2, 3, 1)));
        assert_eq!(parse_version("beta-1.0.0"), Some((1, 0, 0)));
        assert_eq!(parse_version("1.0.11-rc.1"), Some((1, 0, 11)));
        assert_eq!(parse_version("latest"), None);
    }

    #[test]
    fn compares_versions() {
        assert!(is_newer("1.0.11", "v1.0.12"));
        assert!(is_newer("1.0.11", "v1.1.0"));
        assert!(!is_newer("1.0.11", "v1.0.11"));
        assert!(!is_newer("1.0.11", "v1.0.9"));
    }
}
