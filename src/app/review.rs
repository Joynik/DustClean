use super::*;
use std::ops::Range;

struct Review {
    focus: FocusHandle,
    owner: WeakEntity<Workspace>,
    language: Text,
    plan: Plan,
    revision: u64,
    draft: bool,
    collapsed: HashSet<PathBuf>,
    visible: Vec<usize>,
    sizes: HashMap<PathBuf, u64>,
    search: Entity<InputState>,
    excluded: bool,
    by_size: bool,
    selection: Selection,

    error: Option<String>,
}

impl Workspace {
    pub(super) fn preview(&mut self, id: Option<u64>, cx: &mut Context<Self>) {
        self.prepare(id, None, false, cx)
    }
    pub(super) fn clean(&mut self, id: Option<u64>, cx: &mut Context<Self>) {
        self.prepare(id, None, !self.config.preview, cx)
    }
    pub(super) fn prepare(
        &mut self,
        id: Option<u64>,
        draft: Option<Config>,
        immediate: bool,
        cx: &mut Context<Self>,
    ) {
        if self.preparing || self.run.busy() {
            return;
        }
        let Some(store) = &self.store else { return };
        let dir = store.dir.clone();
        let readonly = draft.is_some();
        let config = draft.unwrap_or_else(|| self.config.clone());
        let selection = config
            .entries
            .iter()
            .filter(|e| {
                id.map_or(readonly || e.selected, |i| i == e.id)
                    && matches!(self.status.get(&e.id), Some(Ok(_)))
            })
            .map(|e| e.id)
            .collect::<HashSet<_>>();
        if selection.is_empty() {
            self.error = Some(self.text().missing().into());
            cx.notify();
            return;
        }
        self.preparing = true;
        let revision = self.revision;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { Plan::prepare(&config, &dir, &selection, &Mac) })
                .await;
            this.update(cx, |s, cx| {
                s.preparing = false;
                cx.notify();
                if revision != s.revision || s.run.busy() || (!readonly && s.page != Page::Folders)
                {
                    return;
                }
                let plan = match result {
                    Ok(p) => p,
                    Err(e) => {
                        s.error = Some(e.to_string());
                        return;
                    }
                };
                if immediate {
                    s.submit(plan, false, cx);
                    return;
                }
                let language = s.text();
                let owner = cx.weak_entity();
                let options = WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                        None,
                        size(px(852.), px(606.)),
                        cx,
                    ))),
                    window_min_size: Some(size(px(700.), px(430.))),
                    ..Default::default()
                };
                gpui_kit::open_window(options, cx, move |window, cx| {
                    window.set_window_title(&format!("DustClean — {}", language.review_title()));
                    cx.new(|cx| {
                        let search =
                            cx.new(|cx| InputState::new(window, cx).placeholder(language.search()));
                        cx.subscribe(&search, |s: &mut Review, _, event: &InputEvent, cx| {
                            if matches!(event, InputEvent::Change) {
                                s.filter(cx)
                            }
                        })
                        .detach();
                        let mut view = Review {
                            selection: plan.selection(),
                            focus: cx.focus_handle(),
                            owner,
                            language,
                            plan,
                            revision,
                            draft: readonly,
                            collapsed: Default::default(),
                            visible: vec![],
                            sizes: Default::default(),
                            search,
                            excluded: false,
                            by_size: false,

                            error: None,
                        };
                        if let Some(owner) = view.owner.upgrade() {
                            cx.observe_in(&owner, window, |s, owner, w, cx| {
                                let l = owner.read(cx).text();
                                if s.language.0 != l.0 {
                                    s.language = l;
                                    w.set_window_title(&format!(
                                        "DustClean — {}",
                                        l.review_title()
                                    ));
                                    s.search.update(cx, |input, cx| {
                                        input.set_placeholder(l.search(), w, cx)
                                    });
                                }
                                cx.notify()
                            })
                            .detach();
                        }
                        view.filter(cx);
                        view
                    })
                })
                .detach_and_log_err(cx);
            })
            .ok();
        })
        .detach()
    }
}

