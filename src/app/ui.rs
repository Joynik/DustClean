use super::*;
use gpui_kit::component::button::ButtonCustomVariant;

pub(super) fn icon(
    id: impl Into<ElementId>,
    glyph: Glyph,
    label: impl Into<SharedString>,
) -> Button {
    let label = label.into();
    Button::new(id)
        .ghost()
        .flex_shrink_0()
        .icon(Icon::new(glyph))
        .accessibility_label(label.clone())
        .tooltip(label)
}

pub(super) fn choice(id: impl Into<ElementId>, selected: bool, cx: &App) -> Button {
    let t = cx.theme();
    let mut button = Button::new(id)
        .ghost()
        .aria_selected(selected)
        .flex_shrink_0();
    if selected {
        let blue = t.sidebar_accent_foreground;
        button = button
            .custom(
                ButtonCustomVariant::new(cx)
                    .foreground(blue)
                    .hover(t.sidebar_accent.blend(blue.opacity(0.09)))
                    .active(t.sidebar_accent.blend(blue.opacity(0.16))),
            )
            .bg(t.sidebar_accent)
            .font_weight(FontWeight::SEMIBOLD);
    }
    button
}

pub(super) fn segments(cx: &App) -> Div {
    h_flex()
        .flex_shrink_0()
        .p(px(3.))
        .gap(px(2.))
        .rounded_lg()
        .bg(cx.theme().muted)
}

pub(super) fn heading(text: impl Into<SharedString>) -> Div {
    div().font_weight(FontWeight::SEMIBOLD).child(text.into())
}

pub(super) fn note(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(px(13.))
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

pub(super) fn section(label: &'static str, cx: &App) -> Div {
    v_flex().flex_shrink_0().gap_2().child(
        heading(label)
            .text_size(px(13.))
            .text_color(cx.theme().muted_foreground),
    )
}

pub(super) fn panel(cx: &App) -> Div {
    v_flex()
        .flex_shrink_0()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().background)
        .px_4()
}

pub(super) fn row(first: bool, cx: &App) -> Div {
    h_flex()
        .min_h(px(50.))
        .flex_shrink_0()
        .gap_3()
        .py_2()
        .when(!first, |d| d.border_t_1().border_color(cx.theme().border))
}

pub(super) fn label(glyph: Glyph, text: &'static str, cx: &App) -> Div {
    h_flex()
        .flex_1()
        .min_w_0()
        .gap_3()
        .child(
            Icon::new(glyph)
                .small()
                .text_color(cx.theme().muted_foreground),
        )
        .child(div().flex_1().min_w_0().child(text))
}

pub(super) fn footer(cx: &App) -> Div {
    h_flex()
        .flex_shrink_0()
        .min_h(px(64.))
        .px_5()
        .py_3()
        .gap_2()
        .border_t_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().background)
}

pub(super) fn info(text: impl Into<SharedString>, cx: &App) -> Div {
    h_flex()
        .flex_shrink_0()
        .gap_2()
        .child(
            Icon::new(Glyph::Info)
                .small()
                .text_color(cx.theme().sidebar_accent_foreground),
        )
        .child(note(text, cx).flex_1().min_w_0())
}

pub(super) fn empty(glyph: Glyph, title: &'static str, cx: &App) -> Div {
    v_flex()
        .flex_1()
        .items_center()
        .justify_center()
        .gap_2()
        .child(
            Icon::new(glyph)
                .with_size(px(30.))
                .text_color(cx.theme().muted_foreground),
        )
        .child(heading(title).text_size(px(16.)))
}

pub(super) fn alert(message: impl Into<SharedString>, cx: &App) -> Div {
    h_flex()
        .flex_shrink_0()
        .gap_2()
        .px_5()
        .py_2()
        .bg(cx.theme().danger.opacity(0.08))
        .child(
            Icon::new(Glyph::CircleAlert)
                .small()
                .text_color(cx.theme().danger),
        )
        .child(
            div()
                .min_w_0()
                .flex_1()
                .text_size(px(13.))
                .child(message.into()),
        )
}

pub(super) fn metric(glyph: Glyph, title: &'static str, value: String, ink: Hsla, cx: &App) -> Div {
    h_flex()
        .flex_1()
        .min_w_0()
        .gap_3()
        .child(Icon::new(glyph).with_size(px(18.)).text_color(ink))
        .child(
            v_flex()
                .gap_1()
                .child(note(title, cx))
                .child(heading(value).text_size(px(17.)).text_color(ink)),
        )
}

pub(super) fn hint(value: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let text = value.into();
    move |w, cx| {
        gpui_kit::component::tooltip::Tooltip::new(text.clone())
            .max_w(px(420.))
            .build(w, cx)
    }
}

pub(super) fn output(text: String, cx: &App) -> Div {
    div()
        .flex_shrink_0()
        .text_size(px(12.))
        .font_family("Menlo")
        .p_3()
        .rounded_md()
        .bg(cx.theme().muted)
        .child(text)
}
