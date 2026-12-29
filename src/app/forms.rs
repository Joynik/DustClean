use super::*;
use gpui_kit::component::input::{Textarea, TextareaState};

pub(super) enum Editor {
    Group(Option<u64>, Entity<InputState>),
    Manual(Entity<InputState>),
    Global(Entity<TextareaState>),
    Local {
        entry: Box<Entry>,
        name: Entity<InputState>,
        keep: Entity<TextareaState>,
        include: Entity<TextareaState>,
        days: Entity<InputState>,
    },
}

fn lines(field: &Entity<TextareaState>, cx: &App) -> Vec<String> {
    field
        .read(cx)
        .value()
        .lines()
        .map(|s| if s.starts_with("./") { s } else { s.trim() })
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

impl Workspace {
    pub(super) fn edit(&mut self, id: Option<u64>, w: &mut Window, cx: &mut Context<Self>) {
        let area = |rules: &[String], w: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| {
                TextareaState::new(w, cx)
                    .rows(3)
                    .default_value(rules.join("\n"))
            })
        };
        self.editor = if let Some(e) = self.config.entries.iter().find(|e| Some(e.id) == id) {
            Some(Editor::Local {
                entry: Box::new(e.clone()),
                name: cx.new(|cx| InputState::new(w, cx).default_value(e.name.clone())),
                keep: area(&e.keep, w, cx),
                include: area(&e.include, w, cx),
                days: cx.new(|cx| {
                    InputState::new(w, cx)
                        .default_value(e.days.map(|d| d.to_string()).unwrap_or_default())
                }),
            })
        } else {
            Some(Editor::Global(area(&self.config.exclusions, w, cx)))
        };
        cx.notify();
    }

    pub(super) fn manual(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let field = cx.new(|cx| InputState::new(w, cx).placeholder("~/Library/Caches/Example"));
        self.editor = Some(Editor::Manual(field));
        cx.notify()
    }

    fn commit_form(&mut self, preview: bool, cx: &mut Context<Self>) {
        let mut c = self.config.clone();
        match &self.editor {
            Some(Editor::Group(id, field)) => {
                let name = field.read(cx).value().trim().to_owned();
                if let Some(group) = c.groups.iter_mut().find(|g| Some(g.id) == *id) {
                    group.name = name
                } else {
                    let id = c
                        .groups
                        .iter()
                        .map(|g| g.id)
                        .max()
                        .unwrap_or(0)
                        .saturating_add(1);
                    c.groups.push(dustclean::storage::Group {
                        id,
                        name,
                        collapsed: false,
                    })
                }
                if self.save(c, cx) {
                    self.editor = None
                }
                return;
            }
            Some(Editor::Manual(field)) => {
                let raw = field.read(cx).value();
                let p = PathBuf::from(raw.trim());
                let path = if let Ok(rest) = p.strip_prefix("~")
                    && let Some(home) = std::env::home_dir()
                {
                    home.join(rest)
                } else {
                    p
                };
                self.add(vec![path], cx);
                return;
            }
            Some(Editor::Global(area)) => c.exclusions = lines(area, cx),
            Some(Editor::Local {
                entry,
                name,
                keep,
                include,
                days,
            }) => {
                let Some(e) = c.entries.iter_mut().find(|e| e.id == entry.id) else {
                    return;
                };
                *e = entry.as_ref().clone();
                e.name = name.read(cx).value().trim().to_owned();
                e.keep = lines(keep, cx);
                e.include = lines(include, cx);
                let age = days.read(cx).value();
                e.days = if age.trim().is_empty() {
                    None
                } else if let Ok(days) = age.trim().parse::<u32>()
                    && days > 0
                {
                    Some(days)
                } else {
                    self.error = Some(self.text().invalid_age().to_string());
                    cx.notify();
                    return;
                };
            }
            None => return,
        }
        if preview {
            let id = match &self.editor {
                Some(Editor::Local { entry, .. }) => Some(entry.id),
                _ => None,
            };
            self.prepare(id, Some(c), false, cx);
            return;
        }
        if self.save(c, cx) {
            self.editor = None;
            self.rescan(cx)
        }
    }

    pub(super) fn form(&self, editor: &Editor, cx: &Context<Self>) -> Div {
        let l = self.text();
        let t = cx.theme();
        let mut body = v_flex()
            .id("edit-form")
            .min_h_0()
            .flex_1()
            .overflow_y_scroll()
            .bg(t.muted)
            .p_5()
            .gap_5();
        body = match editor {
            Editor::Group(id, field) => body.child(
                ui::panel(cx).child(
                    ui::row(true, cx)
                        .child(ui::label(Glyph::Folder, l.name(), cx))
                        .child(div().flex_1().min_w_0().child(Input::new(field)))
                        .when_some(*id, |d, id| {
                            d.child(ui::icon("remove-group", Glyph::Trash, l.remove()).on_click(
                                cx.listener(move |s, _, _, cx| {
                                    let mut c = s.config.clone();
                                    c.groups.retain(|g| g.id != id);
                                    for e in &mut c.entries {
                                        if e.group == Some(id) {
                                            e.group = None
                                        }
                                    }
                                    if s.save(c, cx) {
                                        s.editor = None
                                    }
                                }),
                            ))
                        }),
                ),
            ),
            Editor::Manual(input) => body.child(
                ui::panel(cx)
                    .py_4()
                    .gap_2()
                    .child(ui::heading(l.location()))
                    .child(Input::new(input).prefix(Icon::new(Glyph::FolderOpen).small())),
            ),
            Editor::Global(area) => body.child(
                ui::panel(cx)
                    .py_4()
                    .gap_3()
                    .child(ui::heading(l.keep()))
                    .child(Textarea::new(area))
                    .child(ui::info(l.pattern(), cx)),
            ),
            Editor::Local {
                entry,
                name,
                keep,
                include,
                days,
            } => body
                .child(
                    ui::panel(cx)
                        .child(
                            ui::row(true, cx)
                                .child(
                                    Icon::new(if entry.directory {
                                        Glyph::Folder
                                    } else {
                                        Glyph::File
                                    })
                                    .text_color(t.sidebar_accent_foreground),
                                )
                                .child(
                                    div()
                                        .id("entry-path")
                                        .tooltip(ui::hint(entry.path.display().to_string()))
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_color(t.muted_foreground)
                                        .child(display(&entry.path)),
                                ),
                        )
                        .child(
                            ui::row(false, cx)
                                .child(div().w(px(124.)).child(l.name()))
                                .child(div().flex_1().min_w_0().child(Input::new(name))),
                        )
                        .when(!self.config.groups.is_empty(), |d| {
                            d.child(
                                ui::row(false, cx)
                                    .gap_2()
                                    .flex_wrap()
                                    .child(div().w(px(124.)).child(l.group()))
                                    .children(
                                        std::iter::once((None, l.ungroup().to_owned()))
                                            .chain(
                                                self.config
                                                    .groups
                                                    .iter()
                                                    .map(|g| (Some(g.id), g.name.clone())),
                                            )
                                            .map(|(id, label)| {
                                                ui::choice(
                                                    ("membership", id.unwrap_or_default()),
                                                    entry.group == id,
                                                    cx,
                                                )
                                                .small()
                                                .max_w(px(310.))
                                                .accessibility_label(label.clone())
                                                .child(
                                                    div()
                                                        .id(("group-label", id.unwrap_or_default()))
                                                        .tooltip(ui::hint(label.clone()))
                                                        .min_w_0()
                                                        .truncate()
                                                        .child(label),
                                                )
                                                .on_click(cx.listener(move |s, _, _, cx| {
                                                    if let Some(Editor::Local { entry, .. }) =
                                                        &mut s.editor
                                                    {
                                                        entry.group = id;
                                                        cx.notify()
                                                    }
                                                }))
                                            }),
                                    ),
                            )
                        }),
                )
                .when(entry.directory, |d| {
                    d.child(
                        ui::panel(cx)
                            .py_3()
                            .gap_2()
                            .child(
                                h_flex()
                                    .justify_between()
                                    .child(ui::heading(l.keep()))
                                    .child(
                                        Button::new("except")
                                            .ghost()
                                            .icon(Icon::new(Glyph::FolderPlus))
                                            .label(l.pick_keep())
                                            .on_click(
                                                cx.listener(|s, _, w, cx| s.pick_keep(w, cx)),
                                            ),
                                    ),
                            )
                            .child(Textarea::new(keep))
                            .child(ui::note(l.pattern(), cx)),
                    )
                    .child(
                        ui::section(l.filters(), cx).child(
                            ui::panel(cx)
                                .child(
                                    ui::row(true, cx)
                                        .child(ui::label(Glyph::ListFilter, l.only(), cx))
                                        .child(
                                            Switch::new("only")
                                                .accessibility_label(l.only())
                                                .checked(entry.only)
                                                .on_change(cx.listener(|s, v, _, cx| {
                                                    if let Some(Editor::Local { entry, .. }) =
                                                        &mut s.editor
                                                    {
                                                        entry.only = *v;
                                                        cx.notify()
                                                    }
                                                })),
                                        ),
                                )
                                .when(entry.only, |d| {
                                    d.child(div().pb_3().child(Textarea::new(include)))
                                })
                                .child(
                                    ui::row(false, cx)
                                        .child(ui::label(Glyph::Eye, l.hidden(), cx))
                                        .child(
                                            Switch::new("hidden")
                                                .accessibility_label(l.hidden())
                                                .checked(entry.hidden)
                                                .on_change(cx.listener(|s, v, _, cx| {
                                                    if let Some(Editor::Local { entry, .. }) =
                                                        &mut s.editor
                                                    {
                                                        entry.hidden = *v;
                                                        cx.notify()
                                                    }
                                                })),
                                        ),
                                )
                                .child(
                                    ui::row(false, cx)
                                        .child(ui::label(Glyph::Clock, l.age(), cx))
                                        .child(div().w(px(108.)).child(Input::new(days))),
                                ),
                        ),
                    )
                }),
        };
        v_flex().flex_1().min_h_0().child(body).child(
            ui::footer(cx)
                .when(
                    matches!(editor, Editor::Local { .. } | Editor::Global(_)),
                    |d| {
                        d.child(
                            Button::new("draft")
                                .ghost()
                                .icon(Icon::new(Glyph::Eye))
                                .label(l.preview())
                                .disabled(self.preparing)
                                .on_click(cx.listener(|s, _, _, cx| s.commit_form(true, cx))),
                        )
                    },
                )
                .child(div().flex_1())
                .child(
                    Button::new("cancel")
                        .ghost()
                        .label(l.cancel())
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.editor = None;
                            s.error = None;
                            cx.notify()
                        })),
                )
                .child(
                    Button::new("save")
                        .primary()
                        .label(l.save())
                        .on_click(cx.listener(|s, _, _, cx| s.commit_form(false, cx))),
                ),
        )
    }

    pub(super) fn settings(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let l = self.text();
        let labels = [
            (Language::En, "English"),
            (Language::Ru, "Русский"),
            (Language::Uk, "Українська"),
        ];
        let themes = [
            (Appearance::System, l.system()),
            (Appearance::Light, l.light()),
            (Appearance::Dark, l.dark()),
        ];
        let language = ui::segments(cx).children(labels.map(|(value, label)| {
            ui::choice(label, value == self.config.language, cx)
                .label(label)
                .on_click(cx.listener(move |s, _, _, cx| {
                    let mut c = s.config.clone();
                    c.language = value;
                    s.save(c, cx);
                }))
        }));
        let appearance = ui::segments(cx).children(themes.map(|(value, label)| {
            ui::choice(label, value == self.config.appearance, cx)
                .label(label)
                .on_click(cx.listener(move |s, _, w, cx| {
                    let mut c = s.config.clone();
                    c.appearance = value;
                    if s.save(c, cx) {
                        style::apply(value, w, cx)
                    }
                }))
        }));
        let step = |delta: i16, glyph| {
            let next = self
                .config
                .sidebar
                .saturating_add_signed(delta)
                .clamp(166, 248);
            ui::icon(
                ("width", next as usize),
                glyph,
                format!("{} · {}", l.sidebar(), next),
            )
            .small()
            .disabled(next == self.config.sidebar)
            .on_click(cx.listener(move |s, _, _, cx| {
                let mut c = s.config.clone();
                c.sidebar = next;
                s.save(c, cx);
            }))
        };
        let general = ui::panel(cx)
            .child(
                ui::row(true, cx)
                    .child(ui::label(Glyph::Languages, l.language(), cx))
                    .child(language),
            )
            .child(
                ui::row(false, cx)
                    .child(ui::label(Glyph::Monitor, l.appearance(), cx))
                    .child(appearance),
            )
            .child(
                ui::row(false, cx)
                    .child(ui::label(Glyph::PanelLeft, l.sidebar(), cx))
                    .child(
                        ui::segments(cx)
                            .child(step(-12, Glyph::Minus))
                            .child(
                                div()
                                    .w(px(45.))
                                    .text_center()
                                    .child(self.config.sidebar.to_string()),
                            )
                            .child(step(12, Glyph::Plus)),
                    ),
            );
        v_flex()
            .id("preferences")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .bg(cx.theme().muted)
            .p_5()
            .gap_5()
            .child(ui::section(l.general(), cx).child(general))
            .child(self.preferences(cx))
            .child(
                ui::section(l.about(), cx).child(
                    ui::panel(cx).child(
                        ui::row(true, cx)
                            .child(ghost(34., cx))
                            .child(ui::heading("DustClean"))
                            .child(ui::note(env!("CARGO_PKG_VERSION"), cx))
                            .child(div().flex_1())
                            .child(
                                gpui_kit::component::link::Link::new("github")
                                    .href("https://github.com/Joynik/DustClean")
                                    .child(
                                        h_flex()
                                            .gap_1()
                                            .child("GitHub")
                                            .child(Icon::new(Glyph::ExternalLink).small()),
                                    ),
                            ),
                    ),
                ),
            )
    }
}

impl Workspace {
    fn pick_keep(&self, w: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: true,
            prompt: None,
        });
        cx.spawn_in(w, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await {
                this.update_in(cx, |s, w, cx| {
                    let Some(Editor::Local { entry, keep, .. }) = &s.editor else {
                        return;
                    };
                    let mut rules = lines(keep, cx);
                    for path in paths {
                        let Some(relative) = path
                            .strip_prefix(&entry.path)
                            .ok()
                            .and_then(Path::to_str)
                            .filter(|v| !v.is_empty() && !v.contains(['\n', '\r']))
                        else {
                            s.error = Some(s.text().inside().into());
                            cx.notify();
                            return;
                        };
                        let rule = format!("./{}", globset::escape(relative));
                        if !rules.contains(&rule) {
                            rules.push(rule)
                        }
                    }
                    keep.update(cx, |state, cx| state.set_value(rules.join("\n"), w, cx));
                    cx.notify();
                })
                .ok();
            }
        })
        .detach()
    }
}
