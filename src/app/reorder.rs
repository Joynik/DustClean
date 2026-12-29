use super::*;

pub(super) const HEIGHT: f32 = 66.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Item {
    Entry(u64, Option<u64>),
    Group(u64),
}
impl Item {
    pub fn group(self) -> Option<u64> {
        match self {
            Self::Entry(_, g) => g,
            Self::Group(id) => Some(id),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Target {
    pub group: Option<u64>,
    anchor: Option<u64>,
    after: bool,
    line: usize,
}

impl Target {
    pub fn end(group: Option<u64>) -> Self {
        Self {
            group,
            anchor: None,
            after: true,
            line: 0,
        }
    }
}

pub(super) type Order = std::rc::Rc<Vec<(Item, usize)>>;

pub(super) struct Drag {
    pub order: Order,
    source: Item,
    target: Option<Target>,
    scroll_pending: bool,
}

struct Lift {
    name: String,
    icon: Glyph,
    offset: Point<Pixels>,
    owner: WeakEntity<Workspace>,
}

impl Render for Lift {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.theme();
        let p = w.mouse_position();
        let x = if p.x + px(248.) > w.viewport_size().width {
            -244.
        } else {
            12.
        };
        let y = if p.y + px(82.) > w.viewport_size().height {
            -80.
        } else {
            12.
        };
        let label = self.owner.upgrade().and_then(|view| {
            let s = view.read(cx);
            let drag = s.drag.as_ref()?;
            let target = drag.target?;
            Some(match target.group {
                Some(id) => {
                    let group = s.config.groups.iter().find(|g| g.id == id)?;
                    let verb = match drag.source {
                        Item::Entry(..) => s.text().into_group(),
                        Item::Group(_) if target.after => s.text().place_after(),
                        Item::Group(_) => s.text().place_before(),
                    };
                    format!("{verb} «{}»", group.name)
                }
                None => s.text().ungroup().to_owned(),
            })
        });
        h_flex()
            .relative()
            .left(self.offset.x + px(x))
            .top(self.offset.y + px(y))
            .w(px(232.))
            .rounded_lg()
            .p_3()
            .gap_3()
            .bg(t.popover)
            .shadow_lg()
            .border_1()
            .border_color(t.sidebar_accent_foreground.opacity(0.5))
            .text_color(t.sidebar_accent_foreground)
            .child(Icon::new(self.icon).with_size(px(24.)))
            .child(
                v_flex()
                    .min_w_0()
                    .flex_1()
                    .child(
                        ui::heading(self.name.clone())
                            .text_size(px(14.))
                            .text_color(t.foreground)
                            .truncate(),
                    )
                    .when_some(label, |d, label| {
                        d.child(div().text_size(px(12.)).truncate().child(label))
                    }),
            )
    }
}

fn destination(order: &[(Item, usize)], source: Item, y: f32) -> Option<Target> {
    let n = (y / HEIGHT).min(order.len().checked_sub(1)? as f32);
    let i = n as usize;
    let item = order[i].0;
    if item == source {
        return None;
    }
    let group = item.group();
    let after = y > (i as f32 + 0.5) * HEIGHT;
    match source {
        Item::Group(id) => {
            if group? == id {
                return None;
            }
            let start = order.iter().position(|(r, _)| r.group() == group)?;
            let end = order.iter().rposition(|(r, _)| r.group() == group)? + 1;
            let after = y > (start + end) as f32 * HEIGHT / 2.;
            Some(Target {
                group,
                anchor: None,
                after,
                line: if after { end } else { start },
            })
        }
        Item::Entry(..) => match item {
            Item::Group(_) => Some(Target {
                group,
                anchor: None,
                after: false,
                line: i + 1,
            }),
            Item::Entry(id, _) => Some(Target {
                group,
                anchor: Some(id),
                after,
                line: i + usize::from(after),
            }),
        },
    }
}

fn apply(c: &mut Config, source: Item, target: Target) -> Option<()> {
    match source {
        Item::Group(id) => {
            let other = target.group?;
            if other == id {
                return None;
            }
            let index = c.groups.iter().position(|g| g.id == id)?;
            let g = c.groups.remove(index);
            let at = c.groups.iter().position(|g| g.id == other)?;
            c.groups.insert(at + usize::from(target.after), g);
        }
        Item::Entry(id, _) => {
            let index = c.entries.iter().position(|e| e.id == id)?;
            let mut e = c.entries.remove(index);
            e.group = target.group;
            if let Some(group) = target.group {
                c.groups.iter_mut().find(|g| g.id == group)?.collapsed = false;
            }
            let at = if let Some(anchor) = target.anchor {
                c.entries
                    .iter()
                    .position(|e| e.id == anchor && e.group == target.group)?
                    + usize::from(target.after)
            } else if target.after {
                c.entries.len()
            } else {
                c.entries
                    .iter()
                    .position(|e| e.group == target.group)
                    .unwrap_or(c.entries.len())
            };
            c.entries.insert(at, e)
        }
    }
    Some(())
}

impl Workspace {
    pub(super) fn move_item(&mut self, source: Item, target: Target, cx: &mut Context<Self>) {
        self.drag = None;
        let mut config = self.config.clone();
        if apply(&mut config, source, target).is_some() && config != self.config {
            self.save(config, cx);
        }
        cx.notify()
    }

    pub(super) fn dragging_entry(&self) -> bool {
        self.drag
            .as_ref()
            .is_some_and(|d| matches!(d.source, Item::Entry(..)))
    }

    pub(super) fn group_target(&self, id: u64) -> bool {
        self.drag
            .as_ref()
            .and_then(|d| d.target)
            .is_some_and(|t| t.group == Some(id))
    }

    pub(super) fn drag_row(
        &self,
        order: Order,
        index: usize,
        content: (AnyElement, String, Glyph),
        cx: &Context<Self>,
    ) -> AnyElement {
        let weak = cx.weak_entity();
        let (content, name, icon) = content;
        let t = cx.theme();
        let item = order[index].0;
        let drag = self.drag.as_ref();
        let lifting = drag.is_some_and(|d| {
            d.source == item || matches!(d.source, Item::Group(id) if item.group() == Some(id))
        });
        let target = drag
            .and_then(|d| d.target)
            .filter(|t| t.line == index + 1 || t.line == 0 && index == 0);
        div()
            .relative()
            .id(match item {
                Item::Entry(id, _) => ("drag-entry", id),
                Item::Group(id) => ("drag-group", id),
            })
            .h(px(HEIGHT))
            .w_full()
            .when(self.sort == 0, |d| {
                d.on_drag(item, move |source, offset, _, cx| {
                    weak.update(cx, |s, cx| {
                        s.drag = Some(Drag {
                            order: order.clone(),
                            source: *source,
                            target: None,
                            scroll_pending: false,
                        });
                        cx.notify()
                    })
                    .ok();
                    cx.new(|_| Lift {
                        name: name.clone(),
                        icon,
                        offset,
                        owner: weak.clone(),
                    })
                })
            })
            .child(div().when(lifting, |d| d.opacity(0.36)).child(content))
            .when(self.sort == 0, |d| {
                d.child(
                    div()
                        .absolute()
                        .left(px(6.))
                        .top(px(25.))
                        .cursor_grab()
                        .child(
                            Icon::new(Glyph::GripVertical)
                                .small()
                                .text_color(t.muted_foreground.opacity(0.55)),
                        ),
                )
            })
            .when_some(target, |d, target| {
                d.child(
                    div()
                        .absolute()
                        .left(px(if self.dragging_entry() && target.group.is_some() {
                            80.
                        } else {
                            24.
                        }))
                        .right(px(20.))
                        .h(px(2.))
                        .bg(t.primary)
                        .when(target.line == 0, |d| d.top_0())
                        .when(target.line != 0, |d| d.bottom_0())
                        .child(
                            div()
                                .absolute()
                                .left(px(-3.))
                                .top(px(-3.))
                                .size(px(8.))
                                .rounded_full()
                                .bg(t.background)
                                .border_1()
                                .border_color(t.primary),
                        ),
                )
            })
            .into_any_element()
    }

    pub(super) fn track_drag(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.as_mut() else {
            return;
        };
        let previous = drag.target;
        if !cx.has_active_drag() {
            self.drag = None;
            cx.notify();
            return;
        }
        let scroll = self.list.0.borrow().base_handle.clone();
        let bounds = scroll.bounds();
        let p = w.mouse_position();
        drag.target = None;
        if bounds.contains(&p) {
            let offset = scroll.offset();
            let y = p.y - bounds.origin.y;
            let dy = if y < px(20.) {
                6.
            } else if y > bounds.size.height - px(20.) {
                -6.
            } else {
                0.
            };
            let next = (offset.y + px(dy)).clamp(-scroll.max_offset().y, px(0.));
            drag.target = destination(&drag.order, drag.source, (y - next).into());
            if next != offset.y && !drag.scroll_pending {
                drag.scroll_pending = true;
                scroll.set_offset(point(offset.x, next));
                let weak = cx.weak_entity();
                w.on_next_frame(move |w, cx| {
                    weak.update(cx, |s, cx| {
                        if let Some(drag) = s.drag.as_mut()
                            && drag.scroll_pending
                        {
                            drag.scroll_pending = false;
                            s.track_drag(w, cx)
                        }
                    })
                    .ok();
                });
            }
        }
        if previous != drag.target {
            cx.notify()
        }
    }
    pub(super) fn drop_row(&mut self, source: &Item, cx: &mut Context<Self>) {
        if let Some(drag) = self.drag.take()
            && drag.source == *source
            && let Some(target) = drag.target
        {
            self.move_item(*source, target, cx)
        }
        cx.notify()
    }
}
