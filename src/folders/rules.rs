use anyhow::{Result, ensure};
use globset::{GlobBuilder, GlobMatcher};
use std::path::Path;
use unicode_normalization::UnicodeNormalization;

struct Rule {
    matcher: GlobMatcher,
    directory: bool,
    scoped: bool,
}
pub struct Rules(Vec<Rule>);

impl Rules {
    pub fn parse(patterns: &[String]) -> Result<Self> {
        let mut rules = vec![];
        for raw in patterns {
            let directory = raw.ends_with('/');
            let s = raw.strip_suffix('/').unwrap_or(raw);
            let scoped = s.contains('/');
            let s = s.strip_prefix("./").unwrap_or(s);
            ensure!(
                !s.split('/').any(|c| matches!(c, "" | "." | "..")),
                "Invalid rule: {raw}"
            );
            let matcher = GlobBuilder::new(&s.nfc().collect::<String>())
                .literal_separator(true)
                .backslash_escape(!raw.starts_with("./"))
                .build()?
                .compile_matcher();
            rules.push(Rule {
                matcher,
                directory,
                scoped,
            });
        }
        Ok(Self(rules))
    }

    pub fn matches(&self, path: &Path, dir: bool) -> bool {
        if self.0.is_empty() {
            return false;
        }
        let normalized = path.to_string_lossy().nfc().collect::<String>();
        let name = normalized.rsplit('/').next().unwrap_or_default();
        self.0.iter().any(|rule| {
            (!rule.directory || dir)
                && rule
                    .matcher
                    .is_match(if rule.scoped { &normalized } else { name })
        })
    }
}
