use super::Binary;
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(super) fn discover() -> Option<(Binary, String)> {
    #[cfg(feature = "driver")]
    if let Some(profile) = std::env::var_os("DUSTCLEAN_CONFIG_DIR") {
        return cached(&PathBuf::from(profile).join(".gradle/wrapper/dists"));
    }
    let home = std::env::var_os("GRADLE_USER_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::home_dir().map(|p| p.join(".gradle")))?;
    cached(&home.join("wrapper/dists"))
}

fn directories(path: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
}

fn regular(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.is_file())
        && path.canonicalize().is_ok_and(|p| p == path)
}

// A project can populate this cache. Never probe its scripts during discovery.
pub(super) fn cached(root: &Path) -> Option<(Binary, String)> {
    let mut candidates = vec![];
    for dist in directories(root) {
        let Some(name) = dist.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let Some(version) = name
            .strip_prefix("gradle-")
            .and_then(|s| s.strip_suffix("-bin").or_else(|| s.strip_suffix("-all")))
        else {
            continue;
        };
        let Ok(parts) = version
            .split('.')
            .map(str::parse::<u32>)
            .collect::<Result<Vec<_>, _>>()
        else {
            continue;
        };
        if !(2..=3).contains(&parts.len()) {
            continue;
        }
        for hash in directories(&dist) {
            let install = hash.join(format!("gradle-{version}"));
            let path = install.join("bin/gradle");
            let jar = install.join(format!("lib/gradle-launcher-{version}.jar"));
            if regular(&hash.join(format!("{name}.zip.ok"))) && regular(&jar) && regular(&path) {
                candidates.push((
                    parts.clone(),
                    path,
                    jar,
                    format!("Gradle {version} · Wrapper"),
                ));
            }
        }
    }
    candidates.sort_unstable();
    candidates
        .into_iter()
        .rev()
        .find_map(|(_, path, jar, label)| {
            Binary::open(path)
                .and_then(|bin| bin.with_launcher(jar))
                .ok()
                .map(|bin| (bin, label))
        })
}
