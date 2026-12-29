use super::*;
use gpui_kit::component::spinner::Spinner;
use tools::{CATALOG, Command, Op, Operation, Options, Tool};
#[derive(Default)]
pub(super) struct State {
    pub loaded: bool,
    focus: Option<&'static str>,
    detecting: bool,
    desktop: bool,
    found: tools::Detected,
    expanded: HashSet<&'static str>,
    session: HashMap<Op, bool>,
    pub input: Option<(Op, bool, Entity<InputState>)>,
    pub review: Option<tools::Review>,
    volumes: HashSet<String>,
    pub retry: Vec<Command>,
}

fn command_line(cmd: &Command, l: Text, cx: &App) -> Div {
    let text = cmd.display();
    let key = SharedString::from(format!("copy-{text}"));
    h_flex()
        .gap_2()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(text.clone()),
        )
        .child(
            Button::new(key)
                .small()
                .ghost()
                .label(l.copy())
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))
                }),
        )
}
impl Workspace {
    pub(super) fn detect(&mut self, cx: &mut Context<Self>) {
        if self.tools.detecting {
            return;
        }
        self.tools.detecting = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (found, desktop) = cx
                .background_spawn(async {
                    (
                        tools::discover(),
                        Path::new("/Applications/Docker.app").is_dir(),
                    )
                })
                .await;
            this.update(cx, |s, cx| {
                s.tools.loaded = true;
                s.tools.detecting = false;
                s.tools.found = found;
                s.tools.desktop = desktop;
                cx.notify()
            })
            .ok();
        })
        .detach()
    }
    pub(super) fn tool_settings(&mut self, name: Option<&'static str>, cx: &mut Context<Self>) {
        self.page = Page::ToolSettings;
        self.tools.focus = name;
        self.tools.expanded = name.into_iter().collect();
        self.tools.input = None;
        if !self.tools.loaded {
            self.detect(cx)
        }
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
        change(&mut opts);
        config.tools.options.insert(id, opts);
        if self.save(config, cx) {
            self.tools.input = None;
            self.tools.session.remove(&id);
        }
    }
    fn enabled(&self, id: Op) -> bool {
        self.tools
            .session
            .get(&id)
            .copied()
            .unwrap_or_else(|| self.config.tools.get(id).enabled)
    }
    fn configure(&mut self, id: Op, age: bool, w: &mut Window, cx: &mut Context<Self>) {
        let options = self.config.tools.get(id);
        let initial = if age {
            options.days.map(|v| v.to_string()).unwrap_or_default()
        } else {
            options.value
        };
        self.tools.input = Some((
            id,
            age,
            cx.new(|cx| InputState::new(w, cx).default_value(initial)),
        ));
        cx.notify()
    }
    fn pick_project(&mut self, id: Op, cx: &mut Context<Self>) {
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
                    s.update_options(id, cx, |o| o.project = Some(project))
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
        let mut body = v_flex().gap_2();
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
            body = body.child(label).child(
                h_flex()
                    .flex_wrap()
                    .gap_1()
                    .children([0, 7, 14, 30, 60, 90].map(|days| {
                        let value = (days != 0).then_some(days);
                        Button::new(SharedString::from(format!("age-{key}-{days}")))
                            .small()
                            .label(if days == 0 {
                                l.any().into()
                            } else {
                                days.to_string()
                            })
                            .when(opts.days == value, |b| b.primary())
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
                        Button::new(SharedString::from(format!("scope-{key}-{v}")))
                            .small()
                            .label(v.clone())
                            .when(opts.value == v, |b| b.primary())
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
                        .child(
                            Button::new(("param", key))
                                .small()
                                .label(l.edit())
                                .on_click(
                                    cx.listener(move |s, _, w, cx| s.configure(id, false, w, cx)),
                                ),
                        ),
                )
            }
        }
        if let Some((edit, age, input)) = &self.tools.input
            && *edit == id
        {
            let age = *age;
            let field = input.clone();
            body =
                body.child(
                    h_flex()
                        .gap_2()
                        .child(div().flex_1().child(Input::new(input)))
                        .child(
                            Button::new("param-save")
                                .label(l.save())
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    let v = field.read(cx).value().trim().to_owned();
                                    if age {
                                        if let Ok(days) = v.parse::<u32>()
                                            && days > 0
                                        {
                                            s.update_options(id, cx, |o| o.days = Some(days))
                                        } else {
                                            s.error = Some(l.invalid_age().into());
                                            cx.notify()
                                        }
                                    } else {
                                        s.update_options(id, cx, |o| o.value = v)
                                    }
                                })),
                        )
                        .child(Button::new("param-cancel").label(l.cancel()).on_click(
                            cx.listener(|s, _, _, cx| {
                                s.tools.input = None;
                                cx.notify()
                            }),
                        )),
                )
        }
        if op.project(&opts.value) {
            body = body.child(l.project_note()).child(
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
        let mut body = v_flex()
            .flex_shrink_0()
            .gap_2()
            .px_4()
            .py_3()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Checkbox::new(("operation", key))
                            .checked(if settings {
                                opts.enabled
                            } else {
                                self.enabled(id)
                            })
                            .disabled(self.preparing || (!settings && !ready))
                            .on_change(cx.listener(move |s, v, _, cx| {
                                if settings {
                                    s.update_options(id, cx, |o| o.enabled = *v)
                                } else {
                                    s.tools.session.insert(id, *v);
                                    cx.notify()
                                }
                            })),
                    )
                    .child(div().min_w_0().flex_1().child(op.label(l.0)))
                    .when(settings, |d| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(if opts.enabled {
                                    l.default_on()
                                } else {
                                    l.default_off()
                                }),
                        )
                    })
                    .when(!settings, |d| {
                        d.child(
                            Button::new(("run-op", key))
                                .small()
                                .label(l.clean())
                                .disabled(!ready || self.preparing)
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.prepare_tools(None, Some(id), false, cx)
                                })),
                        )
                    }),
            );
        if settings {
            body = body.child(self.controls(op, tool, cx))
        }
        if let Some(cmd) = command {
            if op.project(&opts.value) && !settings {
                body = body
                    .child(l.project_note())
                    .child(cmd.cwd().display().to_string())
            }
            if id == Op::Volumes {
                body.child(format!("{} <name> · {}", cmd.display(), l.first()))
            } else {
                body.child(command_line(&cmd, l, cx))
            }
        } else {
            body.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("{} {} · {}", op.program, op.args, l.unavailable())),
            )
        }
    }
    fn tool_row(&self, name: &'static str, settings: bool, cx: &Context<Self>) -> Div {
        let l = self.text();
        let tool = self.tools.found.get(name);
        let ready = tool.is_some_and(Tool::ready);
        let expanded = self.tools.expanded.contains(name);
        let text = if let Some(t) = tool {
            if ready {
                t.version.as_str()
            } else {
                l.local_only()
            }
        } else {
            l.not_detected()
        };
        let mut row = v_flex().flex_shrink_0().gap_1().child(
            h_flex()
                .gap_2()
                .px_3()
                .py_2()
                .bg(cx.theme().muted)
                .child(
                    Checkbox::new(SharedString::from(format!("tool-{name}")))
                        .checked(if settings {
                            !self.config.tools.hidden.contains(name)
                        } else {
                            self.config.tools.selected.contains(name)
                        })
                        .disabled(self.preparing || (!settings && !ready))
                        .on_change(cx.listener(move |s, v, _, cx| {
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
                        })),
                )
                .child(
                    Button::new(name)
                        .ghost()
                        .label(format!("{} {name}", if expanded { "▾" } else { "▸" }))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if !s.tools.expanded.remove(name) {
                                s.tools.expanded.insert(name);
                            }
                            cx.notify()
                        })),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(text.to_owned()),
                )
                .when(settings, |d| {
                    d.child(
                        div()
                            .text_xs()
                            .child(if self.config.tools.hidden.contains(name) {
                                l.hidden_tool()
                            } else {
                                l.visible()
                            }),
                    )
                })
                .when(!settings, |d| {
                    d.child(
                        Button::new(SharedString::from(format!("gear-{name}")))
                            .ghost()
                            .small()
                            .icon(Icon::new(Glyph::Settings))
                            .disabled(self.preparing)
                            .tooltip(format!("{} · {}", l.settings(), name))
                            .on_click(
                                cx.listener(move |s, _, _, cx| s.tool_settings(Some(name), cx)),
                            ),
                    )
                    .child(
                        Button::new(SharedString::from(format!("clean-{name}")))
                            .label(l.clean())
                            .disabled(!ready || self.preparing)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.prepare_tools(Some(name), None, false, cx)
                            })),
                    )
                }),
        );
        if name == "Docker" && !ready && self.tools.desktop {
            row = row.child(
                h_flex().child(
                    Button::new("start-docker")
                        .label(l.start_docker())
                        .on_click(|_, _, cx| cx.open_url("file:///Applications/Docker.app")),
                ),
            )
        }
        if expanded {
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
        let mut unique = HashSet::new();
        let mut names = CATALOG
            .iter()
            .map(|op| op.tool)
            .filter(|name| {
                unique.insert(*name)
                    && (settings
                        || self.tools.found.contains_key(name)
                            && !self.config.tools.hidden.contains(*name))
            })
            .collect::<Vec<_>>();
        if settings && let Some(focus) = self.tools.focus {
            names.sort_by_key(|name| *name != focus);
        }
        let busy = self.preparing || self.tools.detecting;
        v_flex()
            .flex_1()
            .min_h_0()
            .child(
                h_flex()
                    .gap_2()
                    .p_4()
                    .child(div().min_w_0().flex_1().text_sm().child(l.tool_note()))
                    .when(busy, |d| d.child(Spinner::new()))
                    .child(
                        Button::new("detect")
                            .label(l.rescan())
                            .disabled(busy)
                            .on_click(cx.listener(|s, _, _, cx| s.detect(cx))),
                    ),
            )
            .child(
                v_flex()
                    .id(if settings { "tools-settings" } else { "tools" })
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap_1()
                    .when(names.is_empty() && !busy, |d| {
                        d.child(div().p_5().child(l.not_detected()))
                    })
                    .children(
                        names
                            .into_iter()
                            .map(|name| self.tool_row(name, settings, cx)),
                    ),
            )
            .child(
                h_flex()
                    .p_4()
                    .gap_2()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .when(settings, |d| {
                        d.child(Button::new("back").label(l.done()).on_click(cx.listener(
                            |s, _, _, cx| {
                                s.page = Page::Tools;
                                cx.notify()
                            },
                        )))
                    })
                    .when(!settings, |d| {
                        d.child(self.preview_toggle(cx))
                            .child(div().flex_1())
                            .child(
                                Button::new("inspect")
                                    .label(l.preview())
                                    .disabled(busy)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.prepare_tools(None, None, true, cx)
                                    })),
                            )
                            .child(
                                Button::new("run-tools")
                                    .danger()
                                    .label(l.clean())
                                    .disabled(busy)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.prepare_tools(None, None, false, cx)
                                    })),
                            )
                    }),
            )
    }
    fn prepare_tools(
        &mut self,
        tool: Option<&str>,
        id: Option<Op>,
        force: bool,
        cx: &mut Context<Self>,
    ) {
        if self.preparing || self.run.busy() || self.tools.detecting {
            return;
        }
        let mut cmds = vec![];
        for op in CATALOG {
            let Some(program) = self.tools.found.get(op.tool) else {
                continue;
            };
            if !program.ready() || self.config.tools.hidden.contains(op.tool) {
                continue;
            }
            if !id.map_or_else(
                || {
                    tool.map_or_else(
                        || self.config.tools.selected.contains(op.tool),
                        |name| name == op.tool,
                    ) && self.enabled(op.id)
                },
                |id| id == op.id,
            ) {
                continue;
            }
            match tools::compose(program, op, &self.config.tools.get(op.id)) {
                Ok(cmd) => cmds.push(cmd),
                Err(_) => {
                    self.error = Some(format!(
                        "{} · {}",
                        op.label(self.config.language),
                        self.text().unavailable()
                    ));
                    cx.notify();
                    return;
                }
            }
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
            .p_4()
            .gap_3()
            .child(l.tool_note())
            .child(l.estimate())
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
                            row = row
                                .child(l.project_note())
                                .child(cmd.cwd().display().to_string())
                        }
                        row.child(command_line(cmd, l, cx))
                    }))
                    .child(div().text_sm().child(review.inspection.clone())),
            )
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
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