impl Review {
    fn filter(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value().to_lowercase();
        self.sizes.clear();
        for r in &self.plan.rows {
            if (if self.excluded {
                !r.checked
            } else {
                r.eligible
            }) && !r.directory
            {
                for path in r
                    .path
                    .ancestors()
                    .skip(1)
                    .take(r.relative.components().count().saturating_sub(1))
                {
                    *self.sizes.entry(path.to_owned()).or_default() += r.size;
                }
            }
        }
        self.visible = self
            .plan
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                let member = if self.excluded {
                    !r.checked
                } else {
                    r.eligible
                };
                (member || r.directory && self.sizes.contains_key(&r.path))
                    && (!query.is_empty()
                        || self.by_size
                        || !r
                            .path
                            .ancestors()
                            .skip(1)
                            .any(|p| self.collapsed.contains(p)))
                    && (query.is_empty()
                        || r.path.to_string_lossy().to_lowercase().contains(&query))
            })
            .map(|(i, _)| i)
            .collect();
        if self.by_size {
            self.visible.sort_by_cached_key(|i| {
                let row = &self.plan.rows[*i];
                std::cmp::Reverse(self.sizes.get(&row.path).copied().unwrap_or(row.size))
            })
        }
        cx.notify()
    }

    fn check(&mut self, index: usize, value: bool, cx: &mut Context<Self>) {
        self.plan.check(index, value, false);
        self.selection = self.plan.selection();
        self.filter(cx);
    }

    fn always(&mut self, index: usize, cx: &mut Context<Self>) {
        let row = &self.plan.rows[index];
        let path = row.path.clone();
        let id = row.id;
        let rule = format!("./{}", globset::escape(&row.relative.to_string_lossy()));
        let saved = self
            .owner
            .update(cx, |s, cx| {
                if s.revision != self.revision || s.run.busy() || s.editor.is_some() {
                    return false;
                }
                let mut config = s.config.clone();
                let Some(e) = config.entries.iter_mut().find(|e| {
                    e.id == id
                        && (if e.directory {
                            e.path.join(&row.relative) == path
                        } else {
                            e.path == path
                        })
                }) else {
                    return false;
                };
                if !e.keep.contains(&rule) {
                    e.keep.push(rule)
                }
                if !s.save(config, cx) {
                    return false;
                }
                self.revision = s.revision;
                s.rescan(cx);
                true
            })
            .unwrap_or(false);
        if saved {
            self.plan.check(index, false, true);
            self.selection = self.plan.selection();
            self.filter(cx);
        } else {
            self.error = Some(self.language.missing().to_owned());
            cx.notify()
        }
    }

    fn row(&self, index: usize, cx: &Context<Self>) -> Div {
        let row = &self.plan.rows[index];
        let l = self.language;
        let path = row.path.clone();
        let size = bytes(self.sizes.get(&row.path).copied().unwrap_or(row.size));
        let can_keep = !self.draft && !row.relative.to_string_lossy().contains(['\n', '\r']);
        let depth = if self.by_size {
            0
        } else {
            row.relative.components().count().saturating_sub(1).min(8)
        };
        h_flex()
            .h(px(60.))
            .hover(|d| d.bg(cx.theme().list_hover))
            .px_5()
            .w_full()
            .border_b_1()
            .border_color(cx.theme().border)
            .gap_3()
            .when(!self.excluded, |d| {
                d.child(
                    Checkbox::new(("check", index))
                        .checked(row.checked)
                        .disabled(!row.available() || self.draft || !row.eligible)
                        .on_change(cx.listener(move |s, v, _, cx| s.check(index, *v, cx))),
                )
            })
            .when(row.directory && !self.by_size, |d| {
                d.child(
                    Button::new(("expand", index))
                        .ghost()
                        .small()
                        .tooltip(l.expand())
                        .accessibility_label(l.expand())
                        .aria_expanded(!self.collapsed.contains(&row.path))
                        .icon(Icon::new(if self.collapsed.contains(&row.path) {
                            Glyph::ChevronRight
                        } else {
                            Glyph::ChevronDown
                        }))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            let path = s.plan.rows[index].path.clone();
                            if !s.collapsed.remove(&path) {
                                s.collapsed.insert(path);
                            }
                            s.filter(cx)
                        })),
                )
            })
            .child(
                div().pl(px(12. * depth as f32)).child(
                    Icon::new(if row.directory {
                        Glyph::Folder
                    } else {
                        Glyph::File
                    })
                    .text_color(if row.checked {
                        cx.theme().sidebar_accent_foreground
                    } else {
                        cx.theme().muted_foreground
                    }),
                ),
            )
            .child(
                v_flex()
                    .id(("path", index))
                    .tooltip(ui::hint(row.path.display().to_string()))
                    .min_w_0()
                    .flex_1()
                    .gap_1()
                    .child(
                        div().truncate().font_weight(FontWeight::MEDIUM).child(
                            row.path
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned(),
                        ),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(cx.theme().muted_foreground)
                            .child(row.path.display().to_string()),
                    ),
            )
            .child(if row.eligible && !row.checked && row.available() {
                h_flex()
                    .id(("held", index))
                    .gap_2()
                    .tooltip(ui::hint(l.hold()))
                    .child(
                        Icon::new(Glyph::ShieldCheck)
                            .small()
                            .text_color(cx.theme().sidebar_accent_foreground),
                    )
                    .child(ui::note(size, cx))
                    .into_any_element()
            } else {
                size.into_any_element()
            })
            .child(
                Button::new(("preview-menu", index))
                    .tooltip(l.actions())
                    .accessibility_label(format!("{} · {}", l.actions(), row.path.display()))
                    .ghost()
                    .small()
                    .icon(Icon::new(Glyph::Ellipsis))
                    .dropdown_menu_with_anchor(Anchor::TopRight, {
                        let view = cx.weak_entity();
                        let always = row.eligible && can_keep;
                        move |m, _, _| {
                            let path = path.clone();
                            let view = view.clone();
                            let full_path = path.display().to_string();
                            let m = m
                                .item(
                                    PopupMenuItem::new(l.copy_path())
                                        .icon(Icon::new(Glyph::Copy))
                                        .on_click(move |_, _, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                full_path.clone(),
                                            ));
                                        }),
                                )
                                .item(
                                    PopupMenuItem::new(l.reveal())
                                        .icon(Icon::new(Glyph::FolderOpen))
                                        .on_click(move |_, _, cx| cx.reveal_path(&path)),
                                );
                            if always {
                                m.item(
                                    PopupMenuItem::new(l.always())
                                        .icon(Icon::new(Glyph::ShieldCheck))
                                        .on_click(move |_, _, cx| {
                                            view.update(cx, |s, cx| s.always(index, cx)).ok();
                                        }),
                                )
                            } else {
                                m
                            }
                        }
                    }),
            )
    }
}

