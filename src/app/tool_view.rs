use super::*;
use gpui_kit::component::spinner::Spinner;
use tools::{CATALOG, Command, Op, Operation, Options, Tool};
#[derive(Default)]
struct Discovery {
    loaded: bool,
    pending: HashSet<&'static str>,
    queue: std::collections::VecDeque<&'static Operation>,
    desktop: bool,
    found: tools::Detected,
}

#[derive(Default)]
pub(super) struct State {
    discovery: Discovery,
    focus: Option<&'static str>,
    list_scroll: ScrollHandle,
    settings_expanded: HashSet<&'static str>,
    expanded: HashSet<&'static str>,
    session: HashMap<Op, bool>,
    pub input: Option<(Op, bool, Entity<InputState>)>,
    pub review: Option<tools::Review>,
    volumes: HashSet<String>,
    pub retry: Vec<Command>,
}

impl State {
    pub fn loaded(&self) -> bool {
        self.discovery.loaded
    }

    pub fn reset_preferences(&mut self) {
        // Probes depend on the installation, not on the imported preferences.
        *self = Self {
            discovery: std::mem::take(&mut self.discovery),
            ..Self::default()
        };
    }
}

fn command_line(cmd: &Command, l: Text, run: Option<Button>, cx: &App) -> Div {
    let text = cmd.display();
    let key = SharedString::from(format!("copy-{text}"));
    h_flex()
        .flex_shrink_0()
        .gap_2()
        .pl_3()
        .pr_1()
        .py_1()
        .bg(cx.theme().muted)
        .rounded_md()
        .child(
            Icon::new(Glyph::Terminal)
                .small()
                .text_color(cx.theme().muted_foreground),
        )
        .child(
            div()
                .min_w_0()
                .flex_1()
                .font_family("Menlo")
                .text_size(px(12.))
                .child(text.clone()),
        )
        .child(
            ui::icon(key, Glyph::Copy, l.copy()).on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))
            }),
        )
        .children(run)
}
impl Workspace {
    pub(super) fn detect(&mut self, cx: &mut Context<Self>) {
        if !self.tools.discovery.pending.is_empty() || self.preparing || self.run.active.is_some() {
            return;
        }
        let discovery = &mut self.tools.discovery;
        discovery.queue = tools::catalog_tools().collect();
        discovery.pending = discovery.queue.iter().map(|op| op.tool).collect();
        // Limit simultaneous subprocesses even on systems with many CPU cores.
        for _ in 0..4 {
            self.probe_next(cx);
        }
        cx.notify();
    }

