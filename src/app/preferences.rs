use super::*;
impl Workspace {
    pub(super) fn save_geometry(&mut self, w: &Window, cx: &mut Context<Self>) {
        let b = w.window_bounds().get_bounds();
        let mut c = self.config.clone();
        c.window = Some(
            [b.origin.x, b.origin.y, b.size.width, b.size.height]
                .map(|p| f32::from(p).round() as i32),
        );
        if let Some(store) = &mut self.store
            && c.window != self.config.window
            && let Err(e) = store.save(&c)
        {
            self.error = Some(e.to_string());
            cx.notify()
        }
    }
    fn preview_switch(&self, cx: &Context<Self>) -> Switch {
        Switch::new("review-first")
            .accessibility_label(self.text().first())
            .checked(self.config.preview)
            .on_change(cx.listener(|s, v, _, cx| {
                let mut c = s.config.clone();
                c.preview = *v;
                s.save(c, cx);
            }))
    }
    pub(super) fn preview_toggle(&self, cx: &Context<Self>) -> Div {
        h_flex()
            .flex_shrink_0()
            .gap_2()
            .child(self.preview_switch(cx))
            .child(self.text().first())
    }
    pub(super) fn clean_button(&self, disabled: bool, cx: &Context<Self>) -> Div {
        let l = self.text();
        let external = !self.selected_drives().is_empty();
        let weak = cx.weak_entity();
        let current = self.config.permanent;
        h_flex()
            .flex_shrink_0()
            .gap(px(2.))
            .child(
                Button::new("clean")
                    .label(if self.config.permanent {
                        l.delete()
                    } else if external {
                        l.clean()
                    } else {
                        l.trash()
                    })
                    .when(self.config.permanent || external, |b| b.danger())
                    .when(!self.config.permanent && !external, |b| b.primary())
                    .disabled(disabled)
                    .on_click(cx.listener(|s, _, _, cx| s.clean(None, cx))),
            )
            .child(
                ui::icon("destination", Glyph::ChevronDown, l.destination())
                    .primary()
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |mut m, _, _| {
                        for (permanent, label) in [(false, l.trash()), (true, l.delete())] {
                            let view = weak.clone();
                            m = m.item(
                                PopupMenuItem::new(label)
                                    .checked(current == permanent)
                                    .on_click(move |_, _, cx| {
                                        view.update(cx, |s, cx| {
                                            let mut c = s.config.clone();
                                            c.permanent = permanent;
                                            s.save(c, cx);
                                        })
                                        .ok();
                                    }),
                            )
                        }
                        m
                    }),
            )
    }
    pub(super) fn preferences(&self, cx: &Context<Self>) -> Div {
        let l = self.text();
        let options = ui::segments(cx).children([(false, l.trash()), (true, l.delete())].map(
            |(value, label)| {
                ui::choice(label, self.config.permanent == value, cx)
                    .label(label)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let mut c = s.config.clone();
                        c.permanent = value;
                        s.save(c, cx);
                    }))
            },
        ));
        let cleanup = ui::panel(cx)
            .child(
                ui::row(true, cx)
                    .child(ui::label(Glyph::Trash, l.destination(), cx))
                    .child(options),
            )
            .child(
                ui::row(false, cx)
                    .py_3()
                    .child(
                        Icon::new(Glyph::Eye)
                            .small()
                            .text_color(cx.theme().muted_foreground),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .child(l.first())
                            .child(ui::note(l.review_hint(), cx)),
                    )
                    .child(self.preview_switch(cx)),
            )
            .when(self.config.consent, |d| {
                d.child(
                    ui::row(false, cx)
                        .child(ui::label(Glyph::CircleAlert, l.consent_label(), cx))
                        .child(
                            Switch::new("consent")
                                .checked(true)
                                .accessibility_label(l.consent_label())
                                .on_change(cx.listener(|s, _, _, cx| {
                                    let mut c = s.config.clone();
                                    c.consent = false;
                                    s.save(c, cx);
                                })),
                        ),
                )
            })
            .child(
                ui::row(false, cx)
                    .child(ui::label(Glyph::ShieldCheck, l.global(), cx))
                    .child(ui::note(self.config.exclusions.len().to_string(), cx))
                    .child(
                        ui::icon("global", Glyph::Pencil, l.edit())
                            .on_click(cx.listener(|s, _, w, cx| s.edit(None, w, cx))),
                    ),
            )
            .child(
                ui::row(false, cx)
                    .child(ui::label(Glyph::Wrench, l.tools(), cx))
                    .child(
                        Button::new("tool-settings")
                            .icon(Icon::new(Glyph::Settings))
                            .label(l.configure())
                            .accessibility_label(l.tool_settings())
                            .on_click(cx.listener(|s, _, _, cx| s.tool_settings(None, cx))),
                    ),
            );
        let data = ui::panel(cx)
            .child(
                ui::row(true, cx)
                    .child(ui::label(Glyph::Clock, l.history(), cx))
                    .child(ui::note(self.run.history.len().to_string(), cx))
                    .child(self.clear_history(cx)),
            )
            .child(
                ui::row(false, cx)
                    .child(ui::label(Glyph::SlidersHorizontal, l.transfer(), cx))
                    .child(self.transfer(cx)),
            );
        v_flex()
            .flex_shrink_0()
            .gap_5()
            .child(ui::section(l.cleanup(), cx).child(cleanup))
            .child(ui::section(l.data(), cx).child(data))
    }
    pub(super) fn transfer(&self, cx: &Context<Self>) -> Div {
        let l = self.text();
        h_flex()
            .flex_shrink_0()
            .gap_2()
            .child(
                Button::new("import")
                    .flex_shrink_0()
                    .ghost()
                    .icon(Icon::new(Glyph::ArrowDownToLine))
                    .label(l.import())
                    .on_click(cx.listener(|_, _, _, cx| {
                        let file = cx.prompt_for_paths(PathPromptOptions {
                            files: true,
                            directories: false,
                            multiple: false,
                            prompt: None,
                        });
                        cx.spawn(async move |this, cx| {
                            if let Ok(Ok(Some(paths))) = file.await
                                && let Some(path) = paths.first()
                            {
                                let loaded =
                                    Store::location().and_then(|dir| Store::import(&dir, path));
                                this.update(cx, |s, cx| {
                                    match loaded {
                                        Ok(c) => s.pending = Some(c),
                                        Err(e) => s.error = Some(format!("{e:#}")),
                                    }
                                    cx.notify()
                                })
                                .ok();
                            }
                        })
                        .detach();
                    })),
            )
            .when(self.store.is_some(), |d| {
                d.child(
                    Button::new("export")
                        .flex_shrink_0()
                        .ghost()
                        .icon(Icon::new(Glyph::ArrowUpFromLine))
                        .label(l.export())
                        .on_click(cx.listener(|_, _, _, cx| {
                            let file = cx.prompt_for_new_path(
                                &std::env::home_dir().unwrap_or_default(),
                                Some("DustClean.toml"),
                            );
                            cx.spawn(async move |this, cx| {
                                if let Ok(Ok(Some(path))) = file.await {
                                    this.update(cx, |s, cx| {
                                        if let Some(store) = &s.store
                                            && let Err(e) = store.export(&s.config, &path)
                                        {
                                            s.error = Some(e.to_string());
                                            cx.notify()
                                        }
                                    })
                                    .ok();
                                }
                            })
                            .detach();
                        })),
                )
            })
            .child(
                ui::icon("reset", Glyph::RotateCcw, l.reset()).on_click(cx.listener(
                    |s, _, _, cx| {
                        s.pending = Some(Config::default());
                        cx.notify()
                    },
                )),
            )
    }
    pub(super) fn changes(&self, data: &Config, cx: &Context<Self>) -> Div {
        let l = self.text();
        v_flex()
            .flex_1()
            .min_h_0()
            .p_5()
            .gap_3()
            .bg(cx.theme().muted)
            .child(ui::info(l.trusted(), cx))
            .child(
                h_flex()
                    .items_stretch()
                    .flex_1()
                    .min_h_0()
                    .gap_4()
                    .children(
                        [(l.before(), &self.config), (l.after(), data)].map(|(title, c)| {
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .bg(cx.theme().background)
                                .rounded_lg()
                                .border_1()
                                .border_color(cx.theme().border)
                                .child(
                                    ui::heading(title)
                                        .p_3()
                                        .border_b_1()
                                        .border_color(cx.theme().border),
                                )
                                .child(
                                    div()
                                        .id(title)
                                        .p_3()
                                        .font_family("Menlo")
                                        .flex_1()
                                        .min_h_0()
                                        .overflow_y_scroll()
                                        .text_sm()
                                        .child(toml::to_string_pretty(c).unwrap_or_default()),
                                )
                        }),
                    ),
            )
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("cancel")
                            .label(l.cancel())
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.pending = None;
                                cx.notify()
                            })),
                    )
                    .child(
                        Button::new("apply")
                            .primary()
                            .label(l.apply())
                            .on_click(cx.listener(|s, _, w, cx| {
                                if let Some(c) = s.pending.take() {
                                    if s.store.is_none() {
                                        s.loaded(
                                            Store::location()
                                                .and_then(|dir| Store::repair(dir, c))
                                                .map(Profile::from),
                                            w,
                                            cx,
                                        )
                                    } else if s.save(c, cx) {
                                        s.tools.reset_preferences();
                                        s.scans.cancel_additions();
                                        s.revision += 1;
                                        s.rescan(cx);
                                        style::apply(s.config.appearance, w, cx)
                                    }
                                }
                            })),
                    ),
            )
    }
}
