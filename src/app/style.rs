use dustclean::storage::Appearance;
use gpui_kit::{
    component::{ActiveTheme, Theme, ThemeMode},
    *,
};
use std::borrow::Cow;

gpui_kit::assets::icon_assets!(
    Icons,
    [
        Folder,
        File,
        Settings,
        Wrench,
        Clock,
        Ellipsis,
        Eye,
        Plus,
        RefreshCw,
        X,
        Asterisk,
        FolderOpen,
        ChevronRight,
        ArrowUpDown,
        ArrowLeft,
        ArrowDownAZ,
        ArrowDownWideNarrow,
        GripVertical,
        TextCursorInput,
        Search,
        Pencil,
        ChevronDown,
        Trash,
        BrushCleaning,
        Minus,
        Copy,
        Monitor,
        Languages,
        PanelLeft,
        ShieldCheck,
        SlidersHorizontal,
        ArrowDownToLine,
        ArrowUpFromLine,
        RotateCcw,
        ExternalLink,
        Info,
        Terminal,
        CircleAlert,
        CircleCheck,
        Ban,
        FolderPlus,
        ListMinus,
        Eraser,
        Check,
        ListFilter,
    ]
);

pub struct Assets;
impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        if let Some(icon) = Icons.load(path)? {
            return Ok(Some(icon));
        }
        gpui_kit::assets::Assets.load(path)
    }
    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        let mut paths = Icons.list(path)?;
        paths.extend(gpui_kit::assets::Assets.list(path)?);
        Ok(paths)
    }
}

pub fn apply(appearance: Appearance, window: &mut Window, cx: &mut App) {
    let mode = match appearance {
        Appearance::System => window.appearance().into(),
        Appearance::Light => ThemeMode::Light,
        Appearance::Dark => ThemeMode::Dark,
    };
    Theme::change(mode, Some(window), cx);
    Theme::update(cx, |t| {
        let tone = |a, b| -> Hsla { rgb(if mode.is_dark() { b } else { a }).into() };
        t.background = tone(0xffffff, 0x171b23);
        t.foreground = tone(0x162137, 0xeff4ff);
        t.muted_foreground = tone(0x566780, 0xaab8ce);
        t.muted = tone(0xf6f8fc, 0x1e2430);
        t.sidebar = tone(0xf1f5fa, 0x111620);
        t.sidebar_accent = tone(0xe0ebff, 0x233961);
        t.sidebar_accent_foreground = tone(0x095ee6, 0x8dbaff);
        t.primary = tone(0x1565ee, 0x286de7);
        t.primary_hover = tone(0x0958da, 0x3378f5);
        t.primary_active = tone(0x094dc0, 0x165acb);
        t.primary_foreground = rgb(0xffffff).into();
        t.button_primary = t.primary;
        t.button_primary_hover = t.primary_hover;
        t.button_primary_active = t.primary_active;
        t.button_primary_foreground = t.primary_foreground;
        t.border = tone(0xdbe4f1, 0x303b4b);
        t.list_hover = tone(0xeff5ff, 0x202f45);
        t.accent = t.sidebar_accent;
        t.accent_foreground = t.sidebar_accent_foreground;
        t.list_active = t.sidebar_accent;
        t.list_active_border = t.primary;
        t.button = t.background;
        t.button_foreground = t.foreground;
        t.button_hover = t.list_hover;
        t.button_active = t.sidebar_accent;
        t.secondary_foreground = t.foreground;
        t.secondary_active = t.sidebar_accent;
        t.popover = t.background;
        t.popover_foreground = t.foreground;
        t.ring = t.primary;
        t.input = tone(0xcbd7e7, 0x425068);
        t.switch = tone(0xabbad0, 0x51617a);
        t.switch_thumb = t.primary_foreground;
        t.link = t.sidebar_accent_foreground;
        t.link_hover = t.primary_hover;
    });
}

pub fn ghost(width: f32, cx: &App) -> Svg {
    svg()
        .data(include_bytes!("../../assets/icons/ghost.svg"))
        .w(px(width))
        .h(px(width * 32. / 44.))
        .text_color(cx.theme().sidebar_accent_foreground)
}

pub fn bytes(n: u64) -> String {
    let mut size = n as f64;
    for unit in ["B", "KB", "MB", "GB", "TB", "PB"] {
        if size < 1000. {
            return if size.fract() == 0. {
                format!("{size:.0} {unit}")
            } else {
                format!("{size:.2} {unit}")
            };
        }
        size /= 1000.;
    }
    format!("{size:.2} EB")
}
