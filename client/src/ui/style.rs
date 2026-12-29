use super::*;
use gpui_component::{IconName, IconNamed, scroll::ScrollableElement};
use std::borrow::Cow;

pub(super) struct Assets;
impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok((path==IconName::Check.path().as_ref()).then(||Cow::Borrowed(
            br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M4 12l5 5L20 6" fill="none" stroke="black" stroke-width="3" stroke-linecap="round"/></svg>"#.as_slice()
        )))
    }
    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(vec![])
    }
}

pub(super) const INK: u32 = 0x182e39;
pub(super) const MUTED: u32 = 0x526976;
pub(super) const TEAL: u32 = 0x006759;
pub(super) const TINT: u32 = 0xe5f5f1;
pub(super) const LINE: u32 = 0xd8e2e5;
pub(super) const BG: u32 = 0xf2f6f7;
pub(super) const WHITE: u32 = 0xffffff;
pub(super) const RUST: u32 = 0x983c22;
pub(super) const WARM: u32 = 0xfff2e9;
pub(super) const DRIVE: &str = "M3 13l2-8a2 2 0 012-1h10a2 2 0 012 1l2 8M5 12h14a2 2 0 012 2v4a2 2 0 01-2 2H5a2 2 0 01-2-2v-4a2 2 0 012-2zM7 16h1m3 0h1";
pub(super) const SERVER: &str = "M5 3h14a2 2 0 012 2v4a2 2 0 01-2 2H5a2 2 0 01-2-2V5a2 2 0 012-2zM5 13h14a2 2 0 012 2v4a2 2 0 01-2 2H5a2 2 0 01-2-2v-4a2 2 0 012-2zM7 7h.8M7 17h.8M14 7h3m-3 10h3";
pub(super) const PC: &str =
    "M4 4h16a1 1 0 011 1v10a1 1 0 01-1 1H4a1 1 0 01-1-1V5a1 1 0 011-1zM12 16v4m-5 0h10";
pub(super) const CHECK: &str = "M4 12l5 5L20 6";
pub(super) const WARN: &str = "M12 8v5m0 3v.1M21 12a9 9 0 11-18 0 9 9 0 0118 0z";

pub(super) fn glyph(path: &str, size: f32, color: u32) -> Svg {
    let data = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round"><path d="{path}"/></svg>"#
    );
    svg()
        .data(data.as_bytes())
        .size(px(size))
        .flex_shrink_0()
        .text_color(rgb(color))
}
pub(super) fn symbol(path: &str) -> Div {
    row()
        .justify_center()
        .size(px(38.))
        .flex_shrink_0()
        .bg(rgb(TINT))
        .rounded_lg()
        .child(glyph(path, 23., TEAL))
}
pub(super) fn column() -> Div {
    div().flex().flex_col().min_w_0().gap_2()
}
pub(super) fn row() -> Div {
    div().flex().items_center().min_w_0().gap_3()
}
pub(super) fn hint(text: impl Into<SharedString>) -> Div {
    div()
        .text_color(rgb(MUTED))
        .text_size(px(13.))
        .child(text.into())
}
pub(super) fn strong(text: impl Into<SharedString>) -> Div {
    div().font_weight(FontWeight::SEMIBOLD).child(text.into())
}
pub(super) fn heading(text: impl Into<SharedString>) -> Div {
    strong(text).text_size(px(22.))
}
pub(super) fn block() -> Div {
    column()
        .bg(rgb(WHITE))
        .rounded_xl()
        .border_1()
        .border_color(rgb(LINE))
        .flex_shrink_0()
}
pub(super) fn tag(text: impl Into<SharedString>, fg: u32, bg: u32) -> Div {
    row()
        .gap_2()
        .flex_shrink_0()
        .rounded_full()
        .px_3()
        .py_1()
        .bg(rgb(bg))
        .text_color(rgb(fg))
        .text_size(px(13.))
        .child(div().size(px(7.)).rounded_full().bg(rgb(fg)))
        .child(text.into())
}
pub(super) fn notice(text: impl Into<SharedString>, warning: bool) -> Div {
    let (fg, bg) = if warning {
        (RUST, WARM)
    } else {
        (0x345963, 0xe9f1f5)
    };
    row()
        .gap_2()
        .flex_shrink_0()
        .rounded_md()
        .px_3()
        .py_2()
        .bg(rgb(bg))
        .text_color(rgb(fg))
        .text_sm()
        .child(glyph(WARN, 17., fg))
        .child(div().min_w_0().flex_1().child(text.into()))
}
pub(super) fn fixed(width: f32) -> Div {
    div().w(px(width)).flex_shrink_0()
}
// Keep the complete identifier visible before changing a disk, even at minimum width.
pub(super) fn disk_title(name: &str) -> Div {
    if name.is_ascii() && name.len() > 24 {
        column()
            .gap_0()
            .font_family("Consolas")
            .text_size(px(15.))
            .children(
                name.as_bytes()
                    .chunks(24)
                    .map(|s| strong(String::from_utf8_lossy(s).into_owned())),
            )
    } else {
        strong(name.to_owned()).text_size(px(18.)).truncate()
    }
}
pub(super) fn scroller(id: &'static str, content: Div) -> Div {
    div().flex_1().min_h_0().min_w_0().child(
        div()
            .size_full()
            .child(content)
            .overflow_y_scrollbar()
            .id(id),
    )
}
pub(super) fn footer() -> Div {
    row()
        .flex_shrink_0()
        .border_t_1()
        .border_color(rgb(LINE))
        .px_5()
        .py_3()
        .bg(rgb(WHITE))
        .justify_end()
}
pub(super) fn spaced() -> Div {
    div().flex_1().min_w_0()
}
pub(super) fn framed(id: &'static str, content: Div, actions: Div) -> Div {
    block()
        .flex_1()
        .min_h_0()
        .gap_0()
        .overflow_hidden()
        .child(scroller(id, content.px_5().py_3().gap_3()))
        .child(actions)
}
