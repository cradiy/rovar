use super::choose;
use crate::{
    app::App,
    ui::{self, Menu, center, icon, menu_button, row, shortcut_label},
};
use rovar_core::{shape::ShapeKind, tools::Tool};
use rovar_i18n::t;
use solor::{
    Context, Div, SharedString, Signal, Styled, div,
    keyboard::{
        Key,
        Modifier::{Secondary, Shift},
        Shortcut,
    },
    px, rgba, text,
};

#[derive(Clone, PartialEq)]
pub(super) struct ToolInfo {
    pub icon: &'static str,
    pub label: &'static str,
    shortcut: Option<Shortcut>,
}

impl ToolInfo {
    fn title(&self) -> &'static str {
        if self.label == "svg-import" {
            "SVG"
        } else {
            t(self.label)
        }
    }
}

pub(super) fn info(tool: Tool) -> ToolInfo {
    let (icon, label, shortcut) = match tool {
        Tool::Move => ("mouse-pointer-2", "tool-move", Some(Key::V.into())),
        Tool::Hand => ("hand", "tool-hand", Some(Key::H.into())),
        Tool::Board => ("frame", "artboard", Some(Key::F.into())),
        Tool::Rectangle => ("square", "shape-rectangle", Some(Key::R.into())),
        Tool::Line => ("minus", "shape-line", Some(Key::L.into())),
        Tool::Arrow => ("arrow-up-right", "shape-arrow", Some(Key::L.with(Shift))),
        Tool::Ellipse => ("circle", "shape-ellipse", Some(Key::O.into())),
        Tool::Polygon => ("triangle", "shape-polygon", None),
        Tool::Star => ("star", "shape-star", None),
        Tool::Svg => ("file-code", "svg-import", None),
        Tool::Image => (
            "image",
            "shape-image",
            Some(Key::K.with(Secondary).with(Shift)),
        ),
        Tool::Video => ("film", "shape-video", None),
        Tool::Audio => ("music", "shape-audio", None),
        Tool::Bezier => ("pen-tool", "tool-pen", Some(Key::P.into())),
        Tool::Pencil => ("pencil", "tool-pencil", Some(Key::P.with(Shift))),
        Tool::Text => ("type", "text-box", Some(Key::T.into())),
    };
    ToolInfo {
        icon,
        label,
        shortcut,
    }
}

fn shape_info(kind: ShapeKind) -> ToolInfo {
    info(match kind {
        ShapeKind::Rectangle => Tool::Rectangle,
        ShapeKind::Ellipse => Tool::Ellipse,
        ShapeKind::Star => Tool::Star,
        ShapeKind::Polygon => Tool::Polygon,
        ShapeKind::Pen => Tool::Pencil,
        ShapeKind::Bezier => Tool::Bezier,
        ShapeKind::Line => Tool::Line,
        ShapeKind::Arrow => Tool::Arrow,
        ShapeKind::Image => Tool::Image,
        ShapeKind::Svg => Tool::Svg,
        ShapeKind::Video => Tool::Video,
        ShapeKind::Audio => Tool::Audio,
    })
}

pub fn shape_label(kind: ShapeKind) -> &'static str {
    shape_info(kind).title()
}

pub fn shape_symbol(kind: ShapeKind) -> &'static str {
    shape_info(kind).icon
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToolGroup {
    Navigation,
    Shapes,
    Pen,
}

