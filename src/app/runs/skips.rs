use super::*;
use history::Skip;
use std::ops::Range;

impl Workspace {
    // Index zero is the current result. History is one-based and its disclosure
    // state resets whenever a new run shifts the record positions.
    pub(super) fn skipped_paths(
        &self,
        report: usize,
        reason: Skip,
        count: usize,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let key = (report, reason);
        let expanded = self.run.expanded.contains(&key);
        let l = self.text();
        let t = cx.theme();
        let title = match reason {
            Skip::Changed => l.changed_item(),
            Skip::Missing => l.unavailable_item(),
            Skip::NotEmpty => l.not_empty(),
            Skip::Drive => l.unknown(),
            Skip::Settings => l.settings_skip(),
            Skip::Scan => l.scan_skip(),
            Skip::Legacy => l.blocked(),
        };
        v_flex()
            .id(SharedString::from(format!("skips-{report}-{reason:?}")))
            .flex_shrink_0()
            .rounded_md()
            .border_1()
            .border_color(t.border)
            .overflow_hidden()
            .child(
                Button::new("toggle-skips")
                    .ghost()
                    .w_full()
                    .h(px(38.))
                    .aria_expanded(expanded)
                    .accessibility_label(format!("{title} · {count}"))
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .text_color(if expanded {
                                t.sidebar_accent_foreground
                            } else {
                                t.foreground
                            })
                            .child(
                                Icon::new(if expanded {
                                    Glyph::ChevronDown
                                } else {
                                    Glyph::ChevronRight
                                })
                                .small()
                                .text_color(t.sidebar_accent_foreground),
                            )
                            .child(div().min_w_0().flex_1().truncate().child(title))
                            .child(
                                div()
                                    .rounded_md()
                                    .bg(t.sidebar_accent)
                                    .text_color(t.sidebar_accent_foreground)
                                    .px_2()
                                    .py_0p5()
                                    .text_size(px(12.))
                                    .child(count.to_string()),
                            ),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if !s.run.expanded.remove(&key) {
                            s.run.expanded.insert(key);
                        }
                        cx.notify();
                    })),
            )
            .when(expanded, |d| {
                d.child(
                    uniform_list(
                        "paths",
                        count,
                        cx.processor(move |s, range: Range<usize>, _, cx| {
                            let summary = if report == 0 {
                                s.run.result.as_ref()
                            } else {
                                s.run.history.get(report - 1)
                            };
                            let Some(paths) = summary.and_then(|r| r.skips.get(&reason)) else {
                                return Vec::new();
                            };
                            range
                                .filter_map(|index| {
                                    paths.get(index).map(|path| s.skipped_path(index, path, cx))
                                })
                                .collect()
                        }),
                    )
                    .h(px(count.min(5) as f32 * 52.))
                    .w_full(),
                )
            })
    }

    fn skipped_path(&self, index: usize, path: &str, cx: &App) -> Div {
        let t = cx.theme();
        let full = path.to_owned();
        let name = Path::new(path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(path);
        h_flex()
            .w_full()
            .h(px(52.))
            .gap_2()
            .px_3()
            .border_t_1()
            .border_color(t.border)
            .hover(|d| d.bg(t.list_hover))
            .child(
                v_flex()
                    .id(("skipped-path", index))
                    .min_w_0()
                    .flex_1()
                    .gap_0p5()
                    .tooltip(ui::hint(full.clone()))
                    .role(Role::Label)
                    .aria_value(full.clone())
                    .child(div().truncate().text_size(px(13.)).child(name.to_owned()))
                    .child(ui::note(full.clone(), cx).text_size(px(12.)).truncate())
                    .test_support(),
            )
            .child(
                ui::icon(("copy-skip", index), Glyph::Copy, self.text().copy_path())
                    .small()
                    .on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(full.clone()))
                    }),
            )
    }
}
