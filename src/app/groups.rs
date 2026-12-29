use super::*;
use dustclean::storage::Group;
#[derive(Clone)]
pub(super) struct Drag(pub bool, pub u64, pub String);
impl Render for Drag {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().bg(cx.theme().popover).p_2().child(self.2.clone())
    }
}
impl Workspace {
    pub(super) fn folder_menu(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let l = self.text();
        let weak = cx.weak_entity();
        let current = self.sort;
        Button::new("organize")
            .ghost()
            .icon(Icon::new(Glyph::Ellipsis))
            .tooltip(l.sort_order())
            .accessibility_label(l.sort_order())
            .dropdown_menu_with_anchor(Anchor::TopRight, move |m, _, _| {
                let new = weak.clone();
                let path = weak.clone();
                let mut menu = m
                    .item(
                        PopupMenuItem::new(l.manual())
                            .icon(Icon::new(Glyph::FolderOpen))
                            .on_click(move |_, w, cx| {
                                path.update(cx, |s, cx| s.manual(w, cx)).ok();
                            }),
                    )
                    .item(
                        PopupMenuItem::new(l.new_group())
                            .icon(Icon::new(Glyph::FolderPlus))
                            .on_click(move |_, w, cx| {
                                new.update(cx, |s, cx| s.edit_group(None, w, cx)).ok();
                            }),
                    )
                    .separator();
                for (sort, title) in [(0, l.order()), (1, l.by_name()), (2, l.sort())] {
                    let view = weak.clone();
                    menu = menu.item(PopupMenuItem::new(title).checked(current == sort).on_click(
                        move |_, _, cx| {
                            view.update(cx, |s, cx| {
                                s.sort = sort;
                                cx.notify()
                            })
                            .ok();
                        },
                    ))
                }
                menu
            })
    }
    fn edit_group(&mut self, g: Option<&Group>, w: &mut Window, cx: &mut Context<Self>) {
        let value = g.map(|g| g.name.clone()).unwrap_or_default();
        self.editor = Some(forms::Editor::Group(
            g.map(|g| g.id),
            cx.new(|cx| InputState::new(w, cx).default_value(value)),
        ));
        cx.notify()
    }
    pub(super) fn reorder(&mut self, source: &Drag, group: bool, id: u64, cx: &mut Context<Self>) {
        if source.0 == group && source.1 == id {
            return;
        }
        let mut c = self.config.clone();
        if source.0 {
            if !group {
                return;
            }
            let Some(index) = c.groups.iter().position(|g| g.id == source.1) else {
                return;
            };
            let Some(target) = c.groups.iter().position(|g| g.id == id) else {
                return;
            };
            let g = c.groups.remove(index);
            c.groups.insert(target, g)
        } else {
            let Some(index) = c.entries.iter().position(|g| g.id == source.1) else {
                return;
            };
            let mut e = c.entries.remove(index);
            if group {
                e.group = Some(id);
                c.entries.push(e)
            } else {
                let Some(target) = c.entries.iter().position(|g| g.id == id) else {
                    return;
                };
                e.group = c.entries[target].group;
                c.entries
                    .insert(if index <= target { target + 1 } else { target }, e);
            }
        }
        self.sort = 0;
        self.save(c, cx);
    }
    fn group_row(&self, g: &Group, cx: &Context<Self>) -> impl IntoElement + use<> {
        let id = g.id;
        let l = self.text();
        let edit = g.clone();
        let mut total = 0;
        let mut count = 0;
        let mut selected = 0;
        for e in self.config.entries.iter().filter(|e| e.group == Some(id)) {
            if let Some(Ok(i)) = self.status.get(&e.id) {
                total += i.total;
                count += 1;
                selected += usize::from(e.selected)
            }
        }
        h_flex()
            .id(("group", id))
            .w_full()
            .h(px(66.))
            .bg(cx.theme().muted)
            .gap_2()
            .px_6()
            .on_drag(Drag(true, id, g.name.clone()), |v, _, _, cx| {
                cx.new(|_| v.clone())
            })
            .on_drop(cx.listener(move |s, v: &Drag, _, cx| s.reorder(v, true, id, cx)))
            .child(
                Checkbox::new(("check-group", id))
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
                div()
                    .id(("group-name", id))
                    .tooltip(ui::hint(g.name.clone()))
                    .flex_1()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(g.name.clone()),
            )
            .child(bytes(total))
            .child(
                ui::icon(("rename", id), Glyph::Pencil, l.edit())
                    .on_click(cx.listener(move |s, _, w, cx| s.edit_group(Some(&edit), w, cx))),
            )
    }
    pub(super) fn entry_list(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let mut order = vec![];
        let mut entries = HashMap::new();
        for (i, e) in self.config.entries.iter().enumerate() {
            entries.entry(e.group).or_insert_with(Vec::new).push(i);
        }
        for g in std::iter::once(None).chain(self.config.groups.iter().enumerate().map(Some)) {
            if let Some((i, g)) = g {
                order.push((true, i));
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
            order.extend(rows.into_iter().map(|i| (false, i)));
        }
        uniform_list(
            "entries",
            order.len(),
            cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                range
                    .filter_map(|i| {
                        let (group, index) = *order.get(i)?;
                        Some(if group {
                            s.group_row(s.config.groups.get(index)?, cx)
                                .into_any_element()
                        } else {
                            s.row(s.config.entries.get(index)?, cx).into_any_element()
                        })
                    })
                    .collect()
            }),
        )
        .flex_1()
        .min_h_0()
    }
}
