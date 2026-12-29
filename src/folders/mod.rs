pub(crate) mod inventory;
mod rules;

use anyhow::{Context, Result, ensure};
pub use inventory::{Inventory, Item, inspect, scan};
pub use rules::Rules;
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: u64,
    pub path: PathBuf,
    pub name: String,
    pub directory: bool,
    #[serde(default = "yes")]
    pub selected: bool,
    #[serde(default = "yes")]
    pub hidden: bool,
    #[serde(default)]
    pub keep: Vec<String>,
    #[serde(default)]
    pub only: bool,
    #[serde(default)]
    pub include: Vec<String>,
    pub days: Option<u32>,
    pub group: Option<u64>,
    pub volume: Option<String>,
}

fn yes() -> bool {
    true
}

impl Entry {
    pub fn new(id: u64, path: PathBuf, dir: &Path) -> Result<Self> {
        validate_root(&path, dir)?;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .context("Invalid name")?
            .to_owned();
        let directory = inspect(&path)?.0;
        Ok(Self {
            id,
            path,
            name,
            directory,
            selected: true,
            hidden: true,
            keep: vec![],
            include: vec![],
            only: false,
            days: None,
            group: None,
            volume: None,
        })
    }
}

pub fn key(path: &Path) -> PathBuf {
    path.to_string_lossy()
        .nfc()
        .collect::<String>()
        .to_lowercase()
        .into()
}

pub fn validate_root(path: &Path, dir: &Path) -> Result<()> {
    ensure!(
        path.is_absolute()
            && path.to_str().is_some()
            && !path.components().any(|c| matches!(c, Component::ParentDir)),
        "Use an absolute path without '..'"
    );
    let p = key(path);
    let config = key(dir);
    let home = key(&std::env::home_dir().context("Home directory unavailable")?);
    let protected = [
        "/system",
        "/applications",
        "/bin",
        "/sbin",
        "/usr",
        "/dev",
        "/etc",
        "/private/etc",
        "/private/var/db",
        "/library",
        "/cores",
        "/opt/homebrew",
    ];
    let outside = p.components().count() < 3
        || (p.starts_with("/volumes") || p.starts_with("/users")) && p.components().count() < 4;
    let forbidden = [
        "",
        "library",
        "documents",
        ".config",
        "desktop",
        "downloads",
        "pictures",
        "music",
        "movies",
        "applications",
        ".trash",
    ];
    ensure!(
        !outside
            && !protected
                .iter()
                .any(|root| p.starts_with(root) || Path::new(root).starts_with(&p))
            && !p.components().any(|c| c
                .as_os_str()
                .to_string_lossy()
                .starts_with(".dustclean-stage-"))
            && !forbidden.iter().any(|name| p == home.join(name))
            && !p.starts_with(home.join(".trash"))
            && !config.starts_with(&p)
            && !p.starts_with(&config),
        "Protected location: {}",
        path.display()
    );
    Ok(())
}
