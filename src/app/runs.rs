use super::*;

#[derive(Default)]
pub(super) struct Run {
    pub active: Option<(Arc<Control>, usize)>,
    pub closing: bool,
    retried: bool,
    pub quit: bool,
    pub result: Option<Summary>,
    pub history: Vec<Summary>,
    pub pending: Option<Plan>,
    pub retry: Option<Plan>,
    pub output: String,
}
impl Run {
    pub fn busy(&self) -> bool {
        self.active.is_some() || self.pending.is_some() || self.result.is_some()
    }
}
pub(super) fn notice(plan: &Plan, selection: &Selection, l: Text, cx: &App) -> Div {
    let t = cx.theme();
    let mut body = v_flex().flex_shrink_0();
    if !selection.drives.is_empty() || !plan.warnings.is_empty() {
        let mut warnings = v_flex()
            .id("drive-warnings")
            .max_h(px(86.))
            .overflow_y_scroll();
        if !selection.drives.is_empty() {
            let names = selection
                .drives
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(", ");
            warnings =
                warnings.child(ui::alert(l.external().replace("{}", &names), cx).items_start());
        }
        if !plan.warnings.is_empty() {
            warnings = warnings.child(
                ui::alert(
                    format!(
                        "{} · {}\n{}",
                        l.unknown(),
                        plan.warnings.len(),
                        plan.warnings.join("\n")
                    ),
                    cx,
                )
                .items_start(),
            );
        }
        body = body.child(warnings);
    }
    body.child(
        h_flex()
            .gap_5()
            .px_5()
            .py_3()
            .bg(t.muted)
            .border_y_1()
            .border_color(t.border)
            .child(ui::metric(
                Glyph::Trash,
                l.trash(),
                bytes(selection.trash_bytes),
                if selection.trash_count > 0 {
                    t.sidebar_accent_foreground
                } else {
                    t.muted_foreground
                },
                cx,
            ))
            .child(div().w(px(1.)).h(px(36.)).bg(t.border))
            .child(ui::metric(
                Glyph::Eraser,
                l.delete(),
                bytes(selection.delete_bytes),
                if selection.delete_count > 0 {
                    t.danger
                } else {
                    t.muted_foreground
                },
                cx,
            )),
    )
}

