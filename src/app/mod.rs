actions!(dustclean, [CloseWindow, QuitApplication, Dismiss]);
mod folder_dialog;
mod forms;
mod groups;
mod preferences;
mod reorder;
mod runs;
use dustclean::{
    cleanup::{Control, Plan, Selection},
    history::{self, Summary},
    platform::{Mac, Platform},
};
use std::{collections::HashSet, sync::Arc};
mod i18n;
mod review;
mod style;
mod table;
mod tool_view;
mod ui;
use dustclean::tools;

use anyhow::Result;
use dustclean::{
    folders::{Entry, Inventory, inspect, scan},
    storage::{Appearance, Config, Language, Store},
};
use gpui_kit::component::WindowExt;
use gpui_kit::{
    assets::IconName as Glyph,
    component::{
        ActiveTheme, Disableable, Icon, Sizable,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        h_flex,
        input::{Input, InputEvent, InputState},
        menu::{ContextMenuExt, DropdownMenu, PopupMenu, PopupMenuItem},
        switch::Switch,
        v_flex,
    },
    prelude::FluentBuilder,
    *,
};
use i18n::Text;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};
pub use style::Assets;
use style::{bytes, ghost};

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Folders,
    Tools,
    ToolSettings,
    History,
    Settings,
}

#[derive(Default, Clone, Copy)]
struct Totals {
    members: usize,
    checked: usize,
    available: usize,
    selected: u64,
    unchecked: u64,
    kept: u64,
}

impl Totals {
    fn include(&mut self, e: &Entry, info: Option<&Inventory>) {
        self.members += 1;
        if let Some(i) = info {
            self.available += 1;
            self.kept += i.total - i.eligible;
            if e.selected {
                self.checked += 1;
                self.selected += i.eligible;
            } else {
                self.unchecked += i.eligible;
            }
        }
    }
}

pub struct Workspace {
    focus: FocusHandle,
    config: Config,
    store: Option<Store>,
    page: Page,
    status: HashMap<u64, Result<Inventory>>,
    drives: HashMap<u64, String>,
    scanning: bool,
    generation: u64,
    error: Option<String>,
    editor: Option<forms::Editor>,
    preparing: bool,
    revision: u64,
    run: runs::Run,
    sort: u8,
    preferences_scroll: ScrollHandle,
    list: UniformListScrollHandle,
    drag: Option<reorder::Drag>,
    pending: Option<Config>,
    backup: bool,
    stale: HashSet<u64>,
    tools: tool_view::State,
}

