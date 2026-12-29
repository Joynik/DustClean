mod catalog;
mod docker;
mod gradle;
mod process;
mod python;
use crate::{cleanup::Control, history::Summary};
use Op::*;
use anyhow::{Context, Result, bail, ensure};
pub use catalog::*;
use docker::{Engine, Volume, simple};
use process::Binary;
pub use python::Interpreter;
use std::{
    collections::BTreeMap,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::Instant,
};

#[derive(Clone, Debug)]
pub struct Tool {
    pub version: String,
    bin: Binary,
    engine: Option<Engine>,
    help: BTreeMap<Op, String>,
    pub repositories: Vec<String>,
    pub interpreters: Vec<Interpreter>,
}
impl Tool {
    pub fn gradle_selection(&self) -> Option<&str> {
        self.bin.gradle_selection()
    }
    pub fn gradle_configured(&self, options: &Options) -> bool {
        options.project.is_some() && self.gradle_selection().unwrap_or_default() == options.value
    }
    pub fn ready(&self) -> bool {
        self.bin.path.file_name().is_some_and(|s| s != "docker") || self.engine.is_some()
    }
    pub fn supports(&self, id: Op) -> bool {
        self.help.contains_key(&id)
    }
    pub fn supports_age(&self, id: Op) -> bool {
        self.help.get(&id).is_some_and(|h| match id {
            Bun => h.contains("--max-age"),
            Brew => h.contains("--prune"),
            Mise => true,
            _ => h.contains("--filter"),
        })
    }
    pub fn supports_all(&self, id: Op) -> bool {
        self.help.get(&id).is_some_and(|h| h.contains("--all"))
    }
    pub fn path(&self) -> &Path {
        &self.bin.path
    }
}
pub type Detected = BTreeMap<&'static str, Tool>;
fn version(bin: &Binary, op: Op) -> Result<String> {
    let args: &[&str] = match op {
        Xcode => &["-version"],
        Pip => &["-m", "pip", "--version"],
        GoBuild => &["version"],
        _ => &["--version"],
    };
    let text = bin.probe(args)?;
    Ok(text
        .lines()
        .find(|s| s.contains(|v: char| v.is_ascii_digit()))
        .context("Missing version")?
        .chars()
        .take(100)
        .collect())
}
// Each tool gets its own cache. Several operations can share a help command,
// but each still needs to check its own required flags.
type HelpCache = BTreeMap<&'static [&'static str], Option<String>>;
fn help(bin: &Binary, op: &Operation, version: &str, cache: &mut HelpCache) -> Result<String> {
    let args: &'static [&'static str] = match op.id {
        Builder => &["builder", "prune", "--help"],
        Buildx => &["buildx", "prune", "--help"],
        Images => &["image", "prune", "--help"],
        Containers => &["container", "prune", "--help"],
        Networks => &["network", "prune", "--help"],
        Volumes => &["volume", "rm", "--help"],
        Npm | Npx => &["cache", "--help"],
        Bun | BunAll => &["pm", "--help"],
        CargoCache => {
            ensure!(Binary::find("cargo-cache").is_some(), "Missing cargo-cache");
            &["cache", "--help"]
        }
        Pip => &["-m", "pip", "cache", "--help"],
        GoBuild | GoTest | GoFuzz | GoModules => &["help", "clean"],
        Xcode => &["-help"],
        Brew => &["cleanup", "--help"],
        Poetry => &["cache", "clear", "--help"],
        Dart => &["pub", "cache", "clean", "--help"],
        Pods => &["cache", "clean", "--help"],
        Gradle | Maven | MavenDeps => return Ok(version.into()),
        _ => {
            let mut args = op.args.split_whitespace().collect::<Vec<_>>();
            args.push("--help");
            return bin.probe(&args);
        }
    };
    let text = cache
        .entry(args)
        .or_insert_with(|| bin.probe(args).ok())
        .as_ref()
        .context("Help unavailable")?;
    let required: &[&str] = match op.id {
        Builder | Images | Containers | Networks => &["--force"],
        Buildx => &["--force", "--builder"],
        Npx => &["npx", "rm"],
        Npm | Pods => &["clean"],
        Bun => &["prune", "--max-age"],
        BunAll => &["cache", "rm"],
        CargoCache => &["--autoclean"],
        Pip => &["purge"],
        Dart => &["--force"],
        Poetry => &["--all"],
        Xcode => &["-project", "-workspace", "-scheme"],
        GoBuild | GoTest | GoFuzz | GoModules => {
            &[op.args.split_whitespace().last().unwrap_or_default()]
        }
        _ => &[],
    };
    ensure!(
        required.iter().all(|word| text.contains(word)),
        "Unsupported command"
    );
    Ok(text.clone())
}
/// The first operation defines the executable and version probe for a tool.
pub fn catalog_tools() -> impl Iterator<Item = &'static Operation> {
    let mut seen = std::collections::BTreeSet::new();
    CATALOG.iter().filter(move |op| seen.insert(op.tool))
}

