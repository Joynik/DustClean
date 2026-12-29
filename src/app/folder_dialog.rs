use super::*;
use dustclean::storage::Group;
use gpui_kit::component::dialog::{Confirm, DialogFooter};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Clone, Copy)]
pub(super) enum Edit {
    Path,
    Group(Option<u64>),
}

impl Workspace {
    pub(super) fn folder_dialog(&self, edit: Edit, w: &mut Window, cx: &mut Context<Self>) {
        let l = self.text();
        let (title, label, action, icon) = match edit {
            Edit::Path => (
                l.manual().trim_end_matches('…'),
                l.location(),
                l.add(),
                Glyph::TextCursorInput,
            ),
            Edit::Group(None) => (l.new_group(), l.group_name(), l.create(), Glyph::FolderPlus),
            Edit::Group(Some(_)) => (l.edit_group(), l.group_name(), l.save(), Glyph::FolderOpen),
        };
        let field = cx.new(|cx| {
            let input = InputState::new(w, cx);
            match edit {
                Edit::Path => input.placeholder("~/Downloads/Archive"),
                Edit::Group(Some(id)) => input.default_value(
                    self.config
                        .groups
                        .iter()
                        .find(|g| g.id == id)
                        .map(|g| g.name.clone())
                        .unwrap_or_default(),
                ),
                Edit::Group(None) => input,
            }
        });
        let weak = cx.weak_entity();
        let initial = Cell::new(true);
        let error = Rc::new(RefCell::new(None::<String>));
        w.open_dialog(cx, move |dialog, w, cx| {
            if initial.replace(false) {
                field.focus_handle(cx).focus(w, cx)
            }
            let owner = weak.clone();
            let accept = weak.clone();
            let input = field.clone();
            let failure = error.clone();
            dialog
                .centered()
                .width(px(420.))
                .title(title)
                .close_button(false)
                .child(
                    v_flex()
                        .gap_2()
                        .child(label)
                        .child(Input::new(&field).prefix(Icon::new(icon).small()))
                        .when(matches!(edit, Edit::Path), |d| {
                            d.child(ui::note(l.home_hint(), cx))
                        })
                        .when_some(error.borrow().clone(), |d, e| d.child(ui::alert(e, cx))),
                )
                .footer(
                    DialogFooter::new()
                        .when_some(
                            match edit {
                                Edit::Group(id) => id,
                                _ => None,
                            },
                            |d, id| {
                                d.child(
                                    ui::icon("remove-group", Glyph::Trash, l.remove()).on_click(
                                        move |_, w, cx| {
                                            if owner
                                                .update(cx, |s, cx| s.remove_group(id, cx))
                                                .unwrap_or(false)
                                            {
                                                w.close_dialog(cx)
                                            }
                                        },
                                    ),
                                )
                                .child(div().flex_1())
                            },
                        )
                        .child(
                            Button::new("cancel")
                                .label(l.cancel())
                                .on_click(|_, w, cx| w.close_dialog(cx)),
                        )
                        .child(Button::new("submit").primary().label(action).on_click(
                            |_, w, cx| {
                                w.dispatch_action(Box::new(Confirm { secondary: false }), cx)
                            },
                        )),
                )
                .on_ok(move |_, w, cx| {
                    let value = input.read(cx).value().trim().to_owned();
                    let result = accept
                        .update(cx, |s, cx| s.submit_folder(edit, value, cx))
                        .unwrap_or(Ok(()));
                    if let Err(e) = result {
                        failure.replace(Some(l.describe(&e)));
                        input.focus_handle(cx).focus(w, cx);
                        w.refresh();
                        return false;
                    }
                    true
                })
        });
    }

    fn remove_group(&mut self, id: u64, cx: &mut Context<Self>) -> bool {
        let mut config = self.config.clone();
        config.groups.retain(|g| g.id != id);
        for e in &mut config.entries {
            if e.group == Some(id) {
                e.group = None
            }
        }
        self.save(config, cx)
    }

    fn submit_folder(
        &mut self,
        edit: Edit,
        value: String,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        match edit {
            Edit::Path => {
                let p = PathBuf::from(value);
                let path = if let Ok(rest) = p.strip_prefix("~")
                    && let Some(home) = std::env::home_dir()
                {
                    home.join(rest)
                } else {
                    p
                };
                self.add(vec![path], cx);
            }
            Edit::Group(id) => {
                let mut c = self.config.clone();
                if value.is_empty()
                    || c.groups
                        .iter()
                        .any(|g| Some(g.id) != id && g.name.to_lowercase() == value.to_lowercase())
                {
                    return Err(self.text().invalid_group().into());
                }
                if let Some(g) = c.groups.iter_mut().find(|g| Some(g.id) == id) {
                    g.name = value;
                } else {
                    let id = c
                        .groups
                        .iter()
                        .map(|g| g.id)
                        .max()
                        .unwrap_or(0)
                        .saturating_add(1);
                    c.groups.push(Group {
                        id,
                        name: value,
                        collapsed: false,
                    })
                }
                if self.save(c, cx) && id.is_none() {
                    self.list.scroll_to_bottom()
                }
            }
        }
        self.error.take().map_or(Ok(()), Err)
    }
}
