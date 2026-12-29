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
pub(super) fn notice(plan: &Plan, l: Text, cx: &App) -> Div {
    let mut body = v_flex().gap_1().text_sm();
    for drive in plan.drives() {
        body = body.child(
            div()
                .text_color(cx.theme().danger)
                .child(l.external().replace("{}", drive)),
        )
    }
    if !plan.warnings.is_empty() {
        body = body.child(format!("{} · {}", l.unknown(), plan.warnings.join(", ")))
    }
    let (a, b) = plan.totals();
    body.child(format!(
        "{} {}    ·    {} {}",
        l.trash(),
        bytes(a),
        l.delete(),
        bytes(b)
    ))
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
        Button::new("clear-history")
            .label(self.text().clear())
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
        let status = if r.stopped {
            l.stopped()
        } else if r.failed > 0 {
            l.failed()
        } else if r.skipped > 0 {
            l.skipped()
        } else {
            l.done()
        };
        let mut body = v_flex()
            .flex_shrink_0()
            .border_b_1()
            .border_color(cx.theme().border)
            .py_4()
            .gap_2()
            .child(
                h_flex()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(r.targets.join(", ")),
                    )
                    .child(status),
            )
            .child(format!(
                "{}  ·  {:.2} s",
                r.started,
                r.duration_ms as f64 / 1000.
            ))
            .child(format!(
                "{} {}    ·    {} {}    ·    {} {}",
                l.processed(),
                r.processed,
                l.skipped(),
                r.skipped,
                l.failed(),
                r.failed
            ));
        if !r.tools {
            body = body
                .child(format!(
                    "{} {} ({})    ·    {} {} ({})",
                    l.moved(),
                    bytes(r.moved),
                    r.trash_count,
                    l.deleted(),
                    bytes(r.deleted),
                    r.delete_count
                ))
                .when(r.trash_count > 0, |d| d.child(l.trash_note()));
        }
        body.children(
            r.reclaimed
                .iter()
                .map(|size| format!("{} {size}", l.reclaimed())),
        )
        .children(r.errors.iter().map(|e| {
            div().text_sm().text_color(cx.theme().danger).child(
                if e.starts_with('/') && !e.contains(" — ") {
                    format!("{} · {e}", l.blocked())
                } else if let Some((name, reason)) = e.split_once(" — ") {
                    format!("{name} · {}", l.describe(reason))
                } else {
                    e.clone()
                },
            )
        }))
    }
    pub(super) fn history_view(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        v_flex()
            .flex_1()
            .min_h_0()
            .p_5()
            .child(h_flex().justify_end().child(self.clear_history(cx)))
            .child(
                v_flex()
                    .id("records")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .when(self.run.history.is_empty(), |d| {
                        d.child(self.text().nohistory())
                    })
                    .children(self.run.history.iter().map(|r| self.report(r, cx))),
            )
    }
    pub(super) fn run_view(&self, w: &mut Window, cx: &Context<Self>) -> Div {
        let l = self.text();
        let mut body = v_flex().flex_1().min_h_0().p_6().gap_4();
        if let Some((control, count)) = &self.run.active {
            w.request_animation_frame();
            body = body
                .child(ghost(48., cx))
                .when(self.page == Page::Tools, |d| {
                    d.child(gpui_kit::component::spinner::Spinner::new())
                })
                .child(control.current())
                .child(format!(
                    "{} {} / {}",
                    l.processed(),
                    control.completed(),
                    count
                ));
            if control.stopped() {
                return body.child(l.stopping());
            }
            if self.run.closing {
                return body.child(
                    h_flex()
                        .gap_2()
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
                h_flex().child(
                    Button::new("stop")
                        .label(l.stop())
                        .on_click(move |_, _, _| control.stop()),
                ),
            );
        }
        if let Some(p) = &self.run.pending {
            let consent = self.config.permanent && !self.config.consent;
            return body
                .child(notice(p, l, cx))
                .when(consent, |d| d.child(l.confirm()))
                .child(
                    h_flex()
                        .gap_2()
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
                                .disabled(p.count() == 0)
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
            let mut actions = h_flex().gap_2().flex_wrap();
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
                .child(h_flex().gap_3().child(ghost(46., cx)).child(l.results()))
                .child(
                    v_flex()
                        .id("result")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(self.report(r, cx))
                        .when(!self.run.output.is_empty(), |d| {
                            d.child(
                                div()
                                    .flex_shrink_0()
                                    .text_sm()
                                    .child(self.run.output.clone()),
                            )
                        })
                        .when(denied, |d| d.child(l.access_hint())),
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