impl Render for Review {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if window.focused(cx).is_none() {
            window.focus(&self.focus, cx);
        }
        let l = self.language;
        let t = cx.theme();
        let stale = !self.owner.upgrade().is_some_and(|o| {
            o.read(cx).revision == self.revision
                && !o.read(cx).run.busy()
                && o.read(cx).editor.is_none()
                && o.read(cx).pending.is_none()
                && o.read(cx).page == Page::Folders
        });
        let by_size = self.by_size;
        let owner = cx.weak_entity();
        let permanent = self.selection.delete_count > 0 || self.plan.may_delete_permanently();
        let kept = self.selection.kept_bytes;
        let sort = Button::new("sort")
            .icon(Icon::new(Glyph::ArrowUpDown))
            .label(if by_size { l.sort() } else { l.by_path() })
            .tooltip(l.sort_by())
            .dropdown_caret(true)
            .dropdown_menu_with_anchor(Anchor::TopRight, move |mut m, _, _| {
                for (size, label) in [(false, l.by_path()), (true, l.sort())] {
                    let view = owner.clone();
                    m = m.item(PopupMenuItem::new(label).checked(size == by_size).on_click(
                        move |_, _, cx| {
                            view.update(cx, |s, cx| {
                                s.by_size = size;
                                s.filter(cx)
                            })
                            .ok();
                        },
                    ))
                }
                m
            });
        v_flex()
            .size_full()
            .track_focus(&self.focus)
            .on_action(|_: &Dismiss, w, _| w.remove_window())
            .bg(t.background)
            .text_color(t.foreground)
            .text_size(px(14.))
            .child(
                h_flex()
                    .flex_shrink_0()
                    .px_5()
                    .py_3()
                    .gap_3()
                    .child(ui::segments(cx).children(
                        [(false, l.included()), (true, l.kept())].map(|(value, label)| {
                            ui::choice(label, value == self.excluded, cx)
                                .label(label)
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.excluded = value;
                                    s.filter(cx)
                                }))
                        }),
                    ))
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.search)
                                .prefix(Icon::new(Glyph::Search).small())
                                .cleanable(true),
                        ),
                    )
                    .child(sort),
            )
            .when(self.plan.incomplete > 0, |d| {
                d.child(ui::alert(
                    format!("{} · {}", l.partial(), self.plan.incomplete),
                    cx,
                ))
            })
            .when(stale && !self.draft, |d| d.child(ui::alert(l.stale(), cx)))
            .when(!self.draft, |d| {
                d.child(runs::notice(&self.plan, &self.selection, l, cx))
            })
            .when(self.draft, |d| {
                d.child(
                    div()
                        .bg(t.muted)
                        .px_5()
                        .py_3()
                        .child(ui::info(l.readonly(), cx)),
                )
            })
            .when_some(self.error.clone(), |d, e| d.child(ui::alert(e, cx)))
            .when(self.visible.is_empty(), |d| {
                d.child(ui::empty(Glyph::Search, l.nothing(), cx))
            })
            .when(!self.visible.is_empty(), |d| {
                d.child(
                    uniform_list(
                        "review",
                        self.visible.len(),
                        cx.processor(|s, range: Range<usize>, _, cx| {
                            range
                                .filter_map(|i| s.visible.get(i).map(|ix| s.row(*ix, cx)))
                                .collect()
                        }),
                    )
                    .flex_1()
                    .min_h_0(),
                )
            })
            .child(
                ui::footer(cx)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(ui::heading(format!(
                                "{} {}",
                                bytes(self.selection.trash_bytes + self.selection.delete_bytes),
                                l.selected()
                            )))
                            .child(ui::note(format!("{} · {}", l.kept(), bytes(kept)), cx)),
                    )
                    .child(
                        Button::new("done")
                            .label(if self.draft { l.done() } else { l.cancel() })
                            .on_click(|_, w, _| w.remove_window()),
                    )
                    .when(!self.draft, |d| {
                        d.child(
                            Button::new("review-clean")
                                .when(permanent, |b| b.danger())
                                .when(!permanent, |b| b.primary())
                                .disabled(
                                    stale
                                        || (self.selection.trash_count
                                            + self.selection.delete_count
                                            == 0
                                            && !self.plan.can_add()),
                                )
                                .icon(Icon::new(if permanent {
                                    Glyph::Eraser
                                } else {
                                    Glyph::Trash
                                }))
                                .label(if permanent { l.delete() } else { l.trash() })
                                .on_click(cx.listener(|s, _, w, cx| {
                                    s.visible.clear();
                                    let owner = s.owner.clone();
                                    let ok = owner
                                        .update(cx, |o, cx| {
                                            o.revision == s.revision
                                                && o.submit(std::mem::take(&mut s.plan), true, cx)
                                        })
                                        .unwrap_or(false);
                                    if ok {
                                        w.remove_window()
                                    } else {
                                        s.selection = Selection::default();
                                        s.error = Some(s.language.stale().into());
                                        cx.notify()
                                    }
                                })),
                        )
                    }),
            )
    }
}
