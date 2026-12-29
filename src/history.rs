use crate::storage::{read, write};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{fs, os::unix::fs::DirBuilderExt, path::Path};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Summary {
    pub started: String,
    pub duration_ms: u64,
    pub targets: Vec<String>,
    pub tools: bool,
    pub stopped: bool,
    pub processed: usize,
    pub skipped: usize,
    pub failed: usize,
    pub errors: Vec<String>,
    pub moved: u64,
    pub deleted: u64,
    pub trash_count: usize,
    pub delete_count: usize,
    pub reclaimed: Vec<String>,
}
impl Summary {
    pub fn start(targets: Vec<String>, tools: bool) -> Self {
        let now = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());
        Self {
            targets,
            tools,
            started: now
                .replace_nanosecond(0)
                .unwrap_or(now)
                .format(&Rfc3339)
                .unwrap_or_default(),
            ..Self::default()
        }
    }
    pub fn error(&mut self, msg: String) {
        if self.errors.len() < 100 {
            self.errors.push(msg)
        }
    }
}
pub fn load(dir: &Path) -> Result<Vec<Summary>> {
    let mut rows: Vec<Summary> = read(&dir.join("history.json"))?
        .map(|s| serde_json::from_str(&s))
        .transpose()?
        .unwrap_or_default();
    rows.truncate(10);
    Ok(rows)
}
pub fn record(dir: &Path, summary: Option<&Summary>) -> Result<Vec<Summary>> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    let lock = fs::File::open(dir)?;
    lock.try_lock()?;
    let mut rows = Vec::new();
    if let Some(item) = summary {
        rows = load(dir)?;
        rows.insert(0, item.clone());
        rows.truncate(10);
    }
    write(&dir.join("history.json"), &serde_json::to_string(&rows)?)?;
    Ok(rows)
}