impl Workspace {
    pub(super) fn submit(
        &mut self,
        mut plan: Plan,
        reviewed: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.run.active.is_some()
            || self.pending.is_some()
            || self.editor.is_some()
            || self.run.pending.is_some()
        {
            return false;
        }
        let Some(store) = &self.store else {
            return false;
        };
        if let Err(e) = plan.bind(store) {
            self.error = Some(e.to_string());
            cx.notify();
            return false;
        }
        let announced = self.selected_drives();
        let undisclosed = plan.drives().iter().any(|drive| {
            self.page != Page::Folders || self.run.retried || !announced.contains(drive)
        });
        if !reviewed
            && (undisclosed
                || self.config.permanent && !self.config.consent
                || !plan.warnings.is_empty())
        {
            self.run.pending = Some(plan);
            cx.notify();
            return true;
        }
        let count = plan.count();
        let ids = plan
            .rows
            .iter()
            .filter(|r| r.checked)
            .map(|r| r.id)
            .collect::<HashSet<_>>();
        self.stale.extend(ids);
        self.revision += 1;
        self.run.retry = None;
        self.run.output.clear();
        self.start_job(
            count,
            move |control| {
                let (result, retry) = plan.run(&Mac, control, true);
                (
                    result,
                    (retry.count() > 0).then_some(retry),
                    vec![],
                    String::new(),
                )
            },
            cx,
        );
        true
    }
    pub(super) fn start_job(
        &mut self,
        count: usize,
        work: impl FnOnce(&Control) -> (Summary, Option<Plan>, Vec<tools::Command>, String)
        + Send
        + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.run.active.is_some() {
            return;
        }
        let Some(store) = &self.store else { return };
        let dir = store.dir.clone();
        let control = Arc::new(Control::default());
        self.run.closing = false;
        self.run.quit = false;
        self.run.active = Some((control.clone(), count));
        self.run.result = None;
        self.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let ((result, retry, commands, output), records) = cx
                .background_spawn(async move {
                    let report = work(&control);
                    let records = history::record(&dir, Some(&report.0));
                    (report, records)
                })
                .await;
            this.update(cx, |s, cx| {
                s.run.active = None;
                s.run.closing = false;
                s.run.result = Some(result);
                s.run.retry = retry;
                s.tools.retry = commands;
                s.run.output = output;
                match records {
                    Ok(rows) => s.run.history = rows,
                    Err(e) => s.error = Some(e.to_string()),
                }
                if s.run.quit {
                    cx.quit()
                }
                cx.notify()
            })
            .ok();
        })
        .detach();
    }
    pub(super) fn clear_history(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        ui::icon("clear-history", Glyph::Trash, self.text().clear())
            .disabled(self.run.history.is_empty())
            .on_click(cx.listener(|s, _, _, cx| {
                if let Some(store) = &s.store {
                    match history::record(&store.dir, None) {
                        Ok(v) => s.run.history = v,
                        Err(e) => s.error = Some(e.to_string()),
                    }
                    cx.notify()
                }
            }))
    }
    fn report(&self, r: &Summary, cx: &App) -> Div {
        let l = self.text();
        let t = cx.theme();
        let (status, icon, color) = if r.stopped {
            (l.stopped(), Glyph::Ban, t.muted_foreground)
        } else if r.failed > 0 {
            (l.failed(), Glyph::CircleAlert, t.danger)
        } else if r.skipped > 0 {
            (l.skipped(), Glyph::Info, t.muted_foreground)
        } else if !r.errors.is_empty() {
            (l.warnings(), Glyph::CircleAlert, t.muted_foreground)
        } else {
            (l.done(), Glyph::CircleCheck, t.sidebar_accent_foreground)
        };
        let mut body = v_flex()
            .flex_shrink_0()
            .py_4()
            .gap_3()
            .child(
                h_flex()
                    .gap_3()
                    .when(self.run.result.is_some(), |d| d.child(ghost(40., cx)))
                    .child(
                        v_flex()
                            .min_w_0()
                            .flex_1()
                            .gap_1()
                            .child(ui::heading(r.targets.join(", ")))
                            .child(ui::note(
                                format!(
                                    "{}  ·  {:.2} {}",
                                    r.started.replace('T', " "),
                                    r.duration_ms as f64 / 1000.,
                                    l.seconds()
                                ),
                                cx,
                            )),
                    )
                    .child(
                        h_flex()
                            .flex_shrink_0()
                            .gap_1p5()
                            .text_color(color)
                            .text_size(px(13.))
                            .child(Icon::new(icon).small())
                            .child(status),
                    ),
            )
            .child(
                h_flex().flex_wrap().gap_4().children(
                    [
                        (l.processed(), r.processed),
                        (l.skipped(), r.skipped),
                        (l.failed(), r.failed),
                    ]
                    .map(|(key, n)| {
                        h_flex()
                            .gap_2()
                            .child(ui::note(key, cx))
                            .child(ui::heading(n.to_string()))
                    }),
                ),
            );
        if !r.tools {
            body = body
                .child(
                    h_flex()
                        .p_3()
                        .rounded_md()
                        .gap_3()
                        .bg(t.muted)
                        .child(ui::metric(
                            Glyph::Trash,
                            l.moved(),
                            format!("{} ({})", bytes(r.moved), r.trash_count),
                            if r.trash_count > 0 {
                                t.sidebar_accent_foreground
                            } else {
                                t.muted_foreground
                            },
                            cx,
                        ))
                        .child(ui::metric(
                            Glyph::Eraser,
                            l.deleted(),
                            format!("{} ({})", bytes(r.deleted), r.delete_count),
                            if r.delete_count > 0 {
                                t.danger
                            } else {
                                t.muted_foreground
                            },
                            cx,
                        )),
                )
                .when(r.trash_count > 0 && self.run.result.is_some(), |d| {
                    d.child(ui::info(l.trash_note(), cx))
                });
        }
        body.children(
            r.reclaimed
                .iter()
                .map(|size| format!("{} {size}", l.reclaimed())),
        )
        .children(r.errors.iter().map(|e| {
            ui::alert(
                if e.starts_with('/') && !e.contains(" — ") {
                    format!("{} · {e}", l.blocked())
                } else if let Some((name, reason)) = e.split_once(" — ") {
                    format!("{name} · {}", l.describe(reason))
                } else if r.tools
                    && let Some(op) = tools::CATALOG
                        .iter()
                        .find(|op| format!("{} · {:?}", op.tool, op.id) == *e)
                {
                    format!("{} · {} — {}", op.tool, op.label(l.0), l.command_failed())
                } else {
                    e.clone()
                },
                cx,
            )
            .rounded_md()
        }))
    }
    pub(super) fn history_view(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let l = self.text();
        v_flex()
            .flex_1()
            .min_h_0()
            .when(self.run.history.is_empty(), |d| {
                d.child(
                    ui::empty(Glyph::Clock, l.nohistory(), cx).child(ui::note(l.record_hint(), cx)),
                )
            })
            .when(!self.run.history.is_empty(), |d| {
                d.child(
                    v_flex()
                        .id("records")
                        .flex_1()
                        .min_h_0()
                        .px_5()
                        .overflow_y_scroll()
                        .children(self.run.history.iter().map(|r| {
                            self.report(r, cx)
                                .border_b_1()
                                .border_color(cx.theme().border)
                        })),
                )
            })
    }
    pub(super) fn run_view(&self, w: &mut Window, cx: &Context<Self>) -> Div {
        let l = self.text();
        let mut body = v_flex().flex_1().min_h_0();
        if let Some((control, count)) = &self.run.active {
            w.request_animation_frame();
            let done = control.completed();
            let progress = v_flex()
                .flex_1()
                .min_h_0()
                .p_5()
                .gap_4()
                .child(
                    h_flex()
                        .gap_3()
                        .child(ghost(42., cx))
                        .child(ui::heading(format!(
                            "{} {} / {}",
                            l.processed(),
                            done,
                            count
                        )))
                        .when(self.page == Page::Tools, |d| {
                            d.child(gpui_kit::component::spinner::Spinner::new())
                        }),
                )
                .when(self.page != Page::Tools && *count > 0, |d| {
                    d.child(
                        div().h(px(6.)).rounded_full().bg(cx.theme().border).child(
                            div()
                                .h_full()
                                .rounded_full()
                                .bg(cx.theme().primary)
                                .w(relative((done as f32 / *count as f32).min(1.))),
                        ),
                    )
                })
                .child(
                    div()
                        .id("current")
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(ui::note(control.current(), cx)),
                );
            body = body.child(progress);
            if control.stopped() {
                return body.child(ui::footer(cx).child(ui::info(l.stopping(), cx)));
            }
            if self.run.closing {
                return body.child(ui::alert(l.close_hint(), cx)).child(
                    ui::footer(cx)
                        .justify_end()
                        .flex_wrap()
                        .child(Button::new("continue").label(l.continue_run()).on_click(
                            cx.listener(|s, _, _, cx| {
                                s.run.closing = false;
                                cx.notify()
                            }),
                        ))
                        .child(
                            Button::new("stop-close")
                                .danger()
                                .label(l.close_run())
                                .on_click(cx.listener(|s, _, w, cx| {
                                    s.run.quit = true;
                                    if let Some((c, _)) = &s.run.active {
                                        c.stop()
                                    }
                                    s.save_geometry(w, cx);
                                    cx.notify()
                                })),
                        ),
                );
            }
            let control = control.clone();
            return body.child(
                ui::footer(cx).justify_end().child(
                    Button::new("stop")
                        .danger()
                        .label(l.stop())
                        .on_click(move |_, _, _| control.stop()),
                ),
            );
        }
        if let Some(p) = &self.run.pending {
            let selection = p.selection();
            let consent = self.config.permanent && !self.config.consent;
            return body
                .child(
                    v_flex()
                        .id("confirmation")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(notice(p, &selection, l, cx)),
                )
                .when(consent, |d| d.child(ui::alert(l.confirm(), cx).py_4()))
                .child(
                    ui::footer(cx)
                        .justify_end()
                        .child(
                            Button::new("cancel-run")
                                .label(l.cancel())
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.run.pending = None;
                                    cx.notify()
                                })),
                        )
                        .child(
                            Button::new("commit")
                                .danger()
                                .label(if self.config.permanent {
                                    l.delete()
                                } else {
                                    l.clean()
                                })
                                .disabled(selection.trash_count + selection.delete_count == 0)
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    if consent {
                                        let mut c = s.config.clone();
                                        c.consent = true;
                                        if !s.save(c, cx) {
                                            return;
                                        }
                                    }
                                    if let Some(p) = s.run.pending.take() {
                                        s.submit(p, true, cx);
                                    }
                                })),
                        ),
                );
        }
        if let Some(r) = &self.run.result {
            let denied = self.run.retried
                && self.run.retry.is_some()
                && r.errors.iter().any(|e| {
                    e.contains("denied")
                        || e.contains("permitted")
                        || e.contains("permission")
                        || e.contains("257")
                        || e.contains("513")
                });
            let mut actions = ui::footer(cx).flex_wrap();
            if denied {
                actions=actions.child(Button::new("request-access").label(l.access()).on_click(cx.listener(|s,_,_,cx|s.authorize_retry(cx))))
                    .child(Button::new("access").label(l.permission()).on_click(|_,_,cx|cx.open_url("x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles")));
            }
            if !self.tools.retry.is_empty() {
                actions = actions.child(Button::new("retry-tools").label(l.retry()).on_click(
                    cx.listener(|s, _, _, cx| {
                        let commands = std::mem::take(&mut s.tools.retry);
                        s.run.result = None;
                        s.run.output.clear();
                        s.prepare_commands(commands, true, cx)
                    }),
                ))
            }
            if self.run.retry.is_some() {
                actions = actions.child(
                    Button::new("retry")
                        .label(l.retry())
                        .on_click(cx.listener(|s, _, _, cx| s.retry_files(cx))),
                )
            }
            actions = actions.child(div().flex_1()).child(
                Button::new("done")
                    .primary()
                    .label(l.done())
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.run.result = None;
                        s.run.retry = None;
                        s.run.retried = false;
                        s.run.output.clear();
                        s.tools.retry.clear();
                        cx.notify()
                    })),
            );
            body = body
                .child(
                    v_flex()
                        .id("result")
                        .px_5()
                        .pb_4()
                        .gap_2()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(self.report(r, cx))
                        .when(!self.run.output.is_empty(), |d| {
                            d.child(ui::heading(l.output()))
                                .child(ui::output(self.run.output.clone(), cx))
                        })
                        .when(denied, |d| d.child(ui::info(l.access_hint(), cx))),
                )
                .child(actions);
        }
        body
    }
}

impl Workspace {
    fn retry_files(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = self.run.retry.take() {
            self.run.result = None;
            self.run.retried = true;
            self.submit(p, false, cx);
        }
    }
    fn authorize_retry(&self, cx: &Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: true,
            prompt: Some(self.text().access().into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await {
                this.update(cx, |s, cx| {
                    if s.run.retry.as_ref().is_some_and(|p| {
                        p.rows.iter().any(|r| {
                            paths
                                .iter()
                                .any(|dir| r.path.parent() == Some(dir.as_path()))
                        })
                    }) {
                        s.retry_files(cx)
                    } else {
                        s.error = Some(s.text().access_hint().into());
                        cx.notify()
                    }
                })
                .ok();
            }
        })
        .detach()
    }
}
