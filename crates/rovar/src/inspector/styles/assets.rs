use super::{App, Field, Scope, fill, matches_color, paints, selected};
use crate::{
    layers,
    ui::{alpha, button, center, icon, icons, row, show},
};
use rovar_core::paint::ColorStyle;
use rovar_i18n::t;
use solor::{
    Context, Div, ListScrollHandle, ScrollAlignment, SharedString, Signal, Styled, checkerboard,
    component, div, px, text, uniform_list,
};
use uuid::Uuid;

#[derive(Clone, Copy)]
struct Colors {
    app: App,
    scope: Scope,
    target: Signal<Option<Field>>,
    filter: Signal<String>,
}

impl Colors {
    fn row(self, cx: &mut Context<'_>, id: String, style: ColorStyle) -> Div {
        let Self {
            app, scope, target, ..
        } = self;
        let c = app.colors;
        let editor = app.assets.styles;
        let hover = cx.signal(false);
        let key = id.clone();
        let active = editor
            .selected
            .derived(cx, move |s| {
                s.as_ref()
                    .is_some_and(|(which, id)| *which == scope && *id == key)
            })
            .expect("selected color");
        let bg = cx
            .derived(move |r| {
                Ok(if *r.read(active)? {
                    c.selected
                } else if *r.read(hover)? {
                    c.hover
                } else {
                    solor::rgba(0)
                })
            })
            .expect("style background");
        let key = id.clone();
        row()
            .h(px(34.))
            .px(px(6.))
            .gap(px(4.))
            .rounded(px(7.))
            .bg(bg)
            .on_hover(move |v, cx| cx.set(hover, v))
            .child(
                row()
                    .gap(px(8.))
                    .h_full()
                    .min_w(px(0.))
                    .flex_1()
                    .cursor_pointer()
                    .disabled(target.map(Option::is_none))
                    .child(
                        div()
                            .size(px(22.))
                            .rounded(px(5.))
                            .overflow_hidden()
                            .flex_shrink(0.)
                            .bg(checkerboard(alpha(c.text, 49), px(4.)).expect("checkerboard"))
                            .child(div().size(px(22.)).rounded(px(5.)).bg(fill(&style))),
                    )
                    .child(text(style.name.clone()).flex_1().truncate())
                    .child(
                        center()
                            .display(active.map(|on| show(*on)))
                            .child(icon(icons::CHECK, 12.).text_color(c.accent)),
                    )
                    .on_click(move |cx| {
                        let Some(field) = *cx.read(target)? else {
                            return Ok(());
                        };
                        let Some(value) = scope
                            .palette(cx.read(app.state)?)
                            .and_then(|p| p.get(&key))
                            .cloned()
                        else {
                            return Ok(());
                        };
                        let reference = (scope == Scope::Document).then(|| key.clone());
                        app.edit(cx, |e| field.apply_style(e, reference, Some(value)))?;
                        cx.set(editor.selected, Some((scope, key.clone())))
                    }),
            )
            .when(scope == Scope::Library, |d| {
                d.child(
                    button(cx, c, icons::PLUS, 14.)
                        .size(px(24.))
                        .text_color(c.muted)
                        .on_click(move |cx| {
                            let key = Uuid::new_v4().to_string();
                            layers::edit(app, cx, |e, _| {
                                e.set_document_color(key.clone(), Some(style.clone()))
                            })?;
                            cx.set(editor.selected, Some((Scope::Document, key)))?;
                            app.show_scope(cx, Scope::Document)
                        }),
                )
            })
            .child(
                button(cx, c, icons::PENCIL, 13.)
                    .size(px(24.))
                    .text_color(c.text)
                    .on_click(move |cx| editor.begin(app, cx, scope, Some(id.clone()), None)),
            )
    }