impl ToolGroup {
    pub(super) fn items(self) -> &'static [Tool] {
        match self {
            Self::Navigation => &[Tool::Move, Tool::Hand],
            Self::Shapes => &[
                Tool::Rectangle,
                Tool::Line,
                Tool::Arrow,
                Tool::Ellipse,
                Tool::Polygon,
                Tool::Star,
                Tool::Svg,
                Tool::Image,
                Tool::Video,
                Tool::Audio,
            ],
            Self::Pen => &[Tool::Bezier, Tool::Pencil],
        }
    }

    fn selection(self, app: App, cx: &mut Context<'_>) -> Signal<Tool> {
        app.state
            .derived(cx, move |s| {
                let Some(editor) = s.editor() else {
                    return self.items()[0];
                };
                match self {
                    Self::Navigation if editor.tools.hand => Tool::Hand,
                    Self::Navigation => Tool::Move,
                    Self::Shapes => editor.tools.shape,
                    Self::Pen => editor.tools.pen,
                }
            })
            .expect("selected tool")
    }

    pub fn menu(self, app: App, cx: &mut Context<'_>, popup: Div) -> Div {
        let c = app.colors;
        let selected = self.selection(app, cx);
        let width = if self == Self::Shapes { 304. } else { 216. };
        let mut popup = popup.w(px(width)).bg(c.input).text_size(px(13.));
        for &tool in self.items() {
            let item = info(tool);
            let check = icon("check", 15.)
                .opacity(selected.map(move |value| if *value == tool { 1. } else { 0. }));
            let hover = cx.signal(false);
            popup = popup.child(
                row()
                    .h(px(36.))
                    .flex_shrink(0.)
                    .px(px(8.))
                    .gap(px(10.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .bg(hover.map(move |over| if *over { c.hover } else { rgba(0) }))
                    .on_hover(move |over, cx| cx.set(hover, over))
                    .child(center().w(px(16.)).flex_shrink(0.).child(check))
                    .child(icon(item.icon, 19.))
                    .child(text(item.title()).flex_1().min_w(px(0.)).truncate())
                    .children(
                        item.shortcut
                            .map(|keys| text(shortcut_label(keys)).text_color(c.muted)),
                    )
                    .on_click(move |cx| choose(app, cx, tool)),
            );
        }
        popup
    }
}

pub fn toolbar(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let active = app
        .state
        .derived(cx, |s| {
            s.editor().map(|e| e.tools.active(s.gesture.text.is_some()))
        })
        .expect("active tool");
    let button = |current: Signal<Tool>, cx: &mut Context<'_>| {
        let hover = cx.signal(false);
        let state = cx
            .derived(move |r| Ok((*r.read(active)? == Some(*r.read(current)?), *r.read(hover)?)))
            .expect("tool state");
        let item = current
            .derived(cx, |&tool| info(tool))
            .expect("toolbar item");
        let target = center()
            .size(px(40.))
            .rounded(px(8.))
            .cursor_pointer()
            .bg(state.map(move |(active, hover)| {
                if *active {
                    c.accent
                } else if *hover {
                    c.hover
                } else {
                    rgba(0)
                }
            }))
            .text_color(state.map(move |(active, _)| if *active { c.on_accent } else { c.text }))
            .on_hover(move |v, cx| cx.set(hover, v))
            .on_click(move |cx| choose(app, cx, *cx.read(current)?))
            .child(icon(item.map(|i| i.icon), 23.));
        ui::hint(item.map(|i| SharedString::from(i.title())), target)
            .shortcut(item.map(|i| {
                i.shortcut
                    .clone()
                    .map(shortcut_label)
                    .unwrap_or_default()
                    .into()
            }))
            .disabled(app.menu.map(Option::is_some))
    };
    let group = |group: ToolGroup, cx: &mut Context<'_>| {
        let menu = Menu::Tools(group);
        let hover = cx.signal(false);
        let highlighted = cx
            .derived(move |r| Ok(*r.read(hover)? || *r.read(app.menu)? == Some(menu)))
            .expect("tool menu highlight");
        let trigger = center()
            .w(px(18.))
            .h(px(40.))
            .rounded(px(5.))
            .bg(highlighted.map(move |on| if *on { c.hover } else { rgba(0) }))
            .on_hover(move |over, cx| cx.set(hover, over))
            .text_color(c.muted)
            .child(icon("chevron-down", 12.));
        row()
            .gap(px(2.))
            .child(button(group.selection(app, cx), cx))
            .child(menu_button(app, menu, trigger))
    };
    let bar = ui::floating_toolbar(c, 14.)
        .h(px(56.))
        .p(px(7.))
        .child(group(ToolGroup::Navigation, cx))
        .child(div().w(px(1.)).h(px(24.)).mx(px(2.)).bg(c.border))
        .child(button(cx.signal(Tool::Board), cx))
        .child(group(ToolGroup::Shapes, cx))
        .child(group(ToolGroup::Pen, cx))
        .child(button(cx.signal(Tool::Text), cx));
    div()
        .absolute()
        .inset_x(px(0.))
        .pointer_events(solor::style::PointerEvents::None)
        .bottom(px(18.))
        .flex_row()
        .justify_center()
        .child(bar.child(crate::inspector::boolean_button(app, cx, true)))
}