    fn probe_next(&mut self, cx: &mut Context<Self>) {
        let Some(op) = self.tools.discovery.queue.pop_front() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let (tool, desktop) = cx
                .background_spawn(async move {
                    let desktop =
                        op.tool == "Docker" && Path::new("/Applications/Docker.app").is_dir();
                    (tools::detect_tool(op), desktop)
                })
                .await;
            this.update(cx, |s, cx| {
                if op.tool == "Docker" {
                    s.tools.discovery.desktop = desktop
                }
                if let Some(tool) = tool {
                    s.tools.discovery.found.insert(op.tool, tool);
                } else {
                    s.tools.discovery.found.remove(op.tool);
                }
                s.tools.discovery.pending.remove(op.tool);
                if s.tools.discovery.pending.is_empty() {
                    s.tools.discovery.loaded = true;
                }
                s.probe_next(cx);
                if matches!(s.page, Page::Tools | Page::ToolSettings) {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach()
    }
    pub(super) fn tool_settings(&mut self, name: Option<&'static str>, cx: &mut Context<Self>) {
        self.page = Page::ToolSettings;
        self.tools.focus = name;
        self.tools.settings_expanded = name.into_iter().collect();
        self.tools.input = None;
        if !self.tools.discovery.loaded {
            self.detect(cx)
        }
        cx.notify()
    }
    pub(super) fn tool_parent(&self) -> Page {
        if self.tools.focus.is_some() {
            Page::Tools
        } else {
            Page::Settings
        }
    }
    pub(super) fn leave_tool_settings(&mut self, cx: &mut Context<Self>) {
        self.page = self.tool_parent();
        self.tools.input = None;
        cx.notify()
    }
    fn update_options(
        &mut self,
        id: Op,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Options),
    ) {
        let mut config = self.config.clone();
        let mut opts = config.tools.get(id);
        let enabled = opts.enabled;
        change(&mut opts);
        let default_changed = enabled != opts.enabled;
        config.tools.options.insert(id, opts);
        if self.save(config, cx) {
            if self
                .tools
                .input
                .as_ref()
                .is_some_and(|(edit, _, _)| *edit == id)
            {
                self.tools.input = None;
            }
            if default_changed {
                self.tools.session.remove(&id);
            }
        }
    }
    fn enabled(&self, id: Op) -> bool {
        self.tools
            .session
            .get(&id)
            .copied()
            .unwrap_or_else(|| self.config.tools.get(id).enabled)
    }
    fn save_tool_input(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((id, age, field)) = self.tools.input.clone() else {
            return true;
        };
        let value = field.read(cx).value().trim().to_owned();
        if age {
            let Some(days) = value.parse::<u32>().ok().filter(|v| *v > 0) else {
                self.error = Some(self.text().invalid_age().into());
                cx.notify();
                return false;
            };
            self.update_options(id, cx, |o| o.days = Some(days))
        } else {
            self.update_options(id, cx, |o| o.value = value)
        }
        self.tools.input.is_none()
    }

    fn configure(&mut self, id: Op, age: bool, w: &mut Window, cx: &mut Context<Self>) {
        let options = self.config.tools.get(id);
        let initial = if age {
            options.days.map(|v| v.to_string()).unwrap_or_default()
        } else {
            options.value
        };
        let field = cx.new(|cx| InputState::new(w, cx).default_value(initial));
        field.focus_handle(cx).focus(w, cx);
        self.tools.input = Some((id, age, field));
        cx.notify()
    }
    fn pick_project(&mut self, id: Op, cx: &mut Context<Self>) {
        let distribution = self
            .tools
            .discovery
            .found
            .get("Gradle")
            .and_then(Tool::gradle_selection)
            .map(str::to_owned)
            .unwrap_or_default();
        let path = cx.prompt_for_paths(PathPromptOptions {
            files: id == Op::Xcode,
            directories: true,
            multiple: false,
            prompt: Some(self.text().project().into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = path.await
                && let Some(project) = paths.into_iter().next()
            {
                this.update(cx, |s, cx| {
                    s.update_options(id, cx, |o| {
                        if id == Op::Gradle {
                            o.value = distribution
                        }
                        o.project = Some(project);
                    })
                })
                .ok();
            }
        })
        .detach()
    }
    fn controls(&self, op: &'static Operation, tool: Option<&Tool>, cx: &Context<Self>) -> Div {
        let id = op.id;
        let key = id as usize;
        let l = self.text();
        let opts = self.config.tools.get(id);
        let mut body = v_flex().gap_2().flex_shrink_0();
        if id == Op::Pip
            && let Some(tool) = tool
        {
            let selected = tool.interpreter(&opts.value);
            body = body
                .child(ui::note(l.python(), cx))
                .children(tool.interpreters.iter().enumerate().map(|(index, py)| {
                    let path = py.path().display().to_string();
                    let active = selected.is_some_and(|item| item.path() == py.path());
                    ui::choice(("python", index), active, cx)
                        .accessibility_label(format!("{} · {}", py.version, path))
                        .w_full()
                        .h(px(38.))
                        .child(
                            h_flex()
                                .gap_3()
                                .w_full()
                                .child(
                                    div()
                                        .w(px(16.))
                                        .when(active, |d| d.child(Icon::new(Glyph::Check).small())),
                                )
                                .child(ui::heading(py.version.clone()))
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex_1()
                                        .id(("python-path", index))
                                        .tooltip(ui::hint(path.clone()))
                                        .truncate()
                                        .text_size(px(12.))
                                        .child(display(py.path())),
                                ),
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.update_options(id, cx, |o| o.value = path.clone())
                        }))
                }))
                .child(ui::info(l.pip_shared(), cx));
        }
        if op.broad() && tool.is_some_and(|t| t.supports_all(id)) {
            body = body.child(
                Checkbox::new(("broad", key))
                    .label(if id == Op::Builder {
                        l.all_cache()
                    } else {
                        l.all_images()
                    })
                    .checked(opts.all)
                    .on_change(
                        cx.listener(move |s, v, _, cx| s.update_options(id, cx, |o| o.all = *v)),
                    ),
            );
        }
        if op.age() && tool.is_some_and(|t| t.supports_age(id)) {
            let label = match id {
                Op::Images | Op::Networks | Op::Containers => l.creation(),
                Op::Buildx | Op::Mise | Op::Builder => l.last_use(),
                _ => l.cache_age(),
            };
            body = body.child(ui::note(label, cx)).child(
                h_flex()
                    .flex_wrap()
                    .gap_1()
                    .children([0, 7, 14, 30, 60, 90].map(|days| {
                        let value = (days != 0).then_some(days);
                        ui::choice(
                            SharedString::from(format!("age-{key}-{days}")),
                            opts.days == value,
                            cx,
                        )
                        .small()
                        .label(if days == 0 {
                            l.any().into()
                        } else {
                            days.to_string()
                        })
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.update_options(id, cx, |o| o.days = value)
                        }))
                    }))
                    .child(
                        Button::new(("custom", key))
                            .small()
                            .label(l.custom())
                            .on_click(cx.listener(move |s, _, w, cx| s.configure(id, true, w, cx))),
                    ),
            );
        }
        if op.parameter() {
            let title = match id {
                Op::Yarn => l.scope(),
                Op::Poetry => l.repository(),
                Op::Pods => l.pod(),
                Op::Xcode => l.scheme(),
                _ => l.builder(),
            };
            if matches!(id, Op::Yarn | Op::Poetry) {
                let choices = if id == Op::Yarn {
                    vec![
                        "classic".into(),
                        "project".into(),
                        "mirror".into(),
                        "all".into(),
                    ]
                } else {
                    tool.map(|t| t.repositories.clone()).unwrap_or_default()
                };
                body = body.child(h_flex().gap_2().flex_wrap().child(title).children(
                    choices.into_iter().map(|v| {
                        ui::choice(
                            SharedString::from(format!("scope-{key}-{v}")),
                            opts.value == v,
                            cx,
                        )
                        .small()
                        .label(v.clone())
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.update_options(id, cx, |o| {
                                o.value = v.clone();
                                if v == "classic" {
                                    o.project = None
                                }
                            })
                        }))
                    }),
                ))
            } else {
                body = body.child(
                    h_flex()
                        .gap_2()
                        .child(title)
                        .child(opts.value.clone())
                        .child(ui::icon(("param", key), Glyph::Pencil, l.edit()).on_click(
                            cx.listener(move |s, _, w, cx| s.configure(id, false, w, cx)),
                        )),
                )
            }
        }
        if let Some((edit, _, input)) = &self.tools.input
            && *edit == id
        {
            body =
                body.child(
                    h_flex()
                        .gap_2()
                        .child(div().flex_1().child(Input::new(input)))
                        .child(
                            Button::new("param-save")
                                .label(l.save())
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.save_tool_input(cx);
                                })),
                        )
                        .child(Button::new("param-cancel").label(l.cancel()).on_click(
                            cx.listener(|s, _, _, cx| {
                                s.tools.input = None;
                                cx.notify()
                            }),
                        )),
                );
        }
        if id == Op::Gradle
            && let Some(tool) = tool.filter(|t| t.gradle_selection().is_some())
        {
            body = body.child(ui::note(display(tool.path()), cx));
        }
        if op.project(&opts.value) {
            body = body.child(ui::info(l.project_note(), cx)).child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new(("project", key))
                            .label(l.project())
                            .on_click(cx.listener(move |s, _, _, cx| s.pick_project(id, cx))),
                    )
                    .when_some(opts.project, |d, p| {
                        d.child(div().flex_1().child(p.display().to_string()))
                    }),
            )
        }
        body
    }
    fn operation(
        &self,
        op: &'static Operation,
        tool: Option<&Tool>,
        settings: bool,
        cx: &Context<Self>,
    ) -> Div {
        let l = self.text();
        let id = op.id;
        let key = id as usize;
        let opts = self.config.tools.get(id);
        let command = tool.and_then(|t| tools::compose(t, op, &opts).ok());
        let ready = command.is_some() && tool.is_some_and(Tool::ready);
        let t = cx.theme();
        let mut body = v_flex()
            .flex_shrink_0()
            .gap_2()
            .pl(px(55.))
            .pr_5()
            .py_3()
            .border_b_1()
            .border_color(t.border)
            .child(
                h_flex()
                    .gap_3()
                    .when(!settings, |d| {
                        d.child(
                            Checkbox::new(("operation", key))
                                .accessibility_label(op.label(l.0))
                                .checked(self.enabled(id))
                                .disabled(self.preparing || (!ready && !self.enabled(id)))
                                .on_change(cx.listener(move |s, v, _, cx| {
                                    s.tools.session.insert(id, *v);
                                    cx.notify()
                                })),
                        )
                    })
                    .child(div().flex_1().min_w_0().child(op.label(l.0)))
                    .when(settings, |d| {
                        d.child(ui::note(
                            if opts.enabled {
                                l.default_on()
                            } else {
                                l.default_off()
                            },
                            cx,
                        ))
                        .child(
                            Switch::new(("op-default", key))
                                .small()
                                .checked(opts.enabled)
                                .accessibility_label(op.label(l.0))
                                .on_change(cx.listener(move |s, v, _, cx| {
                                    s.update_options(id, cx, |o| o.enabled = *v)
                                })),
                        )
                    }),
            );
        if settings
            && (op.parameter()
                || op.age()
                || op.project(&opts.value)
                || op.broad()
                || id == Op::Pip)
        {
            body = body.child(self.controls(op, tool, cx))
        }
        if id == Op::Pip && !settings {
            body = body.child(ui::info(l.pip_shared(), cx));
        }
        let run = (!settings).then(|| {
            ui::icon(
                ("run-op", key),
                Glyph::BrushCleaning,
                format!("{} · {}", l.clean(), op.label(l.0)),
            )
            .disabled(!ready || self.preparing)
            .on_click(cx.listener(move |s, _, _, cx| s.prepare_tools(None, Some(id), false, cx)))
        });
        if let Some(cmd) = command {
            if op.project(&opts.value) && !settings {
                body = body.child(l.project_note())
            }
            if id == Op::Volumes {
                body.child(
                    h_flex()
                        .child(div().flex_1().child(format!(
                            "{} <name> · {}",
                            cmd.display(),
                            l.first()
                        )))
                        .children(run),
                )
            } else {
                body.child(command_line(&cmd, l, run, cx))
            }
        } else if tool.is_some_and(|t| t.supports(id))
            && op.project(&opts.value)
            && (opts.project.is_none() || id == Op::Gradle)
        {
            body.when(!settings || opts.project.is_some(), |d| {
                d.child(ui::note(l.choose_project(), cx))
            })
        } else {
            let message = if id == Op::Pip && !opts.value.is_empty() {
                format!("{} · {}", l.python_missing(), opts.value)
            } else {
                format!("{} {} · {}", op.program, op.args, l.unavailable())
            };
            body.child(ui::note(message, cx))
        }
    }
    fn tool_disclosure(
        &self,
        name: &'static str,
        title: String,
        expanded: bool,
        checking: bool,
        cx: &Context<Self>,
    ) -> Button {
        let l = self.text();
        let t = cx.theme();
        Button::new(name)
            .custom(
                gpui_kit::component::button::ButtonCustomVariant::new(cx)
                    .foreground(if expanded {
                        t.sidebar_accent_foreground
                    } else {
                        t.foreground
                    })
                    .hover_foreground(t.sidebar_accent_foreground),
            )
            .flex_1()
            .min_w_0()
            .h(px(40.))
            .disabled(checking)
            .aria_expanded(expanded)
            .accessibility_label(name)
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_3()
                    .child(
                        Icon::new(if expanded {
                            Glyph::ChevronDown
                        } else {
                            Glyph::ChevronRight
                        })
                        .with_size(px(18.))
                        .text_color(if expanded {
                            t.sidebar_accent_foreground
                        } else {
                            t.muted_foreground
                        }),
                    )
                    .child(
                        div()
                            .min_w(px(96.))
                            .group_hover("tool-row", |s| s.text_color(t.sidebar_accent_foreground))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name),
                    )
                    .when(checking, |d| d.child(Spinner::new().small()))
                    .child(ui::note(title.clone(), cx).min_w_0().flex_1().truncate()),
            )
            .tooltip(format!("{} · {}", l.expand(), title))
            .on_click(cx.listener(move |s, _, _, cx| {
                let expanded = if s.page == Page::ToolSettings {
                    &mut s.tools.settings_expanded
                } else {
                    &mut s.tools.expanded
                };
                if !expanded.remove(name) {
                    expanded.insert(name);
                }
                cx.notify()
            }))
    }
    fn tool_row(&self, name: &'static str, settings: bool, cx: &Context<Self>) -> Div {
        let l = self.text();
        let checking = self.tools.discovery.pending.contains(name);
        let tool = self.tools.discovery.found.get(name).filter(|_| !checking);
        let ready = tool.is_some_and(Tool::ready);
        let expanded = if settings {
            &self.tools.settings_expanded
        } else {
            &self.tools.expanded
        }
        .contains(name);
        let t = cx.theme();
        let python = tool
            .filter(|_| name == "pip")
            .and_then(|t| t.interpreter(&self.config.tools.get(Op::Pip).value));
        let can_run = ready
            && match name {
                "pip" => python.is_some(),
                "Gradle" => {
                    tool.is_some_and(|t| t.gradle_configured(&self.config.tools.get(Op::Gradle)))
                }
                _ => true,
            };
        let title = if checking {
            l.checking().to_owned()
        } else if let Some(program) = tool {
            if !ready {
                l.local_only().to_string()
            } else if name == "pip" {
                python.map_or_else(|| l.python_missing().into(), |py| py.version.clone())
            } else if program.gradle_selection().is_some() {
                program.version.trim_start_matches("Gradle ").to_owned()
            } else {
                program.version.clone()
            }
        } else {
            l.not_detected().to_owned()
        };
        let visible = !self.config.tools.hidden.contains(name);
        let selected = self.config.tools.selected.contains(name);
        let toggle = || {
            cx.listener(move |s, v: &bool, _, cx| {
                let mut c = s.config.clone();
                let set = if settings {
                    &mut c.tools.hidden
                } else {
                    &mut c.tools.selected
                };
                if *v != settings {
                    set.insert(name.into());
                } else {
                    set.remove(name);
                }
                s.save(c, cx);
            })
        };
        let mut row = v_flex().flex_shrink_0().child(
            h_flex()
                .group("tool-row")
                .min_h(px(59.))
                .gap_3()
                .px_5()
                .py_2()
                .border_b_1()
                .border_color(t.border)
                .when(expanded, |d| d.bg(t.list_hover))
                .when(!expanded, |d| d.hover(|d| d.bg(t.list_hover)))
                .when(!settings, |d| {
                    d.child(
                        Checkbox::new(SharedString::from(format!("tool-{name}")))
                            .accessibility_label(format!("{} · {name}", l.select_tool()))
                            .checked(selected)
                            .disabled(self.preparing || checking || (!can_run && !selected))
                            .on_change(toggle()),
                    )
                })
                .child(self.tool_disclosure(name, title, expanded, checking, cx))
                .when(settings, |d| {
                    d.child(ui::note(
                        if visible {
                            l.visible()
                        } else {
                            l.hidden_tool()
                        },
                        cx,
                    ))
                    .child(
                        Switch::new(SharedString::from(format!("visibility-{name}")))
                            .accessibility_label(format!("{} · {name}", l.visible()))
                            .checked(visible)
                            .on_change(toggle()),
                    )
                })
                .when(!settings, |d| {
                    d.child(
                        ui::icon(
                            SharedString::from(format!("gear-{name}")),
                            Glyph::Settings,
                            format!("{} · {name}", l.settings()),
                        )
                        .disabled(self.preparing || checking)
                        .on_click(cx.listener(move |s, _, _, cx| s.tool_settings(Some(name), cx))),
                    )
                    .child(
                        Button::new(SharedString::from(format!("clean-{name}")))
                            .label(l.clean())
                            .disabled(!can_run || self.preparing || !self.has_commands(Some(name)))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.prepare_tools(Some(name), None, false, cx)
                            })),
                    )
                }),
        );
        if name == "Docker" && !checking && !ready && self.tools.discovery.desktop {
            row = row.child(
                h_flex().px_5().py_2().child(
                    Button::new("start-docker")
                        .label(l.start_docker())
                        .on_click(|_, _, cx| cx.open_url("file:///Applications/Docker.app")),
                ),
            )
        }
        if expanded && !checking {
            row = row.children(
                CATALOG
                    .iter()
                    .filter(|op| op.tool == name)
                    .map(|op| self.operation(op, tool, settings, cx)),
            );
        }
        row
    }
    pub(super) fn tool_screen(&self, cx: &Context<Self>) -> Div {
        if let Some(review) = &self.tools.review {
            return self.review_commands(review, cx);
        }
        let settings = self.page == Page::ToolSettings;
        let l = self.text();
        let mut names = tools::catalog_tools()
            .map(|op| op.tool)
            .filter(|name| {
                settings
                    || (!self.config.tools.hidden.contains(*name)
                        && (self.tools.discovery.found.contains_key(name)
                            || (!self.tools.discovery.loaded
                                && self.tools.discovery.pending.contains(name))))
            })
            .collect::<Vec<_>>();
        if settings && let Some(focus) = self.tools.focus {
            names.sort_by_key(|name| *name != focus);
        }
        let pending = &self.tools.discovery.pending;
        let busy = self.preparing || !pending.is_empty();
        let show_progress = self.preparing
            || (!pending.is_empty() && !names.iter().any(|name| pending.contains(name)));
        let bulk_disabled = settings || self.preparing || !self.has_commands(None);
        v_flex()
            .flex_1()
            .min_h_0()
            .child(
                h_flex()
                    .gap_2()
                    .px_5()
                    .py_3()
                    .bg(cx.theme().muted)
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        ui::info(
                            if settings {
                                l.tool_hint()
                            } else {
                                l.tool_note()
                            },
                            cx,
                        )
                        .flex_1()
                        .flex_shrink_1()
                        .min_w_0(),
                    )
                    .when(show_progress, |d| d.child(Spinner::new()))
                    .child(
                        ui::icon("detect", Glyph::RefreshCw, l.rescan())
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, _, cx| s.detect(cx))),
                    ),
            )
            .child(
                v_flex()
                    .id(if settings { "tools-settings" } else { "tools" })
                    .when(!settings, |d| d.track_scroll(&self.tools.list_scroll))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .when(names.is_empty() && !busy, |d| {
                        d.child(ui::empty(Glyph::Wrench, l.not_detected(), cx))
                    })
                    .children(
                        names
                            .into_iter()
                            .map(|name| self.tool_row(name, settings, cx)),
                    ),
            )
            .child(
                ui::footer(cx)
                    .justify_end()
                    .when(settings, |d| {
                        d.child(Button::new("back").primary().label(l.done()).on_click(
                            cx.listener(|s, _, _, cx| {
                                if s.save_tool_input(cx) {
                                    s.leave_tool_settings(cx)
                                }
                            }),
                        ))
                    })
                    .when(!settings, |d| {
                        d.child(self.preview_toggle(cx))
                            .child(div().flex_1())
                            .child(
                                Button::new("inspect")
                                    .ghost()
                                    .icon(Icon::new(Glyph::Eye))
                                    .label(l.preview())
                                    .disabled(bulk_disabled)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.prepare_tools(None, None, true, cx)
                                    })),
                            )
                            .child(
                                Button::new("run-tools")
                                    .danger()
                                    .label(l.clean())
                                    .disabled(bulk_disabled)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.prepare_tools(None, None, false, cx)
                                    })),
                            )
                    }),
            )
    }
    fn chosen_operations<'a>(
        &'a self,
        name: Option<&'a str>,
        id: Option<Op>,
    ) -> impl Iterator<Item = &'static Operation> + 'a {
        CATALOG.iter().filter(move |op| {
            if self.config.tools.hidden.contains(op.tool) {
                return false;
            }
            if let Some(id) = id {
                return id == op.id;
            }
            name.map_or_else(
                || self.config.tools.selected.contains(op.tool),
                |n| n == op.tool,
            ) && self.enabled(op.id)
        })
    }

    fn has_commands(&self, name: Option<&str>) -> bool {
        let discovery = &self.tools.discovery;
        let mut available = false;
        for op in self.chosen_operations(name, None) {
            if discovery.pending.contains(op.tool) {
                return false;
            }
            if !available && let Some(tool) = discovery.found.get(op.tool).filter(|t| t.ready()) {
                available = tools::compose(tool, op, &self.config.tools.get(op.id)).is_ok();
            }
        }
        available
    }

    fn prepare_tools(
        &mut self,
        tool: Option<&str>,
        id: Option<Op>,
        force: bool,
        cx: &mut Context<Self>,
    ) {
        if self.preparing || self.run.busy() {
            return;
        }
        let mut cmds = vec![];
        let mut issue = None;
        for op in self.chosen_operations(tool, id) {
            if self.tools.discovery.pending.contains(op.tool) {
                return;
            }
            let Some(program) = self
                .tools
                .discovery
                .found
                .get(op.tool)
                .filter(|t| t.ready())
            else {
                continue;
            };
            match tools::compose(program, op, &self.config.tools.get(op.id)) {
                Ok(cmd) => cmds.push(cmd),
                Err(_) => {
                    let message = if op.id == Op::Gradle {
                        self.text().choose_project()
                    } else if op.id == Op::Pip {
                        self.text().python_missing()
                    } else {
                        self.text().unavailable()
                    };
                    issue = Some(format!(
                        "{} · {} · {message}",
                        op.tool,
                        op.label(self.config.language)
                    ));
                    break;
                }
            }
        }
        if let Some(message) = issue {
            self.error = Some(message);
            cx.notify();
            return;
        }
        if cmds.is_empty() {
            self.error = Some(self.text().choose().into());
            cx.notify();
            return;
        }
        self.prepare_commands(cmds, force, cx)
    }

    pub(super) fn prepare_commands(
        &mut self,
        cmds: Vec<Command>,
        force: bool,
        cx: &mut Context<Self>,
    ) {
        self.error = None;
        let preview = force || self.config.preview || cmds.iter().any(|c| c.op == Op::Volumes);
        let revision = self.revision;
        self.preparing = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { tools::prepare(cmds, preview) })
                .await;
            this.update(cx, |s, cx| {
                s.preparing = false;
                cx.notify();
                if s.page != Page::Tools || revision != s.revision || s.run.busy() {
                    return;
                }
                match result {
                    Ok(review) if preview => {
                        s.tools.volumes.clear();
                        s.tools.review = Some(review)
                    }
                    Ok(review) => s.execute_tools(review.commands, cx),
                    Err(e) => s.error = Some(e.to_string()),
                }
            })
            .ok();
        })
        .detach()
    }
    pub(super) fn execute_tools(&mut self, commands: Vec<Command>, cx: &mut Context<Self>) {
        if commands.is_empty() || self.run.active.is_some() {
            return;
        }
        let Some((dir, revision)) = self
            .store
            .as_ref()
            .and_then(|s| s.revision().ok().map(|rev| (s.dir.clone(), rev)))
        else {
            self.error = Some(self.text().stale().into());
            cx.notify();
            return;
        };
        self.revision += 1;
        self.start_job(
            commands.len(),
            move |control| {
                let (summary, retry, output) =
                    tools::execute_checked(commands, control, || revision.current(&dir));
                (summary, None, retry, output)
            },
            cx,
        )
    }
    fn review_commands(&self, review: &tools::Review, cx: &Context<Self>) -> Div {
        let l = self.text();
        let any = review.commands.iter().any(|c| {
            c.volume()
                .is_none_or(|name| self.tools.volumes.contains(name))
        });
        let count = review.commands.iter().filter_map(Command::volume).count();
        v_flex()
            .flex_1()
            .min_h_0()
            .child(
                v_flex()
                    .flex_shrink_0()
                    .gap_2()
                    .px_5()
                    .py_3()
                    .bg(cx.theme().muted)
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(ui::info(l.tool_note(), cx))
                    .child(ui::note(l.estimate(), cx)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .gap_2()
                    .p_5()
                    .when(review.inspection.is_empty(), |d| d.child(l.unknown_size()))
                    .when(review.volumes && count == 0, |d| d.child(l.no_volumes()))
                    .when(count > 0, |d| {
                        d.child(
                            Checkbox::new("select-all-volumes")
                                .checked(self.tools.volumes.len() == count)
                                .label(l.select_all())
                                .on_change(cx.listener(|s, v, _, cx| {
                                    s.tools.volumes.clear();
                                    if *v && let Some(r) = &s.tools.review {
                                        s.tools.volumes.extend(
                                            r.commands
                                                .iter()
                                                .filter_map(Command::volume)
                                                .map(str::to_owned),
                                        )
                                    }
                                    cx.notify()
                                })),
                        )
                    })
                    .child(
                        v_flex()
                            .id("review-commands")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .gap_2()
                            .children(review.commands.iter().map(|cmd| {
                                let mut row = v_flex().flex_shrink_0().gap_1();
                                if let Some(v) = cmd.volume() {
                                    let name = v.to_owned();
                                    row = row.child(
                                        Checkbox::new(SharedString::from(format!("volume-{name}")))
                                            .label(name.clone())
                                            .checked(self.tools.volumes.contains(&name))
                                            .on_change(cx.listener(move |s, v, _, cx| {
                                                if *v {
                                                    s.tools.volumes.insert(name.clone());
                                                } else {
                                                    s.tools.volumes.remove(&name);
                                                }
                                                cx.notify()
                                            })),
                                    )
                                }
                                if cmd.cwd() != Path::new("/") {
                                    row = row.child(l.project_note())
                                }
                                row.child(command_line(cmd, l, None, cx))
                            }))
                            .when(!review.inspection.is_empty(), |d| {
                                d.child(ui::heading(l.inspect()).mt_3())
                                    .child(ui::output(review.inspection.clone(), cx))
                            }),
                    ),
            )
            .child(
                ui::footer(cx)
                    .justify_end()
                    .child(
                        Button::new("cancel")
                            .label(l.cancel())
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.tools.review = None;
                                cx.notify()
                            })),
                    )
                    .child(
                        Button::new("execute")
                            .danger()
                            .label(l.clean())
                            .disabled(!any)
                            .on_click(cx.listener(|s, _, _, cx| {
                                if let Some(mut r) = s.tools.review.take() {
                                    r.commands.retain(|c| {
                                        c.volume().is_none_or(|v| s.tools.volumes.contains(v))
                                    });
                                    s.execute_tools(r.commands, cx)
                                }
                            })),
                    ),
            )
    }
}
