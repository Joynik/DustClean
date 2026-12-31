use super::*;

pub(super) fn cell(width: f32, label: impl Into<SharedString>) -> Div {
    div()
        .w(px(width))
        .flex_shrink_0()
        .text_right()
        .child(label.into())
}

fn folder_icon() -> Div {
    div()
        .w(px(30.))
        .h(px(22.))
        .relative()
        .child(
            div()
                .absolute()
                .top_0()
                .w(px(14.))
                .h(px(7.))
                .rounded(px(3.))
                .bg(rgb(0x2781ef)),
        )
        .child(
            div()
                .absolute()
                .top(px(3.))
                .w_full()
                .h(px(18.))
                .rounded(px(3.))
                .bg(rgb(0x448ffb)),
        )
        .child(
            div()
                .absolute()
                .top(px(6.))
                .w_full()
                .h(px(16.))
                .rounded(px(3.))
                .border_t_1()
                .border_color(rgb(0xd6edff))
                .bg(rgb(0x8ec5ff)),
        )
}

impl Workspace {
    fn summary(&self, n: &Totals, cx: &Context<Self>) -> Div {
        let l = self.text();
        let t = cx.theme();
        let total = n.selected + n.unchecked + n.kept;
        let segments = [
            (n.selected, t.primary, l.ready()),
            (n.unchecked, t.muted_foreground.opacity(0.38), l.off()),
            (n.kept, t.sidebar_accent_foreground.opacity(0.42), l.kept()),
        ];
        let size = bytes(n.selected);
        let (value, unit) = size.split_once(' ').unwrap_or((&size, ""));
        v_flex()
            .px_6()
            .py(px(16.))
            .gap_3()
            .flex_shrink_0()
            .child(
                h_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(32.))
                            .font_weight(FontWeight::BOLD)
                            .child(value.to_owned()),
                    )
                    .child(
                        div()
                            .pt_2()
                            .text_size(px(20.))
                            .font_weight(FontWeight::BOLD)
                            .child(unit.to_owned()),
                    )
                    .child(
                        div()
                            .pt_3()
                            .pl_2()
                            .text_color(t.muted_foreground)
                            .child(l.selected()),
                    )
                    .child(div().flex_1())
                    .when(self.scans.busy(), |d| {
                        d.child(
                            h_flex()
                                .id("folder-scan")
                                .accessibility_id("folder-scan")
                                .role(Role::ProgressIndicator)
                                .aria_label(l.scanning())
                                .gap_1p5()
                                .child(gpui_kit::component::spinner::Spinner::new().small())
                                .child(ui::note(l.scanning(), cx))
                                .test_support(),
                        )
                    })
                    .when(!self.scans.busy(), |d| {
                        let label = format!("{} {}", bytes(total), l.total());
                        d.child(
                            ui::note(label.clone(), cx)
                                .id("inventory-total")
                                .accessibility_id("inventory-total")
                                .role(Role::Label)
                                .aria_value(label)
                                .test_support(),
                        )
                    }),
            )
            .child(
                h_flex()
                    .h(px(11.))
                    .w_full()
                    .rounded(px(3.))
                    .overflow_hidden()
                    .when(total == 0, |d| d.bg(t.border))
                    .children(segments.iter().filter(|(b, _, _)| *b > 0).map(|(b, c, _)| {
                        div()
                            .w(relative(*b as f32 / total as f32))
                            .h_full()
                            .bg(*c)
                            .border_r_1()
                            .border_color(t.background)
                    })),
            )
            .child(
                h_flex()
                    .gap_4()
                    .text_size(px(12.))
                    .text_color(t.muted_foreground)
                    .children(segments.into_iter().map(|(b, c, label)| {
                        h_flex()
                            .gap_1p5()
                            .child(div().rounded(px(2.)).size(px(9.)).bg(c))
                            .child(format!("{} {label}", bytes(b)))
                    })),
            )
    }

    fn row_menu(
        &self,
        e: &Entry,
        cx: &Context<Self>,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + use<> {
        let l = self.text();
        let id = e.id;
        let path = e.path.clone();
        let missing = !matches!(self.status.get(&id), Some(Ok(_)));
        let weak = cx.weak_entity();
        let current = e.group;
        move |m, w, cx| {
            let path = path.clone();
            let clean = weak.clone();
            let preview = weak.clone();
            let edit = weak.clone();
            let remove = weak.clone();
            m.item(
                PopupMenuItem::new(l.clean())
                    .icon(Icon::new(Glyph::BrushCleaning))
                    .disabled(missing)
                    .on_click(move |_, _, cx| {
                        clean.update(cx, |s, cx| s.clean(Some(id), cx)).ok();
                    }),
            )
            .item(
                PopupMenuItem::new(l.preview())
                    .icon(Icon::new(Glyph::Eye))
                    .disabled(missing)
                    .on_click(move |_, _, cx| {
                        preview.update(cx, |s, cx| s.preview(Some(id), cx)).ok();
                    }),
            )
            .item(
                PopupMenuItem::new(l.edit())
                    .icon(Icon::new(Glyph::Pencil))
                    .on_click(move |_, w, cx| {
                        edit.update(cx, |s, cx| s.edit(Some(id), w, cx)).ok();
                    }),
            )
            .item(
                PopupMenuItem::new(l.reveal())
                    .icon(Icon::new(Glyph::FolderOpen))
                    .disabled(missing)
                    .on_click(move |_, _, cx| cx.reveal_path(&path)),
            )
            .when_some(weak.upgrade(), |m, owner| {
                let groups = &owner.read(cx).config.groups;
                if groups.is_empty() {
                    return m;
                }
                let choices = std::iter::once((None, l.ungroup().to_string()))
                    .chain(groups.iter().map(|g| (Some(g.id), g.name.clone())))
                    .collect::<Vec<_>>();
                let target = weak.clone();
                m.submenu_with_icon(
                    Some(Icon::new(Glyph::Folder)),
                    l.group(),
                    w,
                    cx,
                    move |mut sub, _, _| {
                        for (group, name) in &choices {
                            let view = target.clone();
                            let group = *group;
                            sub = sub.item(
                                PopupMenuItem::new(name.clone())
                                    .checked(group == current)
                                    .disabled(group == current)
                                    .on_click(move |_, _, cx| {
                                        view.update(cx, |s, cx| {
                                            s.move_item(
                                                reorder::Item::Entry(id, current),
                                                reorder::Target::end(group),
                                                cx,
                                            )
                                        })
                                        .ok();
                                    }),
                            )
                        }
                        sub
                    },
                )
            })
            .separator()
            .item(
                PopupMenuItem::new(l.remove())
                    .icon(Icon::new(Glyph::ListMinus))
                    .on_click(move |_, _, cx| {
                        remove
                            .update(cx, |s, cx| {
                                let mut c = s.config.clone();
                                c.entries.retain(|e| e.id != id);
                                if s.save(c, cx) {
                                    s.forget_entry(id);
                                }
                            })
                            .ok();
                    }),
            )
        }
    }

    pub(super) fn row(
        &self,
        e: &Entry,
        last: bool,
        compact: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let l = self.text();
        let t = cx.theme();
        let id = e.id;
        let data = self.status.get(&id);
        let i = data.and_then(|v| v.as_ref().ok());
        let valid = i.is_some();
        let note = match data {
            None => l.scanning(),
            Some(Err(_)) => l.missing(),
            Some(Ok(i)) if i.incomplete > 0 => l.partial(),
            _ => "",
        };
        let rules =
            e.keep.len() + e.include.len() + usize::from(!e.hidden) + usize::from(e.days.is_some());
        let label = if note.is_empty() {
            display(&e.path)
        } else {
            format!("{note} · {}", display(&e.path))
        };
        let size = |n: Option<u64>| n.map(bytes).unwrap_or_else(|| "—".into());
        h_flex()
            .id(("row", id))
            .w_full()
            .h(px(reorder::HEIGHT))
            .flex_shrink_0()
            .px_6()
            .hover(|d| d.bg(t.list_hover))
            .child(
                h_flex()
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .border_b_1()
                    .border_color(t.border)
                    .child(
                        div().w(px(32.)).child(
                            Checkbox::new(("select", id))
                                .accessibility_label(format!("{} · {}", l.item(), e.name))
                                .checked(valid && e.selected)
                                .disabled(!valid)
                                .on_change(
                                    cx.listener(move |s, v, _, cx| s.select(Some(id), *v, cx)),
                                ),
                        ),
                    )
                    .when(e.group.is_some(), |d| {
                        d.child(
                            div()
                                .relative()
                                .w(px(24.))
                                .flex_shrink_0()
                                .h_full()
                                .child(
                                    div()
                                        .absolute()
                                        .left(px(6.))
                                        .top_0()
                                        .h(relative(0.5))
                                        .w(px(13.))
                                        .rounded_bl_md()
                                        .border_l_1()
                                        .border_b_1()
                                        .border_color(t.sidebar_accent_foreground.opacity(0.38)),
                                )
                                .when(!last, |d| {
                                    d.child(
                                        div()
                                            .absolute()
                                            .left(px(6.))
                                            .top_0()
                                            .h_full()
                                            .w(px(1.))
                                            .bg(t.sidebar_accent_foreground.opacity(0.38)),
                                    )
                                }),
                        )
                    })
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_3()
                            .when(compact, |d| d.gap_1p5())
                            .when(matches!(data, Some(Err(_))), |d| d.opacity(0.55))
                            .child(
                                h_flex()
                                    .w(px(30.))
                                    .flex_shrink_0()
                                    .justify_center()
                                    .when(e.directory, |d| d.child(folder_icon()))
                                    .when(!e.directory, |d| {
                                        d.child(
                                            Icon::new(Glyph::File)
                                                .with_size(px(23.))
                                                .text_color(t.sidebar_accent_foreground),
                                        )
                                    }),
                            )
                            .child(
                                v_flex()
                                    .id(("entry-path", id))
                                    .tooltip(ui::hint(format!("{}\n{}", e.name, e.path.display())))
                                    .flex_1()
                                    .min_w_0()
                                    .pr_2()
                                    .gap_1()
                                    .child(
                                        div()
                                            .truncate()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(e.name.clone()),
                                    )
                                    .child(
                                        h_flex()
                                            .gap_1()
                                            .when(compact && rules > 0, |d| {
                                                d.child(
                                                    ui::note(format!("*{rules}"), cx)
                                                        .text_size(px(12.))
                                                        .flex_shrink_0(),
                                                )
                                            })
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .truncate()
                                                    .text_size(px(12.))
                                                    .text_color(t.muted_foreground)
                                                    .child(label),
                                            ),
                                    ),
                            ),
                    )
                    .when(!compact, |d| {
                        d.child(
                            h_flex()
                                .w(px(54.))
                                .gap_1()
                                .text_color(t.muted_foreground)
                                .text_size(px(13.))
                                .when(rules > 0, |d| {
                                    d.child(Icon::new(Glyph::Asterisk).small())
                                        .child(rules.to_string())
                                })
                                .when(rules == 0, |d| d.child("—")),
                        )
                    })
                    .child(
                        cell(84., size(i.map(|i| i.total)))
                            .text_color(t.muted_foreground)
                            .text_size(px(13.)),
                    )
                    .child(cell(84., size(i.map(|i| i.total - i.eligible))).text_sm())
                    .child(
                        cell(100., size(i.map(|i| i.eligible))).font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        h_flex().w(px(46.)).justify_end().child(
                            Button::new(("menu", id))
                                .tooltip(l.actions())
                                .accessibility_label(format!("{} · {}", l.actions(), e.name))
                                .ghost()
                                .small()
                                .icon(Icon::new(Glyph::Ellipsis))
                                .dropdown_menu_with_anchor(Anchor::TopRight, self.row_menu(e, cx)),
                        ),
                    ),
            )
            .context_menu(self.row_menu(e, cx))
    }

    pub(super) fn selected_drives(&self) -> Vec<&str> {
        self.config
            .entries
            .iter()
            .filter(|e| e.selected && matches!(self.status.get(&e.id), Some(Ok(_))))
            .filter_map(|e| self.drives.get(&e.id).map(String::as_str))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect()
    }
    pub(super) fn table(&self, compact: bool, cx: &Context<Self>) -> Div {
        let l = self.text();
        let t = cx.theme();
        let (n, groups) = self.totals();
        let empty = self.config.entries.is_empty() && self.config.groups.is_empty();
        let mut page = v_flex().flex_1().min_h_0();
        if empty {
            return page.child(
                v_flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .child(ghost(68., cx))
                    .child(
                        div()
                            .text_size(px(19.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(l.empty()),
                    )
                    .child(
                        div()
                            .text_color(t.muted_foreground)
                            .text_size(px(13.))
                            .child(l.hint()),
                    )
                    .child(self.add_button("pick", "pick-options", cx).mt_2()),
            );
        }
        page = page
            .child(self.summary(&n, cx))
            .child(
                h_flex()
                    .h(px(36.))
                    .flex_shrink_0()
                    .px_6()
                    .bg(t.muted)
                    .border_y_1()
                    .border_color(t.border)
                    .text_color(t.muted_foreground)
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(
                        div().w(px(32.)).child(
                            Checkbox::new("all")
                                .accessibility_label(l.select_entries())
                                .disabled(n.available == 0)
                                .checked(n.checked > 0 && n.checked == n.available)
                                .indeterminate(n.checked > 0 && n.checked < n.available)
                                .on_change(cx.listener(|s, v, _, cx| s.select(None, *v, cx))),
                        ),
                    )
                    .when(self.dragging_entry(), |d| {
                        d.drag_over::<reorder::Item>(|d, _, _, cx| {
                            d.bg(cx.theme().sidebar_accent)
                                .border_b_2()
                                .border_color(cx.theme().primary)
                        })
                        .on_drop(cx.listener(
                            |s, item: &reorder::Item, _, cx| {
                                s.move_item(*item, reorder::Target::end(None), cx)
                            },
                        ))
                    })
                    .child(div().flex_1().child(if self.dragging_entry() {
                        l.ungroup()
                    } else {
                        l.item()
                    }))
                    .when(!compact, |d| d.child(div().w(px(54.)).child(l.rules())))
                    .child(cell(84., l.size()))
                    .child(cell(84., l.kept()))
                    .child(cell(100., l.ready()))
                    .child(div().w(px(46.))),
            )
            .child(self.entry_list(compact, groups, cx));
        let drives = self.selected_drives();
        if !drives.is_empty() {
            page = page.child(
                div()
                    .id("external-drives")
                    .max_h(px(86.))
                    .overflow_y_scroll()
                    .child(ui::alert(
                        l.external().replace("{}", &drives.join(", ")),
                        cx,
                    )),
            );
        }
        page.child(
            ui::footer(cx)
                .child(self.preview_toggle(cx))
                .child(div().flex_1())
                .child(
                    Button::new("preview")
                        .ghost()
                        .flex_shrink_0()
                        .icon(Icon::new(Glyph::Eye))
                        .label(l.preview())
                        .disabled(n.checked == 0 || self.preparing)
                        .on_click(cx.listener(|s, _, _, cx| s.preview(None, cx))),
                )
                .child(self.clean_button(n.checked == 0 || self.preparing, cx)),
        )
    }
}
