//! Check GitHub Releases for a newer GainForge build and fetch the installer.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;

const REPO: &str = "VidarBenjaminsen/GainForge";
const USER_AGENT: &str = "GainForge-Updater";

#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    pub installer_url: String,
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    assets: Vec<GithubAsset>,
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Deserialize)]
struct GithubTag {
    name: String,
}

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

pub fn installer_name() -> &'static str {
    if cfg!(windows) {
        "GainForge-Setup-x64.exe"
    } else if cfg!(target_os = "macos") {
        "GainForge-macos-arm64.zip"
    } else {
        "GainForge-linux-x64.tar.gz"
    }
}

pub fn check_latest() -> Result<Release, String> {
    match get_json::<GithubRelease>(&format!(
        "https://api.github.com/repos/{REPO}/releases/latest"
    )) {
        Ok(release) => release_from_github(release),
        Err(err) if err.contains("404") => latest_from_tags(),
        Err(err) => Err(err),
    }
}

pub fn is_newer(remote: &str, local: &str) -> bool {
    match (parse_version(remote), parse_version(local)) {
        (Some(remote), Some(local)) => remote > local,
        _ => false,
    }
}

pub fn download(url: &str, dest: &Path) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    let response = ureq::get(url)
        .set("User-Agent", USER_AGENT)
        .call()
        .map_err(http_error)?;
    let mut reader = response.into_reader();
    let mut file = File::create(dest).map_err(|err| err.to_string())?;
    io::copy(&mut reader, &mut file).map_err(|err| err.to_string())?;
    Ok(())
}

pub fn installer_path(version: &str) -> PathBuf {
    std::env::temp_dir().join(format!("GainForge-Setup-{version}-x64.exe"))
}

pub fn launch_installer(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        std::process::Command::new(path)
            .spawn()
            .map_err(|err| format!("Could not start the update installer: {err}"))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("The update installer is available on Windows.".into())
    }
}

fn latest_from_tags() -> Result<Release, String> {
    let tags: Vec<GithubTag> = get_json(&format!("https://api.github.com/repos/{REPO}/tags"))?;
    let version = tags
        .into_iter()
        .filter_map(|tag| parse_version(&tag.name).map(|parsed| (parsed, tag.name)))
        .max_by_key(|(parsed, _)| *parsed)
        .map(|(_, name)| name.trim_start_matches(['v', 'V']).to_string())
        .ok_or_else(|| "GitHub has no GainForge release yet.".to_string())?;
    Ok(Release {
        installer_url: format!(
            "https://github.com/{REPO}/releases/download/v{version}/{}",
            installer_name()
        ),
        version,
    })
}

fn release_from_github(release: GithubRelease) -> Result<Release, String> {
    let version = release
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
    if parse_version(&version).is_none() {
        return Err(format!("GitHub release {} is not a version tag.", release.tag_name));
    }
    let installer_url = release
        .assets
        .iter()
        .find(|asset| asset.name == installer_name())
        .map(|asset| asset.browser_download_url.clone())
        .unwrap_or_else(|| {
            format!(
                "https://github.com/{REPO}/releases/download/v{version}/{}",
                installer_name()
            )
        });
    Ok(Release {
        version,
        installer_url,
    })
}

fn get_json<T: serde::de::DeserializeOwned>(url: &str) -> Result<T, String> {
    let response = ureq::get(url)
        .set("User-Agent", USER_AGENT)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(http_error)?;
    response.into_json::<T>().map_err(|err| err.to_string())
}

fn http_error(err: ureq::Error) -> String {
    match err {
        ureq::Error::Status(code, _) => format!("GitHub returned {code}."),
        other => format!("Could not reach GitHub: {other}"),
    }
}

fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let text = text.trim().trim_start_matches(['v', 'V']);
    let mut parts = text.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newer_release_compares_semver() {
        assert!(is_newer("v1.7.4", "1.7.3"));
        assert!(is_newer("1.8.0", "1.7.9"));
        assert!(!is_newer("1.7.3", "1.7.3"));
        assert!(!is_newer("1.7.2", "1.7.3"));
        assert!(!is_newer("latest", "1.7.3"));
    }
}
