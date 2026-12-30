use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

use crate::folders::{Entry, Rules, inspect, key, validate_root};

#[derive(Clone, Copy, Default, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Default, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    En,
    Ru,
    Uk,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub version: u32,
    pub tools: crate::tools::Settings,
    pub appearance: Appearance,
    pub language: Language,
    pub exclusions: Vec<String>,
    pub entries: Vec<Entry>,
    pub groups: Vec<Group>,
    pub window: Option<[i32; 4]>,
    pub sidebar: u16,
    pub permanent: bool,
    pub preview: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub consent: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub collapsed: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: 1,
            tools: Default::default(),
            appearance: Appearance::System,
            language: Language::En,
            exclusions: vec![],
            entries: vec![],
            groups: vec![],
            window: None,
            sidebar: 190,
            permanent: false,
            preview: true,
            consent: false,
        }
    }
}

impl Config {
    pub fn insert_entry(&mut self, e: Entry) -> Result<()> {
        self.insert_entries(vec![e])
    }

    pub fn insert_entries(&mut self, entries: Vec<Entry>) -> Result<()> {
        // Check root identities once per batch without walking their contents.
        let mut seen = std::collections::HashMap::new();
        for old in &self.entries {
            if let Ok((_, identity)) = inspect(&old.path) {
                seen.entry(identity).or_insert(&old.name);
            }
        }
        for e in &entries {
            if let Some(other) = seen.insert(inspect(&e.path)?.1, &e.name) {
                anyhow::bail!("Duplicate of {other}");
            }
        }
        self.entries.extend(entries);
        Ok(())
    }

    pub fn validate(&self, dir: &Path) -> Result<()> {
        ensure!(self.version == 1, "Unsupported configuration version");
        Rules::parse(&self.exclusions)?;
        self.tools.validate()?;
        let mut groups = std::collections::HashSet::new();
        for group in &self.groups {
            ensure!(
                group.id > 0 && !group.name.trim().is_empty() && groups.insert(group.id),
                "Invalid group"
            );
        }
        let mut paths: Vec<(PathBuf, &Entry)> = vec![];
        for e in &self.entries {
            validate_root(&e.path, dir)?;
            ensure!(e.group.is_none_or(|g| groups.contains(&g)), "Invalid group");
            ensure!(e.id > 0 && !e.name.trim().is_empty(), "Invalid entry");
            ensure!(e.days.is_none_or(|d| d > 0), "Age must be positive");
            Rules::parse(&e.keep)?;
            Rules::parse(&e.include)?;
            let path = key(&e.path);
            for (old, other) in &paths {
                ensure!(other.id != e.id, "Duplicate entry ID");
                ensure!(
                    !old.starts_with(&path) && !path.starts_with(old),
                    "Path overlaps {}",
                    other.name
                );
            }
            paths.push((path, e));
        }
        Ok(())
    }
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Revision(Option<(u64, u64, i64, i64)>);
impl Revision {
    pub fn read(dir: &Path) -> Result<Self> {
        use std::os::unix::fs::MetadataExt;
        match fs::symlink_metadata(dir.join("config.toml")) {
            Ok(m) => {
                ensure!(m.is_file(), "Invalid config file");
                Ok(Self(Some((m.dev(), m.ino(), m.ctime(), m.ctime_nsec()))))
            }
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(Self(None)),
            Err(err) => Err(err.into()),
        }
    }
    pub fn current(&self, dir: &Path) -> bool {
        Self::read(dir).is_ok_and(|r| r == *self)
    }
}

#[derive(Clone, PartialEq)]
pub struct Store {
    pub dir: PathBuf,
    previous: Option<String>,
}

pub(crate) fn read(path: &Path) -> Result<Option<String>> {
    match fs::symlink_metadata(path) {
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err.into()),
        Ok(m) => {
            ensure!(m.is_file(), "Expected a regular file at {}", path.display());
            Ok(Some(fs::read_to_string(path)?))
        }
    }
}

fn stage(path: &Path, text: &str) -> Result<NamedTempFile> {
    let mut tmp = NamedTempFile::new_in(path.parent().context("Missing parent")?)?;
    tmp.write_all(text.as_bytes())?;
    tmp.as_file().sync_all()?;
    Ok(tmp)
}

pub(crate) fn write(path: &Path, text: &str) -> Result<()> {
    stage(path, text)?.persist(path)?;
    Ok(())
}

/// The worker can flush both files without changing the live configuration.
pub struct PreparedSave {
    base: Store,
    raw: String,
    config: Option<NamedTempFile>,
    backup: Option<NamedTempFile>,
}

impl Store {
    pub fn location() -> Result<PathBuf> {
        #[cfg(feature = "driver")]
        if let Some(dir) = std::env::var_os("DUSTCLEAN_CONFIG_DIR") {
            return Ok(dir.into());
        }
        Ok(std::env::home_dir()
            .context("Home directory unavailable")?
            .join(".config/dustclean"))
    }

