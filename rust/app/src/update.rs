//! Updates the exe from the site: `latest.json` names the newest build, where to get it (a
//! GitHub Release of the project, or a file beside `latest.json`), its size, SHA-256
//! and an Ed25519 signature made by `rust/tools/release.mjs` with a key that never leaves the
//! release machine. A newer build is downloaded, checked against all three, and put in place of
//! the running exe (Windows lets a running exe be renamed, not overwritten). It runs from the
//! next start; the tray offers a restart.
//!
//! `POEPRICECHECK_UPDATE=off` turns it off; `POEPRICECHECK_UPDATE_URL` points it at another
//! `latest.json`. Debug builds only check when that is set.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tao::event_loop::EventLoopProxy;

use crate::bus::Bus;
use crate::core::UiCmd;

/// This exe's build number (`rust/app/BUILD`, raised by the release script).
pub const BUILD: &str = env!("EXILUATOR_BUILD");

/// The public half of the release key, hex (`rust/app/update-key.pub`). Empty: no updates.
const PUBLIC_KEY: &str = include_str!("../update-key.pub");

const DEFAULT_URL: &str = "https://poe.dagthom.as/update/latest.json";

/// The only other place an update may come from: the project's GitHub Releases.
const RELEASES: &str = "https://github.com/dagthomas/exiluator/releases/download/";

#[derive(Debug, Deserialize)]
struct Latest {
    build: u32,
    /// A file beside latest.json.
    #[serde(default)]
    file: String,
    /// Or a GitHub Release asset of the project.
    #[serde(default)]
    url: Option<String>,
    size: u64,
    sha256: String,
    signature: String,
    #[serde(default)]
    notes: String,
}

/// What the release script signs: the build and the file's hash, nothing that can be swapped.
pub fn signed_message(build: u32, sha256: &str) -> String {
    format!("exiluator-update\n{build}\n{sha256}")
}

fn this_build() -> u32 {
    BUILD.trim().parse().unwrap_or(0)
}

/// Whether this copy was installed from the Microsoft Store (an MSIX package). The Store updates
/// those, and their folder under `WindowsApps` is read-only.
pub fn from_store() -> bool {
    std::env::current_exe().is_ok_and(|exe| {
        exe.components()
            .any(|c| c.as_os_str().eq_ignore_ascii_case("WindowsApps"))
    })
}

fn check_url() -> Option<String> {
    if std::env::var("POEPRICECHECK_UPDATE").is_ok_and(|v| v == "off") || from_store() {
        return None;
    }
    match std::env::var("POEPRICECHECK_UPDATE_URL") {
        Ok(url) => Some(url),
        Err(_) if cfg!(debug_assertions) => None,
        Err(_) => Some(DEFAULT_URL.to_owned()),
    }
}

fn key() -> Option<VerifyingKey> {
    let bytes: [u8; 32] = hex::decode(PUBLIC_KEY.trim()).ok()?.try_into().ok()?;
    VerifyingKey::from_bytes(&bytes).ok()
}

/// Whether `bytes` are the build `latest` describes, signed with the release key.
fn verify(latest: &Latest, bytes: &[u8], key: &VerifyingKey) -> Result<()> {
    if bytes.len() as u64 != latest.size {
        bail!("size {} instead of {}", bytes.len(), latest.size);
    }
    let sha = hex::encode(Sha256::digest(bytes));
    if !sha.eq_ignore_ascii_case(&latest.sha256) {
        bail!("SHA-256 does not match");
    }
    let signature: [u8; 64] = hex::decode(&latest.signature).ok().and_then(|s| s.try_into().ok()).context("bad signature")?;
    key.verify(signed_message(latest.build, &sha).as_bytes(), &Signature::from_bytes(&signature))
        .context("the signature is not the release key's")
}

/// Where the build comes from: a GitHub Release of the project, or a file beside latest.json
/// (by name only: no other folder, no other site).
fn download_url(latest: &Latest, url: &str) -> Result<String> {
    if let Some(release) = &latest.url {
        if !release.starts_with(RELEASES) || release.contains("..") {
            bail!("an update from somewhere else: {release}");
        }
        return Ok(release.clone());
    }
    if latest.file.is_empty() || latest.file.contains(['/', '\\']) || latest.file.contains("..") {
        bail!("bad file name {:?}", latest.file);
    }
    Ok(format!("{}/{}", url.rsplit_once('/').map_or(url, |(dir, _)| dir), latest.file))
}

fn old_path(exe: &Path) -> PathBuf {
    exe.with_extension("exe.old")
}