pub fn detect_tool(op: &Operation) -> Option<Tool> {
    if op.id == Pip {
        return python::discover(op, python::directories());
    }
    let (bin, version) = Binary::find(op.program)
        .and_then(|bin| version(&bin, op.id).ok().map(|v| (bin, v)))
        .or_else(|| {
            if op.id != Gradle {
                return None;
            }
            gradle::discover()
        })?;
    let engine = (op.tool == "Docker")
        .then(|| Engine::inspect(&bin).ok())
        .flatten();
    let repositories = if op.id == Poetry {
        bin.probe(&["cache", "list"])
            .unwrap_or_default()
            .lines()
            .filter(|v| simple(v))
            .map(str::to_owned)
            .collect()
    } else {
        vec![]
    };
    let mut capabilities = BTreeMap::new();
    let mut cache = HelpCache::new();
    for item in CATALOG.iter().filter(|item| item.tool == op.tool) {
        if let Ok(text) = help(&bin, item, &version, &mut cache) {
            capabilities.insert(item.id, text);
        }
    }
    Some(Tool {
        bin,
        engine,
        version,
        help: capabilities,
        repositories,
        interpreters: vec![],
    })
}

fn quote(s: &str) -> String {
    if !s.is_empty()
        && s.bytes()
            .all(|v| v.is_ascii_alphanumeric() || b"/_-.:=".contains(&v))
    {
        s.to_owned()
    } else {
        format!("'{}'", s.replace('\'', "'\"'\"'"))
    }
}
#[derive(Clone, Debug)]
pub struct Command {
    pub op: Op,
    pub tool: &'static str,
    bin: Binary,
    args: Vec<String>,
    age: Option<u32>,
    cwd: PathBuf,
    project: Option<PathBuf>,
    identity: Option<(u64, u64)>,
    engine: Option<Engine>,
    builder: Option<(String, String)>,
    volume: Option<Volume>,
    dry: Option<Vec<String>>,
}
impl Command {
    pub fn display(&self) -> String {
        let env = self
            .age
            .map(|d| format!("MISE_CACHE_PRUNE_AGE={d}d "))
            .unwrap_or_default();
        let command = format!(
            "{env}{} {}",
            quote(&self.bin.path.to_string_lossy()),
            self.args
                .iter()
                .map(|s| quote(s))
                .collect::<Vec<_>>()
                .join(" ")
        );
        if self.project.is_some() {
            format!(
                "(cd -- {} && {command})",
                quote(&self.cwd.to_string_lossy())
            )
        } else {
            command
        }
    }
    pub fn cwd(&self) -> &Path {
        &self.cwd
    }
    pub fn volume(&self) -> Option<&str> {
        self.volume.as_ref().map(|v| v.name.as_str())
    }
    fn valid(&self) -> Result<()> {
        if self.op == Gradle {
            self.bin.verify()?;
        }
        if let Some(path) = &self.project {
            ensure!(
                self.identity == Some(project_identity(path)?),
                "Project changed"
            )
        }
        if let Some(engine) = &self.engine {
            engine.validate(&self.bin)?;
            if let Some((name, id)) = &self.builder {
                ensure!(engine.builder(&self.bin, name)? == *id, "Builder changed")
            }
            if let Some(volume) = &self.volume {
                engine.recheck(&self.bin, volume)?
            }
        }
        Ok(())
    }
}
fn project_identity(path: &Path) -> Result<(u64, u64)> {
    ensure!(path.canonicalize()? == path, "Project path changed");
    let m = path.symlink_metadata()?;
    Ok((m.dev(), m.ino()))
}
fn words(s: &str) -> Vec<String> {
    s.split_ascii_whitespace().map(str::to_owned).collect()
}
pub fn compose(tool: &Tool, op: &Operation, o: &Options) -> Result<Command> {
    let id = op.id;
    if id == Gradle {
        ensure!(
            tool.gradle_configured(o),
            "Choose a project for this Gradle distribution"
        );
    }
    let help = tool.help.get(&id).context("Unsupported command")?;
    let mut args = words(op.args);
    let mut dry = None;
    let mut age = None;
    let mut cwd = PathBuf::from("/");
    let mut project = None;
    if op.project(&o.value) {
        let p = o
            .project
            .as_ref()
            .filter(|p| p.is_absolute() && p.parent().is_some())
            .context("Choose a project")?;
        cwd = if id == Xcode {
            p.parent().context("Invalid project")?.to_owned()
        } else {
            p.clone()
        };
        project = Some(p.clone())
    }
    if op.tool == "Docker" {
        let engine = tool.engine.as_ref().context("Unavailable Docker engine")?;
        if o.all {
            ensure!(op.broad() && tool.supports_all(id), "Unsupported scope");
            args.push("-a".into())
        }
        if id == Buildx {
            ensure!(
                simple(&o.value) && o.value != "default",
                "Choose a local builder"
            );
            args.splice(2..2, ["--builder".into(), o.value.clone()]);
        }
        args.splice(0..0, ["--host".into(), engine.host.clone()]);
        dry = Some(vec!["--host".into(), engine.host.clone()]);
        if let Some(dry) = &mut dry {
            if id == Buildx {
                dry.extend(words("buildx du --builder"));
                dry.push(o.value.clone())
            } else {
                dry.extend(words("system df -v"))
            }
        }
    }
    if let Some(days) = o.days {
        ensure!(
            days > 0 && op.age() && tool.supports_age(id),
            "Unsupported age"
        );
        match id {
            Mise => age = Some(days),
            Brew => args.push(format!("--prune={days}")),
            Bun => args.extend(["--max-age".into(), days.to_string()]),
            _ => args.extend([
                "--filter".into(),
                format!("until={}h", u64::from(days) * 24),
            ]),
        }
    }
    match id {
        Cargo => {
            ensure!(help.contains("--manifest-path"), "Missing manifest option");
            args.extend([
                "--manifest-path".into(),
                cwd.join("Cargo.toml").display().to_string(),
            ])
        }
        Xcode => {
            let p = o.project.as_ref().context("Missing Xcode project")?;
            let kind = match p.extension().and_then(|v| v.to_str()) {
                Some("xcworkspace") => "-workspace",
                Some("xcodeproj") => "-project",
                _ => bail!("Invalid Xcode project"),
            };
            ensure!(
                !o.value.trim().is_empty() && !o.value.starts_with('-'),
                "Choose a scheme"
            );
            args = vec![
                kind.into(),
                p.display().to_string(),
                "-scheme".into(),
                o.value.clone(),
                "clean".into(),
            ]
        }
        Pods => {
            if !o.value.is_empty() {
                ensure!(simple(&o.value), "Invalid Pod");
                args.push(o.value.clone())
            }
            ensure!(help.contains("--all"), "Unsupported scope");
            args.push("--all".into())
        }
        Yarn => {
            let classic = tool.version.starts_with("1.");
            match o.value.as_str() {
                "classic" if classic => (),
                "project" if !classic => (),
                "mirror" | "all" if !classic && help.contains(&format!("--{}", o.value)) => {
                    args.push(format!("--{}", o.value))
                }
                _ => bail!("Choose a supported scope"),
            }
        }
        Poetry => {
            ensure!(
                simple(&o.value) && tool.repositories.contains(&o.value),
                "Select repository"
            );
            args.extend([o.value.clone(), "--all".into(), "--no-interaction".into()])
        }
        Npx => dry = Some(words("cache npx ls")),
        Pip => dry = Some(words("-m pip cache info")),
        _ => (),
    }
    if matches!(id, Cargo | Brew | Mise | Bun) && help.contains("--dry-run") {
        let mut preview = args.clone();
        preview.push("--dry-run".into());
        if id == Cargo {
            preview.push("--verbose".into())
        }
        dry = Some(preview)
    }
    Ok(Command {
        op: id,
        tool: op.tool,
        bin: if id == Pip && !o.value.is_empty() {
            tool.interpreter(&o.value)
                .context("Missing Python interpreter")?
                .bin
                .clone()
        } else {
            tool.bin.clone()
        },
        args,
        age,
        cwd,
        project,
        identity: None,
        engine: tool.engine.clone(),
        builder: None,
        volume: None,
        dry,
    })
}