    fn at(self, cx: &mut Context<'_>, index: usize) -> Div {
        let item = cx
            .derived(move |r| {
                let query = r.read(self.filter)?;
                let Some(palette) = self.scope.palette(r.read(self.app.state)?) else {
                    return Ok(None);
                };
                Ok(palette
                    .iter()
                    .filter(|(_, value)| matches_color(value, query))
                    .nth(index)
                    .map(|(id, style)| (id.clone(), style.clone())))
            })
            .expect("visible style");
        div().items_stretch().child_match(item, move |item| {
            let (id, style) = item.clone()?;
            Some(component(move |cx| self.row(cx, id, style)))
        })
    }
}

pub(crate) fn color_assets(
    app: App,
    cx: &mut Context<'_>,
    filter: Signal<String>,
    scope: Scope,
) -> Div {
    let c = app.colors;
    let editor = app.assets.styles;
    let fill = paints::active(app, cx, false);
    let stroke = paints::active(app, cx, true);
    let target = cx
        .derived(move |r| {
            let Some(e) = r.read(app.state)?.editor() else {
                return Ok(None);
            };
            if selected(e).is_none_or(|id| !e.layer_editable(id)) || Field::owner(e).is_none() {
                return Ok(None);
            }
            let use_stroke = e.selected_paint_shape().is_some_and(|s| !s.can_fill());
            Ok(Some(*r.read(if use_stroke { stroke } else { fill })?))
        })
        .expect("color target");
    let colors = Colors {
        app,
        scope,
        target,
        filter,
    };
    let count = cx
        .derived(move |r| {
            let q = r.read(filter)?;
            Ok(scope.palette(r.read(app.state)?).map_or(0, |p| {
                if q.is_empty() {
                    p.len()
                } else {
                    p.values().filter(|v| matches_color(v, q)).count()
                }
            }))
        })
        .expect("color count");
    let scroll = ListScrollHandle::new();
    let reveal = scroll.clone();
    let position = cx
        .derived(move |r| {
            let Some((which, key)) = r.read(editor.selected)? else {
                return Ok(None);
            };
            let q = r.read(filter)?;
            let Some(p) = scope.palette(r.read(app.state)?) else {
                return Ok(None);
            };
            Ok(if *which == scope {
                p.iter()
                    .filter(|(_, value)| matches_color(value, q))
                    .position(|(id, _)| id == key)
            } else {
                None
            })
        })
        .expect("selected color position");
    let show_selection = move |v: &Option<usize>| {
        if let Some(index) = *v {
            reveal.scroll_to(index, ScrollAlignment::Nearest);
        }
    };
    show_selection(cx.read(position).expect("color index"));
    cx.subscribe(position, show_selection)
        .expect("reveal style");
    div()
        .items_stretch()
        .gap(px(6.))
        .flex_shrink(0.)
        .child(
            row()
                .h(px(28.))
                .justify_between()
                .text_size(px(11.))
                .text_color(c.muted)
                .child(text(t("color-styles")))
                .child(
                    center()
                        .h_full()
                        .px(px(6.))
                        .text_color(c.accent)
                        .cursor_pointer()
                        .disabled(app.state.map(move |s| scope.palette(s).is_none()))
                        .on_click(move |cx| {
                            let field = *cx.read(target)?;
                            editor.begin(app, cx, scope, None, field)
                        })
                        .child(text(t("color-style-add"))),
                ),
        )
        .child(
            row()
                .h(px(30.))
                .text_size(px(11.))
                .text_color(c.muted)
                .display(count.map(|n| show(*n == 0)))
                .child(text(filter.map(move |q| {
                    SharedString::from(t(if q.is_empty() {
                        "color-styles-empty"
                    } else {
                        "color-style-no-matches"
                    }))
                }))),
        )
        .child(
            uniform_list(count, px(37.), move |index| {
                component(move |cx| colors.at(cx, index))
            })
            .scroll_handle(&scroll)
            .h(count.map(|n| px((*n).min(5) as f32 * 37.)))
            .display(count.map(|n| show(*n != 0)))
            .w_full(),
        )
}
