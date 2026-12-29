use crate::storage::Language;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    Builder,
    Buildx,
    Images,
    Containers,
    Networks,
    Volumes,
    Npm,
    Npx,
    UvPrune,
    UvClean,
    SwiftCache,
    Swift,
    Xcode,
    Flutter,
    Dart,
    Gradle,
    Cargo,
    CargoCache,
    Brew,
    Bun,
    BunAll,
    Pnpm,
    Yarn,
    Pip,
    GoBuild,
    GoTest,
    GoFuzz,
    GoModules,
    Pods,
    Maven,
    MavenDeps,
    Mise,
    MiseAll,
    Poetry,
}
use Op::*;
#[derive(Debug)]
pub struct Operation {
    pub id: Op,
    pub tool: &'static str,
    pub program: &'static str,
    pub args: &'static str,
    impact: [&'static str; 3],
}
pub const CATALOG: &[Operation] = &[
    Operation {
        id: Builder,
        tool: "Docker",
        program: "docker",
        args: "builder prune -f",
        impact: [
            "Unused build cache",
            "Неиспользуемый кэш сборки",
            "Невикористаний кеш збірки",
        ],
    },
    Operation {
        id: Buildx,
        tool: "Docker",
        program: "docker",
        args: "buildx prune -f",
        impact: [
            "Cache of a local builder",
            "Кэш локального сборщика",
            "Кеш локального збирача",
        ],
    },
    Operation {
        id: Images,
        tool: "Docker",
        program: "docker",
        args: "image prune -f",
        impact: ["Dangling images", "Образы без тегов", "Образи без тегів"],
    },
    Operation {
        id: Containers,
        tool: "Docker",
        program: "docker",
        args: "container prune -f",
        impact: [
            "Stopped containers and writable layers",
            "Остановленные контейнеры и их данные",
            "Зупинені контейнери та їхні дані",
        ],
    },
    Operation {
        id: Networks,
        tool: "Docker",
        program: "docker",
        args: "network prune -f",
        impact: [
            "Unused networks",
            "Неиспользуемые сети",
            "Невикористані мережі",
        ],
    },
    Operation {
        id: Volumes,
        tool: "Docker",
        program: "docker",
        args: "volume rm",
        impact: [
            "Selected unused local volumes",
            "Выбранные свободные локальные тома",
            "Вибрані вільні локальні томи",
        ],
    },
    Operation {
        id: Npm,
        tool: "npm",
        program: "npm",
        args: "cache clean --force",
        impact: ["Package cache", "Кэш пакетов", "Кеш пакетів"],
    },
    Operation {
        id: Npx,
        tool: "npm",
        program: "npm",
        args: "cache npx rm --force",
        impact: ["Entire npx cache", "Весь кэш npx", "Весь кеш npx"],
    },
    Operation {
        id: UvPrune,
        tool: "uv",
        program: "uv",
        args: "cache prune",
        impact: [
            "Unused data, including shared environments",
            "Неиспользуемые данные, включая общие окружения",
            "Невикористані дані, включно зі спільними середовищами",
        ],
    },
    Operation {
        id: UvClean,
        tool: "uv",
        program: "uv",
        args: "cache clean",
        impact: ["Entire uv cache", "Весь кэш uv", "Весь кеш uv"],
    },
    Operation {
        id: SwiftCache,
        tool: "SwiftPM",
        program: "swift",
        args: "package purge-cache",
        impact: [
            "Global repository cache",
            "Общий кэш репозиториев",
            "Спільний кеш репозиторіїв",
        ],
    },
    Operation {
        id: Swift,
        tool: "SwiftPM",
        program: "swift",
        args: "package clean",
        impact: [
            "Project build artifacts",
            "Результаты сборки проекта",
            "Результати збірки проєкту",
        ],
    },
    Operation {
        id: Xcode,
        tool: "Xcode",
        program: "xcodebuild",
        args: "clean",
        impact: [
            "Build products for a scheme",
            "Результаты сборки схемы",
            "Результати збірки схеми",
        ],
    },
    Operation {
        id: Flutter,
        tool: "Flutter",
        program: "flutter",
        args: "clean",
        impact: [
            "Build output and .dart_tool",
            "Сборка и .dart_tool",
            "Збірка та .dart_tool",
        ],
    },
    Operation {
        id: Dart,
        tool: "Dart",
        program: "dart",
        args: "pub cache clean --force",
        impact: ["Shared Pub cache", "Общий кэш Pub", "Спільний кеш Pub"],
    },
    Operation {
        id: Gradle,
        tool: "Gradle",
        program: "gradle",
        args: "clean",
        impact: [
            "Project clean task",
            "Задача clean проекта",
            "Завдання clean проєкту",
        ],
    },
    Operation {
        id: Cargo,
        tool: "Cargo",
        program: "cargo",
        args: "clean",
        impact: [
            "Project target directory",
            "Результаты сборки Cargo",
            "Результати збірки Cargo",
        ],
    },
    Operation {
        id: CargoCache,
        tool: "Cargo",
        program: "cargo",
        args: "cache --autoclean",
        impact: [
            "Unused Cargo cache",
            "Неиспользуемый кэш Cargo",
            "Невикористаний кеш Cargo",
        ],
    },
    Operation {
        id: Brew,
        tool: "Homebrew",
        program: "brew",
        args: "cleanup",
        impact: [
            "Old versions, stale locks and downloads",
            "Старые версии, блокировки и загрузки",
            "Старі версії, блокування та завантаження",
        ],
    },
    Operation {
        id: Bun,
        tool: "Bun",
        program: "bun",
        args: "pm cache prune",
        impact: [
            "Old cached packages",
            "Старые пакеты в кэше",
            "Старі пакети в кеші",
        ],
    },
    Operation {
        id: BunAll,
        tool: "Bun",
        program: "bun",
        args: "pm cache rm",
        impact: [
            "Entire store, may break global links",
            "Всё хранилище, могут сломаться ссылки",
            "Усе сховище, посилання можуть перестати працювати",
        ],
    },
    Operation {
        id: Pnpm,
        tool: "pnpm",
        program: "pnpm",
        args: "store prune",
        impact: [
            "Unreferenced packages",
            "Пакеты без ссылок",
            "Пакети без посилань",
        ],
    },
    Operation {
        id: Yarn,
        tool: "Yarn",
        program: "yarn",
        args: "cache clean",
        impact: [
            "Selected cache scope",
            "Выбранная область кэша",
            "Вибрана область кешу",
        ],
    },
    Operation {
        id: Pip,
        tool: "pip",
        program: "python3",
        args: "-m pip cache purge",
        impact: [
            "Interpreter package cache",
            "Кэш пакетов интерпретатора",
            "Кеш пакетів інтерпретатора",
        ],
    },
    Operation {
        id: GoBuild,
        tool: "Go",
        program: "go",
        args: "clean -cache",
        impact: ["Build cache", "Кэш сборки", "Кеш збірки"],
    },
    Operation {
        id: GoTest,
        tool: "Go",
        program: "go",
        args: "clean -testcache",
        impact: ["Test results", "Результаты тестов", "Результати тестів"],
    },
    Operation {
        id: GoFuzz,
        tool: "Go",
        program: "go",
        args: "clean -fuzzcache",
        impact: ["Fuzz testing cache", "Кэш фаззинга", "Кеш фазингу"],
    },
    Operation {
        id: GoModules,
        tool: "Go",
        program: "go",
        args: "clean -modcache",
        impact: [
            "Downloaded module sources",
            "Исходники загруженных модулей",
            "Код завантажених модулів",
        ],
    },
    Operation {
        id: Pods,
        tool: "CocoaPods",
        program: "pod",
        args: "cache clean",
        impact: ["Cached pods", "Кэш библиотек", "Кеш бібліотек"],
    },
    Operation {
        id: Maven,
        tool: "Maven",
        program: "mvn",
        args: "clean",
        impact: ["Project output", "Результаты сборки", "Результати збірки"],
    },
    Operation {
        id: MavenDeps,
        tool: "Maven",
        program: "mvn",
        args: "dependency:purge-local-repository -DreResolve=false",
        impact: [
            "Local project dependencies",
            "Локальные зависимости проекта",
            "Локальні залежності проєкту",
        ],
    },
    Operation {
        id: Mise,
        tool: "mise",
        program: "mise",
        args: "cache prune",
        impact: [
            "Cache by last access",
            "Кэш по дате обращения",
            "Кеш за часом доступу",
        ],
    },
    Operation {
        id: MiseAll,
        tool: "mise",
        program: "mise",
        args: "cache clear",
        impact: [
            "All cached data, keeps tool versions",
            "Весь кэш без удаления версий",
            "Увесь кеш зі збереженням версій",
        ],
    },
    Operation {
        id: Poetry,
        tool: "Poetry",
        program: "poetry",
        args: "cache clear",
        impact: [
            "Cache of a listed repository",
            "Кэш выбранного репозитория",
            "Кеш вибраного репозиторію",
        ],
    },
];
impl Operation {
    pub fn label(&self, language: Language) -> &'static str {
        self.impact[language as usize]
    }
    pub fn project(&self, scope: &str) -> bool {
        matches!(
            self.id,
            Swift | Xcode | Flutter | Gradle | Cargo | Maven | MavenDeps
        ) || self.id == Yarn && scope != "classic"
    }
    pub fn age(&self) -> bool {
        matches!(
            self.id,
            Builder | Buildx | Images | Networks | Containers | Brew | Bun | Mise
        )
    }
    pub fn broad(&self) -> bool {
        matches!(self.id, Builder | Images)
    }
    pub fn parameter(&self) -> bool {
        matches!(self.id, Buildx | Pods | Poetry | Xcode | Yarn)
    }
}
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub enabled: bool,
    pub all: bool,
    pub days: Option<u32>,
    pub project: Option<PathBuf>,
    pub value: String,
}
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub hidden: BTreeSet<String>,
    pub selected: BTreeSet<String>,
    pub options: BTreeMap<Op, Options>,
}
impl Settings {
    pub fn get(&self, id: Op) -> Options {
        self.options.get(&id).cloned().unwrap_or_else(|| Options {
            enabled: matches!(id, Builder | Npm | Pnpm | GoBuild | Mise),
            ..Default::default()
        })
    }
    pub fn validate(&self) -> Result<()> {
        for name in self.hidden.iter().chain(&self.selected) {
            ensure!(CATALOG.iter().any(|o| o.tool == name), "Unknown tool")
        }
        for op in CATALOG {
            if let Some(o) = self.options.get(&op.id) {
                ensure!(
                    o.days.is_none_or(|d| d > 0 && op.age()) && (!o.all || op.broad()),
                    "Invalid tool options"
                );
                ensure!(
                    o.value.is_empty()
                        || (op.parameter()
                            || matches!(op.id, Pip | Gradle)
                                && std::path::Path::new(&o.value).is_absolute())
                            && !o.value.starts_with('-')
                            && !o.value.chars().any(char::is_control),
                    "Invalid option"
                );
                ensure!(
                    o.project
                        .as_ref()
                        .is_none_or(|p| p.is_absolute() && op.project(&o.value)),
                    "Invalid project"
                );
                if op.id == Yarn {
                    ensure!(
                        matches!(
                            o.value.as_str(),
                            "" | "classic" | "project" | "mirror" | "all"
                        ),
                        "Invalid Yarn scope"
                    )
                }
            }
        }
        Ok(())
    }
}