#[derive(Default)]
pub struct Review {
    pub commands: Vec<Command>,
    pub inspection: String,
    pub volumes: bool,
}
pub fn prepare(commands: Vec<Command>, preview: bool) -> Result<Review> {
    let mut review = Review::default();
    for mut cmd in commands {
        // Retried commands retain the reviewed identities. Never enumerate new targets.
        if cmd.volume.is_some() || cmd.identity.is_some() || cmd.builder.is_some() {
            review.volumes |= cmd.volume.is_some();
            review.commands.push(cmd);
            continue;
        }
        if let Some(path) = &cmd.project {
            ensure!(path.is_dir(), "Missing project");
            cmd.identity = Some(project_identity(path)?);
            if cmd.op == Cargo {
                ensure!(path.join("Cargo.toml").is_file(), "No Cargo.toml")
            }
        }
        if let Some(engine) = &cmd.engine {
            engine.validate(&cmd.bin)?;
            if cmd.op == Buildx {
                let name = cmd
                    .args
                    .windows(2)
                    .find(|a| a[0] == "--builder")
                    .context("Missing builder")?[1]
                    .clone();
                let id = engine.builder(&cmd.bin, &name)?;
                cmd.builder = Some((name, id))
            }
            if cmd.op == Volumes {
                review.volumes = true;
                for volume in engine.volumes(&cmd.bin)? {
                    let mut single = cmd.clone();
                    single.args.push(volume.name.clone());
                    single.volume = Some(volume);
                    review.commands.push(single)
                }
                continue;
            }
        }
        if preview && let Some(args) = &cmd.dry {
            cmd.valid()?;
            let text = cmd
                .bin
                .read(args, &cmd.cwd, cmd.age, 60)
                .unwrap_or_else(|e| format!("{e}"));
            review
                .inspection
                .push_str(&format!("{}\n{}\n", cmd.tool, text));
        }
        review.commands.push(cmd);
    }
    Ok(review)
}
// Keep only an amount and unit in history. Tool output belongs to the results view.
fn docker_size(line: &str) -> Option<String> {
    let size = line
        .strip_prefix("Total reclaimed space:")
        .or_else(|| line.strip_prefix("Total:"))?
        .trim();
    let (number, unit) = size.split_at(size.find(|c: char| c.is_ascii_alphabetic())?);
    let number = number.trim_end();
    let value = number.parse::<f64>().ok()?;
    (value.is_finite()
        && value >= 0.
        && matches!(
            unit,
            "B" | "kB" | "KB" | "MB" | "GB" | "TB" | "PB" | "KiB" | "MiB" | "GiB" | "TiB" | "PiB"
        ))
    .then(|| format!("{value}{unit}"))
}