/// Removes the exe an earlier update replaced, once it no longer runs.
pub fn clean_up() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(old_path(&exe));
    }
}

/// Puts `bytes` in place of the running exe.
fn install(bytes: &[u8]) -> Result<()> {
    let exe = std::env::current_exe()?;
    let new = exe.with_extension("exe.new");
    let old = old_path(&exe);
    std::fs::write(&new, bytes).context("cannot write the new exe beside the old one")?;
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).context("cannot move the running exe aside")?;
    if let Err(error) = std::fs::rename(&new, &exe) {
        // Put the old one back rather than leave no exe.
        let _ = std::fs::rename(&old, &exe);
        return Err(error).context("cannot put the new exe in place");
    }
    Ok(())
}

async fn check(http: &reqwest::Client, url: &str, key: &VerifyingKey, bus: &Bus) -> Result<Option<u32>> {
    let body = http.get(url).timeout(Duration::from_secs(20)).send().await?.error_for_status()?.bytes().await?;
    let latest: Latest = serde_json::from_slice(&body).context("latest.json is not readable")?;
    if latest.build <= this_build() {
        return Ok(None);
    }
    let file_url = download_url(&latest, url)?;
    bus.log(&format!("info [Update] build {} found ({}), downloading", latest.build, latest.notes));
    let bytes = http.get(&file_url).timeout(Duration::from_secs(600)).send().await?.error_for_status()?.bytes().await?;
    verify(&latest, &bytes, key)?;
    install(&bytes)?;
    bus.log(&format!("info [Update] build {} installed: it runs from the next start", latest.build));
    Ok(Some(latest.build))
}

/// Checks a little after the start, then every six hours, until an update is installed.
pub fn spawn(runtime: &tokio::runtime::Runtime, http: reqwest::Client, bus: Arc<Bus>, proxy: EventLoopProxy<UiCmd>) {
    let Some(url) = check_url() else { return };
    let Some(key) = key() else {
        bus.log("info [Update] no release key in this build: updates are off");
        return;
    };
    runtime.spawn(async move {
        tokio::time::sleep(Duration::from_secs(20)).await;
        loop {
            match check(&http, &url, &key, &bus).await {
                Ok(Some(build)) => {
                    let _ = proxy.send_event(UiCmd::UpdateReady(build));
                    return;
                }
                Ok(None) => {}
                Err(error) => bus.log(&format!("warn [Update] {error:#}")),
            }
            tokio::time::sleep(Duration::from_secs(6 * 3600)).await;
        }
    });
}

/// Started as `--wait-for=<pid>` by the restart after an update: waits for the old process to
/// end so this one can take the single-instance lock.
pub fn wait_for(pid: u32) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
    // SAFETY: the handle is checked, waited on with a timeout and closed.
    unsafe {
        if let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(handle, 15_000);
            let _ = CloseHandle(handle);
        }
    }
}

/// Starts the (new) exe, which waits for this one to end.
pub fn restart() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).arg(format!("--wait-for={}", std::process::id())).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    #[test]
    fn takes_only_what_the_key_signed() {
        let signing = SigningKey::from_bytes(&[7; 32]);
        let key = signing.verifying_key();
        let bytes = b"new exe".to_vec();
        let sha = hex::encode(Sha256::digest(&bytes));
        let signature = hex::encode(signing.sign(signed_message(5, &sha).as_bytes()).to_bytes());
        let latest = Latest { build: 5, file: "x.exe".into(), url: None, size: 7, sha256: sha.clone(), signature, notes: String::new() };
        assert!(verify(&latest, &bytes, &key).is_ok());
        assert!(verify(&latest, b"bad exe", &key).is_err());
        // The same signature claimed for another build.
        assert!(verify(&Latest { build: 6, ..latest }, &bytes, &key).is_err());
    }

    #[test]
    fn downloads_only_from_beside_it_or_the_releases() {
        let at = |file: &str, url: Option<&str>| {
            let latest = Latest { build: 1, file: file.into(), url: url.map(Into::into), size: 0, sha256: String::new(), signature: String::new(), notes: String::new() };
            download_url(&latest, "https://poe.dagthom.as/update/latest.json")
        };
        assert_eq!(at("x.exe", None).unwrap(), "https://poe.dagthom.as/update/x.exe");
        assert!(at("../x.exe", None).is_err());
        let release = "https://github.com/dagthomas/exiluator/releases/download/build-3/exiluator.exe";
        assert_eq!(at("", Some(release)).unwrap(), release);
        assert!(at("", Some("https://evil.example/x.exe")).is_err());
    }
}
