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
    pub(super) fn preview_toggle(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        Checkbox::new("review-first")
            .label(self.text().first())
            .checked(self.config.preview)
            .on_change(cx.listener(|s, v, _, cx| {
                let mut c = s.config.clone();
                c.preview = *v;
                s.save(c, cx);
            }))
    }
    pub(super) fn clean_button(&self, disabled: bool, cx: &Context<Self>) -> Div {
        let l = self.text();
        let external = !self.selected_drives().is_empty();
        let weak = cx.weak_entity();
        h_flex()
            .gap_1()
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
                Button::new("destination")
                    .label("▾")
                    .tooltip(l.cleanup())
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |mut m, _, _| {
                        for (permanent, label) in [(false, l.trash()), (true, l.delete())] {
                            let view = weak.clone();
                            m = m.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                                view.update(cx, |s, cx| {
                                    let mut c = s.config.clone();
                                    c.permanent = permanent;
                                    s.save(c, cx);
                                })
                                .ok();
                            }))
                        }
                        m
                    }),
            )
    }
    pub(super) fn preferences(&self, cx: &Context<Self>) -> Div {
        let l = self.text();
        v_flex()
            .flex_shrink_0()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .child(div().flex_1().child(l.cleanup()))
                    .children(
                        [(false, l.trash()), (true, l.delete())].map(|(value, label)| {
                            Button::new(label)
                                .label(label)
                                .when(self.config.permanent == value, |b| b.primary())
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    let mut c = s.config.clone();
                                    c.permanent = value;
                                    s.save(c, cx);
                                }))
                        }),
                    ),
            )
            .child(self.preview_toggle(cx))
            .when(self.config.consent, |d| {
                d.child(
                    Checkbox::new("consent")
                        .checked(true)
                        .label(l.confirm())
                        .on_change(cx.listener(|s, _, _, cx| {
                            let mut c = s.config.clone();
                            c.consent = false;
                            s.save(c, cx);
                        })),
                )
            })
            .child(
                h_flex()
                    .gap_2()
                    .child(div().flex_1().child(l.sidebar()))
                    .children([(-12, "−"), (12, "+")].map(|(delta, label)| {
                        Button::new(label)
                            .label(label)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                let mut c = s.config.clone();
                                c.sidebar = c.sidebar.saturating_add_signed(delta).clamp(166, 248);
                                s.save(c, cx);
                            }))
                    })),
            )
            .child(
                h_flex()
                    .justify_between()
                    .child(l.history())
                    .child(self.clear_history(cx)),
            )
            .child(
                h_flex().justify_between().child(l.tools()).child(
                    Button::new("tool-settings")
                        .label(l.edit())
                        .on_click(cx.listener(|s, _, _, cx| s.tool_settings(None, cx))),
                ),
            )
            .child(self.transfer(cx))
    }
    pub(super) fn transfer(&self, cx: &Context<Self>) -> Div {
        let l = self.text();
        h_flex()
            .gap_2()
            .child(
                Button::new("import")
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
                Button::new("reset")
                    .label(l.reset())
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.pending = Some(Config::default());
                        cx.notify()
                    })),
            )
    }
    pub(super) fn changes(&self, data: &Config, cx: &Context<Self>) -> Div {
        let l = self.text();
        v_flex()
            .flex_1()
            .min_h_0()
            .p_5()
            .gap_3()
            .child(l.changes())
            .child(div().text_sm().child(l.trusted()))
            .child(
                h_flex()
                    .items_stretch()
                    .flex_1()
                    .min_h_0()
                    .gap_4()
                    .children(
                        [(l.before(), &self.config), (l.after(), data)].map(|(title, c)| {
                            v_flex().flex_1().min_w_0().child(title).child(
                                div()
                                    .id(title)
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
                                            Store::location().and_then(|dir| Store::repair(dir, c)),
                                            w,
                                            cx,
                                        )
                                    } else if s.save(c, cx) {
                                        s.tools = Default::default();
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
