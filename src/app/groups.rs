use super::reorder::Item;
use super::*;
use dustclean::storage::Group;
impl Workspace {
    pub(super) fn add_button(
        &self,
        id: &'static str,
        menu: &'static str,
        cx: &Context<Self>,
    ) -> Div {
        let l = self.text();
        let weak = cx.weak_entity();
        h_flex()
            .flex_shrink_0()
            .gap(px(2.))
            .child(
                Button::new(id)
                    .primary()
                    .icon(Icon::new(Glyph::Plus))
                    .when(self.scans.adding(), |b| {
                        b.icon(gpui_kit::component::spinner::Spinner::new())
                    })
                    .label(l.add())
                    .on_click(cx.listener(|s, _, _, cx| s.pick(cx))),
            )
            .child(
                ui::icon(menu, Glyph::ChevronDown, l.add_method())
                    .primary()
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |m, _, _| {
                        let finder = weak.clone();
                        let path = weak.clone();
                        m.item(
                            PopupMenuItem::new(l.finder())
                                .icon(Icon::new(Glyph::FolderOpen))
                                .on_click(move |_, _, cx| {
                                    finder.update(cx, |s, cx| s.pick(cx)).ok();
                                }),
                        )
                        .item(
                            PopupMenuItem::new(l.manual())
                                .icon(Icon::new(Glyph::TextCursorInput))
                                .on_click(move |_, w, cx| {
                                    path.update(cx, |s, cx| {
                                        s.folder_dialog(folder_dialog::Edit::Path, w, cx)
                                    })
                                    .ok();
                                }),
                        )
                    }),
            )
    }

    pub(super) fn folder_menu(&self, cx: &Context<Self>) -> Div {
        let l = self.text();
        let sorts = [
            (0, Glyph::ArrowUpDown, l.order()),
            (1, Glyph::ArrowDownAZ, l.by_name()),
            (2, Glyph::ArrowDownWideNarrow, l.sort()),
        ];
        h_flex()
            .flex_shrink_0()
            .gap_2()
            .child(ui::segments(cx).children(sorts.map(|(n, icon, label)| {
                ui::choice(label, self.sort == n, cx)
                    .icon(Icon::new(icon))
                    .small()
                    .tooltip(label)
                    .accessibility_label(label)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.sort = n;
                        cx.notify()
                    }))
            })))
            .child(
                ui::icon("rescan", Glyph::RefreshCw, l.rescan())
                    .disabled(self.scans.busy() || self.config.entries.is_empty())
                    .on_click(cx.listener(|s, _, _, cx| s.rescan(cx))),
            )
            .child(div().h(px(22.)).w(px(1.)).bg(cx.theme().border))
            .child(
                Button::new("new-group")
                    .icon(Icon::new(Glyph::FolderPlus))
                    .label(l.new_group())
                    .on_click(cx.listener(|s, _, w, cx| {
                        s.folder_dialog(folder_dialog::Edit::Group(None), w, cx)
                    })),
            )
            .child(self.add_button("add", "add-options", cx))
    }
    fn group_row(&self, g: &Group, totals: Totals, cx: &Context<Self>) -> impl IntoElement + use<> {
        let id = g.id;
        let l = self.text();

        let t = cx.theme();
        let active = self.group_target(id);
        let members = totals.members;
        let count = totals.available;
        let selected = totals.checked;
        let eligible = totals.selected + totals.unchecked;
        let total = eligible + totals.kept;
        h_flex()
            .id(("group", id))
            .w_full()
            .h(px(reorder::HEIGHT))
            .bg(if active { t.sidebar_accent } else { t.muted })
            .border_y_1()
            .border_color(t.border)
            .px_6()
            .child(
                Checkbox::new(("check-group", id))
                    .accessibility_label(format!("{} · {}", l.group(), g.name))
                    .disabled(count == 0)
                    .checked(count > 0 && selected == count)
                    .indeterminate(selected > 0 && selected < count)
                    .on_change(cx.listener(move |s, v, _, cx| {
                        let mut c = s.config.clone();
                        for e in &mut c.entries {
                            if e.group == Some(id) && matches!(s.status.get(&e.id), Some(Ok(_))) {
                                e.selected = *v
                            }
                        }
                        s.save(c, cx);
                    })),
            )
            .child(
                Button::new(("fold", id))
                    .small()
                    .ml_2()
                    .ghost()
                    .icon(Icon::new(if g.collapsed {
                        Glyph::ChevronRight
                    } else {
                        Glyph::ChevronDown
                    }))
                    .tooltip(l.expand())
                    .accessibility_label(l.expand())
                    .aria_expanded(!g.collapsed)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let mut c = s.config.clone();
                        if let Some(g) = c.groups.iter_mut().find(|g| g.id == id) {
                            g.collapsed = !g.collapsed;
                            s.save(c, cx);
                        }
                    })),
            )
            .child(
                Icon::new(Glyph::FolderOpen)
                    .with_size(px(18.))
                    .text_color(t.sidebar_accent_foreground),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .pl_2()
                    .pr_2()
                    .child(
                        div()
                            .id(("group-name", id))
                            .tooltip(ui::hint(g.name.clone()))
                            .min_w_0()
                            .truncate()
                            .when(active, |d| d.text_color(t.sidebar_accent_foreground))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(g.name.clone()),
                    )
                    .child(ui::note(members.to_string(), cx)),
            )
            .when(members == 0 && !g.collapsed, |d| {
                d.child(
                    ui::note(
                        if self.sort == 0 {
                            l.drop_here()
                        } else {
                            l.drag_hint()
                        },
                        cx,
                    )
                    .max_w(px(235.))
                    .text_right(),
                )
            })
            .when(members > 0 || g.collapsed, |d| {
                d.child(
                    table::cell(84., bytes(total))
                        .text_size(px(13.))
                        .text_color(t.muted_foreground),
                )
                .child(table::cell(84., bytes(total - eligible)).text_sm())
                .child(table::cell(100., bytes(eligible)).font_weight(FontWeight::SEMIBOLD))
            })
            .child(
                h_flex().w(px(46.)).justify_end().child(
                    ui::icon(("rename", id), Glyph::Pencil, l.edit())
                        .small()
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.folder_dialog(folder_dialog::Edit::Group(Some(id)), w, cx)
                        })),
                ),
            )
    }
    fn folder_order(&self) -> reorder::Order {
        let mut order = vec![];
        let mut entries = HashMap::new();
        for (i, e) in self.config.entries.iter().enumerate() {
            entries.entry(e.group).or_insert_with(Vec::new).push(i);
        }
        for g in std::iter::once(None).chain(self.config.groups.iter().enumerate().map(Some)) {
            if let Some((i, g)) = g {
                order.push((Item::Group(g.id), i));
                if g.collapsed {
                    continue;
                }
            }
            let mut rows = entries.remove(&g.map(|(_, g)| g.id)).unwrap_or_default();
            match self.sort {
                1 => rows.sort_by_cached_key(|i| self.config.entries[*i].name.to_lowercase()),
                2 => rows.sort_by_key(|i| {
                    std::cmp::Reverse(
                        self.status
                            .get(&self.config.entries[*i].id)
                            .and_then(|v| v.as_ref().ok())
                            .map(|i| i.total),
                    )
                }),
                _ => (),
            }
            order.extend(rows.into_iter().map(|i| {
                let e = &self.config.entries[i];
                (Item::Entry(e.id, e.group), i)
            }));
        }
        std::rc::Rc::new(order)
    }

    pub(super) fn entry_list(
        &self,
        compact: bool,
        groups: HashMap<u64, Totals>,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let order = self
            .drag
            .as_ref()
            .map(|d| d.order.clone())
            .unwrap_or_else(|| self.folder_order());
        uniform_list(
            "entries",
            order.len(),
            cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                range
                    .filter_map(|i| {
                        let (item, index) = *order.get(i)?;
                        let content = match item {
                            Item::Group(_) => {
                                let group = s.config.groups.get(index)?;
                                (
                                    s.group_row(
                                        group,
                                        groups.get(&group.id).copied().unwrap_or_default(),
                                        cx,
                                    )
                                    .into_any_element(),
                                    group.name.clone(),
                                    Glyph::FolderOpen,
                                )
                            }
                            Item::Entry(_, group) => {
                                let last = order
                                    .get(i + 1)
                                    .is_none_or(|(next, _)| next.group() != group);
                                let entry = s.config.entries.get(index)?;
                                (
                                    s.row(entry, last, compact, cx).into_any_element(),
                                    entry.name.clone(),
                                    if entry.directory {
                                        Glyph::Folder
                                    } else {
                                        Glyph::File
                                    },
                                )
                            }
                        };
                        Some(s.drag_row(order.clone(), i, content, cx))
                    })
                    .collect()
            }),
        )
        .on_drag_move(cx.listener(move |s, _: &DragMoveEvent<Item>, w, cx| s.track_drag(w, cx)))
        .on_drop(cx.listener(|s, item: &Item, _, cx| s.drop_row(item, cx)))
        .track_scroll(&self.list)
        .flex_1()
        .min_h_0()
    }
}