pub fn execute_checked(
    commands: Vec<Command>,
    control: &Control,
    current: impl Fn() -> bool,
) -> (Summary, Vec<Command>, String) {
    let mut summary = Summary::start(
        commands
            .iter()
            .map(|c| {
                format!(
                    "{} {}",
                    c.tool,
                    CATALOG
                        .iter()
                        .find(|op| op.id == c.op)
                        .map_or("", |op| op.args)
                )
            })
            .collect(),
        true,
    );
    let start = Instant::now();
    let mut output = String::new();
    let mut retry = vec![];
    for cmd in commands {
        if control.stopped() {
            summary.stopped = true;
            break;
        }
        control.start(&cmd.display());
        if let Err(e) = cmd.valid().and_then(|_| {
            ensure!(current(), "Settings changed on disk. Reopen DustClean.");
            Ok(())
        }) {
            summary.skipped += 1;
            summary.error(format!("{} — {e}", cmd.tool));
        } else if control.stopped() {
            summary.stopped = true;
            break;
        } else {
            let (ok, text) = cmd
                .bin
                .execute(&cmd.args, &cmd.cwd, cmd.age, 1800)
                .unwrap_or_else(|e| (false, e.to_string()));
            output.push_str(&format!("{}\n{text}\n", cmd.display()));
            if ok {
                if cmd.tool == "Docker"
                    && let Some(size) = text.lines().rev().find_map(docker_size)
                {
                    summary.reclaimed.push(size)
                }
            } else {
                summary.failed += 1;
                summary.error(format!("{} · {:?}", cmd.tool, cmd.op));
                retry.push(cmd)
            }
        }
        control.advance();
        summary.processed += 1;
    }
    summary.duration_ms = start.elapsed().as_millis() as u64;
    (summary, retry, output)
}

#[cfg(test)]
mod tests;