    pub fn geometry(dir: &Path) -> Option<[i32; 4]> {
        let raw = read(&dir.join("config.toml")).ok()??;
        toml::from_str::<Config>(&raw).ok()?.window
    }
    pub fn open(dir: PathBuf) -> Result<(Self, Config)> {
        let previous = read(&dir.join("config.toml"))?;
        let data = if let Some(raw) = &previous {
            Self::parse(&dir, raw)?
        } else {
            Config::default()
        };
        Ok((Self { dir, previous }, data))
    }

    pub fn revision(&self) -> Result<Revision> {
        let stamp = Revision::read(&self.dir)?;
        self.unchanged()?;
        ensure!(
            stamp.current(&self.dir),
            "Settings changed on disk. Reopen DustClean."
        );
        Ok(stamp)
    }
    pub fn unchanged(&self) -> Result<()> {
        ensure!(
            read(&self.dir.join("config.toml"))? == self.previous,
            "Settings changed on disk. Reopen DustClean."
        );
        Ok(())
    }
    pub fn import(dir: &Path, path: &Path) -> Result<Config> {
        let mut data = Self::parse(dir, &read(path)?.context("File unavailable")?)?;
        data.consent = false;
        for o in data.tools.options.values_mut() {
            o.project = None;
        }
        Ok(data)
    }
    pub fn export(&self, data: &Config, path: &Path) -> Result<()> {
        ensure!(!key(path).starts_with(key(&self.dir)), "Protected location");
        let mut copy = data.clone();
        copy.consent = false;
        write(path, &toml::to_string_pretty(&copy)?)
    }
    pub fn has_backup(dir: &Path) -> bool {
        Self::import(dir, &dir.join("config.toml.bak")).is_ok()
    }
    fn parse(dir: &Path, raw: &str) -> Result<Config> {
        ensure!(!raw.trim().is_empty(), "Empty configuration");
        let data: Config = toml::from_str(raw).context("Cannot parse config.toml")?;
        data.validate(dir)?;
        let mut identities = std::collections::HashMap::new();
        for entry in &data.entries {
            match inspect(&entry.path) {
                Ok((_, key)) => {
                    if let Some(name) = identities.insert(key, &entry.name) {
                        anyhow::bail!("{} duplicates {name}", entry.name);
                    }
                }
                Err(err)
                    if matches!(
                        err.downcast_ref::<rustix::io::Errno>().copied(),
                        Some(
                            rustix::io::Errno::NOENT
                                | rustix::io::Errno::ACCESS
                                | rustix::io::Errno::PERM
                        )
                    ) => {}
                Err(err) => return Err(err.context(entry.path.display().to_string())),
            }
        }
        Ok(data)
    }

    pub fn recover(dir: PathBuf) -> Result<(Self, Config)> {
        let raw = read(&dir.join("config.toml.bak"))?.context("No backup found")?;
        let data = Self::parse(&dir, &raw)?;
        Self::repair(dir, data)
    }

    pub fn repair(dir: PathBuf, mut data: Config) -> Result<(Self, Config)> {
        data.validate(&dir)?;
        data.consent = false;
        for o in data.tools.options.values_mut() {
            o.project = None;
        }
        let raw = toml::to_string_pretty(&data)?;
        let path = dir.join("config.toml");
        let lock = fs::File::open(&dir)?;
        lock.try_lock()?;
        ensure!(
            fs::symlink_metadata(&path)?.is_file(),
            "Invalid config file"
        );
        let bad = fs::read(&path)?;
        ensure!(
            !std::str::from_utf8(&bad).is_ok_and(|text| Self::parse(&dir, text).is_ok()),
            "Configuration is valid. Reopen DustClean."
        );
        let mut copy = tempfile::Builder::new()
            .prefix("config.damaged-")
            .tempfile_in(&dir)?;
        copy.write_all(&bad)?;
        copy.as_file().sync_all()?;
        copy.keep()?;
        write(&path, &raw)?;
        Ok((
            Self {
                dir,
                previous: Some(raw),
            },
            data,
        ))
    }

    pub fn save(&mut self, data: &Config) -> Result<()> {
        self.commit(self.prepare_save(data)?)
    }

    pub fn prepare_save(&self, data: &Config) -> Result<PreparedSave> {
        use std::os::unix::fs::DirBuilderExt;
        data.validate(&self.dir)?;
        let raw = toml::to_string_pretty(data)?;
        fs::DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(&self.dir)?;
        let path = self.dir.join("config.toml");
        let changed = self.previous.as_ref() != Some(&raw);
        let config = changed.then(|| stage(&path, &raw)).transpose()?;
        let backup = self
            .previous
            .as_ref()
            .filter(|_| changed)
            .map(|old| stage(&path, old))
            .transpose()?;
        Ok(PreparedSave {
            base: self.clone(),
            raw,
            config,
            backup,
        })
    }

    pub fn commit(&mut self, save: PreparedSave) -> Result<()> {
        let lock = fs::File::open(&self.dir)?;
        lock.try_lock()?;
        ensure!(*self == save.base, "Settings changed while saving");
        self.unchanged()?;
        if let Some(backup) = save.backup {
            backup.persist(self.dir.join("config.toml.bak"))?;
        }
        if let Some(config) = save.config {
            config.persist(self.dir.join("config.toml"))?;
            self.previous = Some(save.raw);
        }
        Ok(())
    }
}