impl Workspace {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let s = Self {
            focus: cx.focus_handle(),
            config: Config::default(),
            store: None,
            page: Page::Folders,
            status: HashMap::new(),
            drives: HashMap::new(),
            scanning: false,
            generation: 0,
            error: None,
            editor: None,
            preparing: false,
            revision: 0,
            run: Default::default(),
            sort: 0,
            preferences_scroll: ScrollHandle::new(),
            list: UniformListScrollHandle::new(),
            drag: None,
            pending: None,
            backup: false,
            stale: HashSet::new(),
            tools: Default::default(),
        };
        cx.spawn_in(window, async move |this, cx| {
            let loaded = cx
                .background_spawn(async move { Store::location().and_then(Store::open) })
                .await;
            this.update_in(cx, |s, w, cx| s.loaded(loaded, w, cx)).ok();
        })
        .detach();
        cx.observe_window_appearance(window, |s, w, cx| {
            if s.config.appearance == Appearance::System {
                style::apply(Appearance::System, w, cx)
            }
        })
        .detach();
        let main = window.window_handle();
        cx.on_window_closed(move |cx, id| {
            if id == main.window_id() {
                cx.quit()
            }
        })
        .detach();
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |w, cx| {
            weak.update(cx, |s, cx| s.request_close(w, cx))
                .unwrap_or(true)
        });
        cx.bind_keys([
            KeyBinding::new("cmd-w", CloseWindow, None),
            KeyBinding::new("cmd-q", QuitApplication, None),
            KeyBinding::new("escape", Dismiss, Some("!PopupMenu")),
        ]);
        let owner = cx.weak_entity();
        let request = move |quit: bool, cx: &mut App| {
            let handle = if quit {
                main
            } else {
                cx.active_window().unwrap_or(main)
            };
            let weak = owner.clone();
            cx.defer(move |cx| {
                handle
                    .update(cx, |_, w, cx| {
                        if handle.window_id() != main.window_id()
                            || weak
                                .update(cx, |s, cx| s.request_close(w, cx))
                                .unwrap_or(true)
                        {
                            w.remove_window()
                        }
                    })
                    .ok();
            });
        };
        let close = request.clone();
        App::on_action(cx, move |_: &CloseWindow, cx| close(false, cx));
        App::on_action(cx, move |_: &QuitApplication, cx| request(true, cx));
        s
    }

    fn request_close(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.run.active.is_some() {
            self.run.closing = true;
            w.activate_window();
            cx.notify();
            return false;
        }
        self.save_geometry(w, cx);
        true
    }

    fn loaded(&mut self, result: Result<(Store, Config)>, w: &mut Window, cx: &mut Context<Self>) {
        match result {
            Ok((store, config)) => {
                self.config = config;
                self.error = None;
                match history::load(&store.dir) {
                    Ok(rows) => self.run.history = rows,
                    Err(e) => self.error = Some(e.to_string()),
                }
                self.store = Some(store);
                self.rescan(cx);
            }
            Err(e) => {
                self.backup = Store::location().is_ok_and(|dir| Store::has_backup(&dir));
                self.error = Some(format!("{e:#}"))
            }
        }
        style::apply(self.config.appearance, w, cx);
        cx.notify();
    }

    fn text(&self) -> Text {
        Text(self.config.language)
    }

    fn save(&mut self, config: Config, cx: &mut Context<Self>) -> bool {
        if self.run.active.is_some() {
            return false;
        }
        let Some(store) = &mut self.store else {
            return false;
        };
        if let Err(e) = store.save(&config) {
            self.error = Some(format!("{e:#}"));
            cx.notify();
            return false;
        }
        self.error = None;
        if config.entries != self.config.entries
            || config.exclusions != self.config.exclusions
            || config.permanent != self.config.permanent
            || config.preview != self.config.preview
            || config.tools != self.config.tools
        {
            self.revision += 1;
            self.run.retry = None;
            self.run.pending = None;
        }
        self.config = config;
        cx.notify();
        true
    }

    fn rescan(&mut self, cx: &mut Context<Self>) {
        let Some(store) = &self.store else { return };
        self.generation += 1;
        let revision = self.generation;
        let dir = store.dir.clone();
        let config = self.config.clone();
        self.stale.clear();
        self.drives.clear();
        self.status.clear();
        self.scanning = !config.entries.is_empty();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let scans = cx
                .background_spawn(async move {
                    let mut found = HashMap::new();
                    let mut seen = HashMap::new();
                    let mut volumes = HashMap::new();
                    for e in &config.entries {
                        let result = inspect(&e.path).and_then(|(_, key)| {
                            if let Some(other) = seen.insert(key, &e.name) {
                                anyhow::bail!("Duplicate of {other}")
                            }
                            if let Ok(v) = Mac.volume(&e.path) {
                                volumes.insert(e.id, v);
                            }
                            scan(e, &config.exclusions, &dir, false)
                        });
                        found.insert(e.id, result);
                    }
                    (found, volumes)
                })
                .await;
            this.update(cx, |s, cx| {
                if s.generation == revision {
                    let (found, volumes) = scans;
                    s.drives = volumes
                        .iter()
                        .filter(|(_, v)| v.external)
                        .map(|(id, v)| (*id, v.name.clone()))
                        .collect();
                    if s.config
                        .entries
                        .iter()
                        .any(|e| e.volume.is_none() && volumes.contains_key(&e.id))
                    {
                        let mut c = s.config.clone();
                        for e in &mut c.entries {
                            if let Some(v) = volumes.get(&e.id) {
                                e.volume.get_or_insert_with(|| v.uuid.clone());
                            }
                        }
                        s.save(c, cx);
                    }
                    s.status = found;
                    s.scanning = false;
                    cx.notify()
                }
            })
            .ok();
        })
        .detach();
    }

    fn totals(&self) -> (Totals, HashMap<u64, Totals>) {
        let mut overall = Totals::default();
        let mut groups = HashMap::<u64, Totals>::new();
        for e in &self.config.entries {
            let info = self.status.get(&e.id).and_then(|r| r.as_ref().ok());
            overall.include(e, info);
            if let Some(id) = e.group {
                groups.entry(id).or_default().include(e, info)
            }
        }
        (overall, groups)
    }

    fn select(&mut self, id: Option<u64>, checked: bool, cx: &mut Context<Self>) {
        let mut config = self.config.clone();
        for e in &mut config.entries {
            if id.is_none_or(|id| id == e.id) && matches!(self.status.get(&e.id), Some(Ok(_))) {
                e.selected = checked;
            }
        }
        self.save(config, cx);
    }

    fn add(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let Some(store) = &self.store else { return };
        let mut config = self.config.clone();
        let result = (|| -> Result<()> {
            for path in paths {
                let id = config
                    .entries
                    .iter()
                    .map(|e| e.id)
                    .max()
                    .unwrap_or_default()
                    .checked_add(1)
                    .ok_or_else(|| anyhow::anyhow!("No more entry IDs"))?;
                let mut e = Entry::new(id, path, &store.dir)?;
                e.volume = Mac.volume(&e.path).ok().map(|v| v.uuid);
                config.insert_entry(e)?;
            }
            config.validate(&store.dir)
        })();
        if let Err(err) = result {
            self.error = Some(format!("{err:#}"));
            cx.notify();
            return;
        }
        if self.save(config, cx) {
            self.editor = None;
            self.page = Page::Folders;
            self.rescan(cx)
        }
    }

    fn pick(&self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: true,
            prompt: None,
        });
        cx.spawn(async move |this, cx| match paths.await {
            Ok(Ok(Some(paths))) => {
                this.update(cx, |s, cx| s.add(paths, cx)).ok();
            }
            Ok(Err(e)) => {
                this.update(cx, |s, cx| {
                    s.error = Some(e.to_string());
                    cx.notify()
                })
                .ok();
            }
            _ => (),
        })
        .detach()
    }

    fn nav(
        &self,
        page: Page,
        label: &'static str,
        icon: Glyph,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let selected =
            self.page == page || self.page == Page::ToolSettings && page == self.tool_parent();
        ui::choice(("nav", page as usize), selected, cx)
            .when(selected, |b| b.font_weight(FontWeight::SEMIBOLD))
            .h(px(36.))
            .w_full()
            .accessibility_label(label)
            .child(
                h_flex()
                    .w_full()
                    .gap_3()
                    .child(Icon::new(icon).small())
                    .child(label),
            )
            .disabled(
                self.store.is_none()
                    || self.run.active.is_some()
                    || self.run.pending.is_some()
                    || self.preparing,
            )
            .on_click(cx.listener(move |s, _, _, cx| {
                s.page = page;
                s.tools.review = None;
                s.tools.input = None;
                s.tools.retry.clear();
                if page == Page::Tools && !s.tools.loaded() {
                    s.detect(cx)
                }
                s.editor = None;
                s.pending = None;
                s.run.result = None;
                s.run.retry = None;
                s.run.output.clear();
                cx.notify()
            }))
    }

    fn sidebar(&self, cx: &Context<Self>) -> Div {
        let l = self.text();
        v_flex()
            .w(px(self.config.sidebar.clamp(166, 248) as f32))
            .flex_shrink_0()
            .h_full()
            .bg(cx.theme().sidebar)
            .border_r_1()
            .border_color(cx.theme().border)
            .px_3()
            .pb_4()
            .gap_1()
            .child(
                div()
                    .h(px(56.))
                    .on_mouse_down(MouseButton::Left, |_, w, _| w.start_window_move()),
            )
            .child(
                h_flex()
                    .h(px(62.))
                    .mb_2()
                    .px_2()
                    .gap_2()
                    .child(ghost(35., cx))
                    .text_size(px(18.))
                    .font_weight(FontWeight::BOLD)
                    .child("DustClean"),
            )
            .child(self.nav(Page::Folders, l.folders(), Glyph::Folder, cx))
            .child(self.nav(Page::Tools, l.tools(), Glyph::Wrench, cx))
            .child(self.nav(Page::History, l.history(), Glyph::Clock, cx))
            .child(div().flex_1())
            .child(self.nav(Page::Settings, l.settings(), Glyph::Settings, cx))
    }

    fn header(&self, cx: &Context<Self>) -> Div {
        let l = self.text();
        let title = match self.page {
            Page::Folders => l.folders(),
            Page::Settings => l.settings(),
            Page::History => l.history(),
            Page::Tools => l.tools(),
            Page::ToolSettings => l.tool_settings(),
        };
        let title = if self.pending.is_some() {
            l.changes()
        } else if self.store.is_none() && self.error.is_some() {
            l.recovery()
        } else if self.run.result.is_some() {
            l.results()
        } else if self.run.active.is_some() || self.run.pending.is_some() {
            l.cleanup()
        } else if self.tools.review.is_some() {
            l.review_title()
        } else {
            match &self.editor {
                Some(forms::Editor::Local { entry, .. }) => {
                    if entry.directory {
                        l.folder_settings()
                    } else {
                        l.file_settings()
                    }
                }
                Some(forms::Editor::Global(_)) => l.global(),
                None => title,
            }
        };
        h_flex()
            .h(px(59.))
            .flex_shrink_0()
            .px_6()
            .gap_2()
            .border_b_1()
            .border_color(cx.theme().border)
            .when(self.page == Page::ToolSettings, |d| {
                d.child(
                    Button::new("tool-back")
                        .ghost()
                        .icon(Icon::new(Glyph::ArrowLeft))
                        .label(l.back())
                        .on_click(cx.listener(|s, _, _, cx| s.leave_tool_settings(cx))),
                )
            })
            .child(
                h_flex()
                    .flex_1()
                    .h_full()
                    .text_size(px(19.))
                    .font_weight(FontWeight::BOLD)
                    .child(title)
                    .on_mouse_down(MouseButton::Left, |_, w, _| w.start_window_move()),
            )
            .when(
                self.page == Page::History
                    && !self.run.busy()
                    && !self.run.history.is_empty()
                    && self.store.is_some(),
                |d| d.child(self.clear_history(cx)),
            )
            .when(
                self.page == Page::Folders
                    && self.editor.is_none()
                    && self.pending.is_none()
                    && self.store.is_some()
                    && !self.run.busy(),
                |d| d.child(self.folder_menu(cx)),
            )
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = self.text();
        if !cx.has_active_drag() {
            self.drag = None;
        }
        if window.focused(cx).is_none() {
            window.focus(&self.focus, cx);
        }
        let t = cx.theme();
        let mut main = v_flex().flex_1().min_w_0().h_full().child(self.header(cx));
        if let Some(err) = &self.error {
            let message = if self.store.is_none() {
                l.damaged().to_string()
            } else {
                format!("{} · {}", l.error(), l.describe(err))
            };
            main = main.child(
                div().id("errors").max_h(px(92.)).overflow_y_scroll().child(
                    ui::alert(message, cx)
                        .items_start()
                        .when(self.store.is_some(), |d| {
                            d.child(ui::icon("dismiss", Glyph::X, l.dismiss()).on_click(
                                cx.listener(|s, _, _, cx| {
                                    s.error = None;
                                    cx.notify()
                                }),
                            ))
                        }),
                ),
            );
        }
        if self.store.is_none() && self.error.is_none() {
            main = main.child(div().p_6().child(l.scanning()));
        } else if let Some(data) = &self.pending {
            main = main.child(self.changes(data, cx))
        } else if self.store.is_none() {
            main = main.child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .p_5()
                    .gap_4()
                    .child(
                        div()
                            .id("recovery-details")
                            .max_h(px(174.))
                            .overflow_y_scroll()
                            .child(ui::note(self.error.clone().unwrap_or_default(), cx)),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .flex_wrap()
                            .when(self.backup, |d| {
                                d.child(
                                    Button::new("restore")
                                        .primary()
                                        .label(l.restore())
                                        .on_click(cx.listener(|s, _, w, cx| {
                                            s.loaded(
                                                Store::location().and_then(Store::recover),
                                                w,
                                                cx,
                                            )
                                        })),
                                )
                            })
                            .child(self.transfer(cx)),
                    ),
            )
        } else if self.run.busy() {
            main = main.child(self.run_view(window, cx))
        } else if matches!(self.page, Page::Tools | Page::ToolSettings) {
            main = main.child(self.tool_screen(cx))
        } else if self.page == Page::History {
            main = main.child(self.history_view(cx))
        } else if let Some(editor) = &self.editor {
            main = main.child(self.form(editor, cx))
        } else if self.page == Page::Settings {
            main = main.child(self.settings(cx))
        } else {
            main = main.child(self.table(
                window.viewport_size().width < px(670. + self.config.sidebar as f32),
                cx,
            ))
        }
        h_flex()
            .size_full()
            .bg(t.background)
            .text_color(t.foreground)
            .text_size(px(14.))
            .track_focus(&self.focus)
            .child(self.sidebar(cx))
            .child(main)
            .on_action(cx.listener(|s, _: &Dismiss, _, cx| {
                if s.error.is_some() && s.store.is_some() {
                    s.error = None
                } else if s.run.closing {
                    s.run.closing = false
                } else if s.run.pending.is_some() {
                    s.run.pending = None
                } else if s.pending.is_some() {
                    s.pending = None
                } else if s.tools.review.is_some() {
                    s.tools.review = None
                } else if s.tools.input.is_some() {
                    s.tools.input = None
                } else if s.page == Page::ToolSettings {
                    s.leave_tool_settings(cx);
                } else {
                    s.editor = None
                }
                cx.notify()
            }))
            .on_drop(cx.listener(|s, paths: &ExternalPaths, w, cx| {
                if !w.has_active_dialog(cx)
                    && !s.run.busy()
                    && s.editor.is_none()
                    && s.page == Page::Folders
                {
                    s.add(paths.paths().to_vec(), cx)
                }
            }))
    }
}

fn display(path: &Path) -> String {
    if let Some(home) = std::env::home_dir()
        && let Ok(tail) = path.strip_prefix(home)
    {
        return format!("~/{}", tail.display());
    }
    path.display().to_string()
}
