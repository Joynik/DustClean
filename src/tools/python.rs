use super::{Binary, Operation, Tool, help};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub struct Interpreter {
    pub version: String,
    pub(super) bin: Binary,
}
impl Interpreter {
    pub fn path(&self) -> &Path {
        &self.bin.path
    }
}

impl Tool {
    pub fn interpreter(&self, value: &str) -> Option<&Interpreter> {
        let path = if value.is_empty() {
            self.path()
        } else {
            Path::new(value)
        };
        self.interpreters.iter().find(|i| i.path() == path)
    }
}

pub(super) fn directories() -> Vec<PathBuf> {
    let mut dirs = Binary::directories();
    #[cfg(feature = "driver")]
    if std::env::var_os("DUSTCLEAN_CONFIG_DIR").is_some() {
        return dirs;
    }
    let Some(home) = std::env::home_dir() else {
        return dirs;
    };
    for parent in [
        home.join(".local/share/uv/python"),
        home.join(".local/share/mise/installs/python"),
        home.join(".pyenv/versions"),
        PathBuf::from("/Library/Frameworks/Python.framework/Versions"),
    ] {
        if let Ok(children) = fs::read_dir(parent) {
            let mut bins = children
                .flatten()
                .filter(|entry| {
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    name.starts_with("3.") || name.starts_with("cpython-3.")
                })
                .map(|entry| entry.path().join("bin"))
                .collect::<Vec<_>>();
            bins.sort();
            dirs.extend(bins);
        }
    }
    dirs
}

// Only binaries found in known installation directories may be selected. Never
// open a path from a saved or imported setting as an executable.
pub(super) fn discover(op: &Operation, dirs: Vec<PathBuf>) -> Option<Tool> {
    // Preserve the previous python3 search order, including when its symlink
    // has a more descriptive versioned name in the same directory.
    let mut preferred = None;
    let mut versions: Vec<Interpreter> = vec![];
    for dir in dirs {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut paths = entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name();
                let name = name.to_str()?;
                let valid = name == "python3"
                    || name
                        .strip_prefix("python3.")
                        .is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()));
                valid.then(|| entry.path())
            })
            .collect::<Vec<_>>();
        // Keep the versioned name even when python3 points to the same file.
        paths.sort();
        let mut unique: Vec<Binary> = vec![];
        let mut default = None;
        for path in paths {
            let Ok(bin) = Binary::open(path) else {
                continue;
            };
            if preferred.is_none() && bin.path.ends_with("python3") {
                default = Some(bin.clone());
                preferred = versions.iter().position(|i| i.bin.same_file(&bin));
            }
            if versions.iter().any(|i| i.bin.same_file(&bin)) {
                continue;
            }
            if let Some(old) = unique.iter_mut().find(|old| old.same_file(&bin)) {
                *old = bin;
            } else {
                unique.push(bin)
            }
        }
        for bin in unique {
            let Ok(version) = bin.probe(&["--version"]) else {
                continue;
            };
            if !version.starts_with("Python 3.")
                || version.len() > 64
                || version.contains('\n')
                || bin.probe(&["-m", "pip", "--version"]).is_err()
                || help(&bin, op, &version, &mut super::HelpCache::new()).is_err()
            {
                continue;
            }
            if preferred.is_none() && default.as_ref().is_some_and(|b| b.same_file(&bin)) {
                preferred = Some(versions.len());
            }
            versions.push(Interpreter { version, bin });
        }
    }
    let first = versions.get(preferred.unwrap_or(0))?;
    Some(Tool {
        version: first.version.clone(),
        bin: first.bin.clone(),
        engine: None,
        help: [(op.id, "purge".to_owned())].into(),
        repositories: vec![],
        interpreters: versions,
    })
}
