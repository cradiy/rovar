use super::{App, Field, field, paints, picker, properties::selected};
use crate::{
    canvas::render::color,
    ui::{self, alpha, button, center, icon, row, show},
};
use anyhow::Result;
use rovar_core::paint::{ColorStyle, Palette};
use rovar_i18n::{count, t};
use solor::{
    Context, Div, SharedString, Signal, SignalVec, Styled, component, div, px, text,
    text::TextInputState,
};
use solor_widgets::{Select, SelectOption};
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    Document,
    Library,
}
impl Scope {
    fn key(self) -> &'static str {
        match self {
            Self::Document => "assets-document",
            Self::Library => "assets-local",
        }
    }
    fn palette(self, s: &crate::app::Studio) -> Option<&Palette> {
        match self {
            Self::Document => Some(&s.editor()?.pages.colors),
            Self::Library => s.library.colors.as_ref(),
        }
    }
}

#[derive(Clone, Copy)]
struct Browser {
    app: App,
    field: Field,
    owner: Uuid,
    scope: Signal<Scope>,
    destination: Signal<Scope>,
    query: Signal<TextInputState>,
    name: Signal<TextInputState>,
    draft: Signal<Option<ColorStyle>>,
    error: Signal<String>,
    rows: SignalVec<[Option<String>; 2]>,
    count: Signal<usize>,
}

impl Browser {
    fn refresh(self, cx: &mut Context<'_>) -> Result<()> {
        let scope = *cx.read(self.scope)?;
        let filter = cx
            .read(self.query)?
            .text()
            .trim()
            .trim_start_matches('#')
            .to_lowercase();
        let palette = scope.palette(cx.read(self.app.state)?);
        let mut items = Vec::new();
        if let Some(palette) = palette {
            for (id, style) in palette {
                let label = style.name.to_lowercase();
                if !filter.is_empty() && !label.contains(&filter) {
                    let c = color::rgba(style.color);
                    if !format!("{:02x}{:02x}{:02x}", c.red, c.green, c.blue).contains(&filter) {
                        continue;
                    }
                }
                items.push((label, id.clone()));
            }
        }
        let error = if palette.is_some() {
            ""
        } else {
            t("color-style-library-unavailable")
        };
        cx.set(self.error, error.into())?;
        items.sort_unstable();
        cx.set(self.count, items.len())?;
        let len = self.rows.items(cx)?.len();
        let rows = items
            .chunks(2)
            .map(|pair| std::array::from_fn(|i| pair.get(i).map(|(_, id)| id.clone())));
        self.rows.splice(0..len, rows, cx)
    }

    fn valid(self, cx: &Context<'_>) -> Result<bool> {
        Ok(cx.read(self.app.state)?.editor().is_some_and(|e| {
            Field::owner(e) == Some(self.owner)
                && selected(e).is_some_and(|id| e.layer_editable(id))
                && self.field.paint(e).is_some()
        }))
    }

    fn apply(self, id: Option<&str>, cx: &mut Context<'_>) -> Result<()> {
        if !self.valid(cx)? {
            return cx.set(self.error, t("color-style-target-changed").into());
        }
        let scope = *cx.read(self.scope)?;
        let value = match id {
            None => None,
            Some(id) => {
                let Some(style) = scope
                    .palette(cx.read(self.app.state)?)
                    .and_then(|p| p.get(id))
                else {
                    return self.refresh(cx);
                };
                Some(style.clone())
            }
        };
        let reference = id.filter(|_| scope == Scope::Document).map(str::to_owned);
        self.app
            .edit(cx, |e| self.field.apply_style(e, reference, value))?;
        self.app.paint.dismiss(self.app, cx)
    }

    fn begin(self, cx: &mut Context<'_>) -> Result<()> {
        let style = cx
            .read(self.app.state)?
            .editor()
            .and_then(|e| self.field.paint(e)?.as_style());
        if style.is_none() {
            return cx.set(self.error, t("color-style-unsupported").into());
        }
        cx.set(self.error, String::new())?;
        cx.update_in_place(self.name, |s| *s = TextInputState::new(""))?;
        cx.set(self.destination, *cx.read(self.scope)?)?;
        cx.set(self.draft, style)
    }

    fn cancel(self, cx: &mut Context<'_>) -> Result<()> {
        cx.focus(self.app.focus)?;
        cx.set(self.error, String::new())?;
        cx.set(self.draft, None)
    }

    fn save(self, cx: &mut Context<'_>) -> Result<()> {
        let Some(mut style) = cx.read(self.draft)?.clone() else {
            return Ok(());
        };
        if !self.valid(cx)?
            || cx
                .read(self.app.state)?
                .editor()
                .and_then(|e| self.field.paint(e)?.as_style())
                .as_ref()
                != Some(&style)
        {
            return cx.set(self.error, t("color-style-target-changed").into());
        }
        style.name = cx.read(self.name)?.text().trim().to_owned();
        if style.validate().is_err() {
            return cx.set(self.error, t("color-style-invalid-name").into());
        }
        let scope = *cx.read(self.destination)?;
        let id = Uuid::new_v4().to_string();
        match scope {
            Scope::Document => self.app.edit(cx, |e| self.field.save_style(e, id, style))?,
            Scope::Library => {
                if cx.read(self.app.state)?.library.colors.is_none() {
                    return cx.set(self.error, t("color-style-library-unavailable").into());
                }
                cx.update_in_place(self.app.state, |s| s.save_library_color(id, style))?;
            }
        }
        self.cancel(cx)?;
        cx.update_in_place(self.query, |s| *s = TextInputState::new(""))?;
        cx.set(self.scope, scope)?;
        self.refresh(cx)
    }
}

fn scope(browser: Browser, save: bool) -> Select {
    let current = if save {
        browser.destination
    } else {
        browser.scope
    };
    let options = [Scope::Document, Scope::Library].map(|s| SelectOption::new(s.key(), t(s.key())));
    let value = current.map(|s| Some(SharedString::from(s.key())));
    let select = if save {
        field::select(browser.app, value, options)
    } else {
        field::plain_select(browser.app, value, options)
    };
    select.on_change(move |value, cx| {
        cx.set(
            current,
            if value.as_str() == Scope::Library.key() {
                Scope::Library
            } else {
                Scope::Document
            },
        )?;
        if save { Ok(()) } else { browser.refresh(cx) }
    })
}

fn action(app: App, key: &'static str, primary: bool) -> Div {
    let c = app.colors;
    center()
        .h(px(28.))
        .min_w(px(56.))
        .flex_shrink(0.)
        .px(px(10.))
        .rounded(px(8.))
        .cursor_pointer()
        .bg(if primary { c.accent } else { c.input })
        .text_color(if primary { c.on_accent } else { c.accent })
        .child(text(t(key)).text_size(px(11.)).whitespace_nowrap())
}

fn card(browser: Browser, cx: &mut Context<'_>, id: String) -> Div {
    let app = browser.app;
    let c = app.colors;
    let scope = *cx.read(browser.scope).expect("palette scope");
    let Some(style) = cx
        .read(app.state)
        .ok()
        .and_then(|s| scope.palette(s)?.get(&id))
    else {
        return div();
    };
    let fill = if let Some(g) = &style.gradient {
        color::fill(rovar_core::paint::FillMode::Linear, style.color, g, 1.)
    } else {
        color::rgba(style.color).into()
    };
    let label = style.name.clone();
    let hover = cx.signal(false);
    let key = id.clone();
    let linked = app
        .state
        .derived(cx, move |s| {
            scope == Scope::Document
                && s.editor().and_then(|e| browser.field.paint(e)?.linked) == Some(key.as_str())
        })
        .expect("linked style");
    let bg = cx
        .derived(move |r| {
            Ok(if *r.read(linked)? {
                c.selected
            } else if *r.read(hover)? {
                c.hover
            } else {
                c.input
            })
        })
        .expect("swatch background");
    div()
        .w(px(144.))
        .h(px(90.))
        .p(px(5.))
        .gap(px(6.))
        .rounded(px(9.))
        .flex_shrink(0.)
        .border(px(1.))
        .border_color(linked.map(move |on| if *on { c.accent } else { c.border }))
        .cursor_pointer()
        .items_stretch()
        .bg(bg)
        .on_hover(move |over, cx| cx.set(hover, over))
        .child(
            div().h(px(52.)).bg(fill).child(
                center()
                    .absolute()
                    .top(px(5.))
                    .right(px(5.))
                    .rounded(px(10.))
                    .size(px(20.))
                    .display(linked.map(|on| show(*on)))
                    .bg(c.panel)
                    .text_color(c.accent)
                    .child(icon("check", 13.)),
            ),
        )
        .child(text(label).truncate().text_size(px(11.)))
        .on_click(move |cx| browser.apply(Some(&id), cx))
}

fn grid(browser: Browser, cx: &mut Context<'_>) -> Div {
    let c = browser.app.colors;
    let empty = cx
        .derived(move |r| {
            Ok(SharedString::from(t(
                if r.read(browser.query)?.text().trim().is_empty() {
                    "color-styles-empty"
                } else {
                    "color-style-no-matches"
                },
            )))
        })
        .expect("style search message");
    div()
        .items_stretch()
        .gap(px(10.))
        .max_h(px(290.))
        .min_h(px(90.))
        .flex_shrink(1.)
        .overflow_y_scroll()
        .child(
            center()
                .h(px(88.))
                .display(browser.count.map(|n| show(*n == 0)))
                .child(text(empty).text_color(c.muted)),
        )
        .keyed_children(browser.rows, move |pair| {
            component(move |cx| {
                let pair = cx.read(pair).expect("style row").clone();
                let mut line = row().gap(px(10.)).flex_shrink(0.);
                for id in pair.into_iter().flatten() {
                    line = line.child(card(browser, cx, id));
                }
                line
            })
        })
}

fn form(browser: Browser) -> Div {
    let app = browser.app;
    let c = app.colors;
    div()
        .gap(px(8.))
        .items_stretch()
        .child(
            text(t("color-style-name"))
                .text_size(px(11.))
                .text_color(c.muted),
        )
        .child(ui::framed_input(
            app,
            ui::text_input(app, browser.name)
                .auto_focus(true)
                .on_submit(move |_, cx| browser.save(cx)),
        ))
        .child(
            text(t("color-style-save-to"))
                .text_size(px(11.))
                .text_color(c.muted),
        )
        .child(scope(browser, true))
        .child(
            row()
                .justify_end()
                .gap(px(8.))
                .mt(px(8.))
                .child(action(app, "cancel", false).on_click(move |cx| browser.cancel(cx)))
                .child(action(app, "color-style-save", true).on_click(move |cx| browser.save(cx))),
        )
}

fn current(browser: Browser, cx: &mut Context<'_>) -> Div {
    let app = browser.app;
    let c = app.colors;
    let field = browser.field;
    let disabled = app.state.map(move |s| {
        !s.editor().and_then(|e| field.paint(e)).is_some_and(|p| {
            matches!(
                p.mode,
                rovar_core::paint::FillMode::Solid | rovar_core::paint::FillMode::Linear
            )
        })
    });
    let label = app.state.map(move |s| {
        let Some(p) = s.editor().and_then(|e| field.paint(e)) else {
            return SharedString::from("");
        };
        let name = match p.mode {
            rovar_core::paint::FillMode::Solid => p.hex(None),
            rovar_core::paint::FillMode::Image => t("shape-image").into(),
            rovar_core::paint::FillMode::Points(_) => t("gradient-points").into(),
            _ => t(gradient_name(p.gradient.kind)).into(),
        };
        let opacity = p.number(field.alpha()).unwrap_or_default();
        SharedString::from(format!("{name} · {opacity:.0}%"))
    });
    row()
        .gap(px(10.))
        .h(px(36.))
        .child(
            paints::swatch(app, field, true)
                .size(px(28.))
                .rounded(px(5.))
                .overflow_hidden(),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .gap(px(4.))
                .child(
                    text(t(if field.stroke {
                        "color-style-current-stroke"
                    } else {
                        "color-style-current"
                    }))
                    .text_color(c.muted)
                    .text_size(px(10.)),
                )
                .child(text(label).text_size(px(11.)).truncate()),
        )
        .child(
            action(app, "color-style-save-current", false)
                .display(browser.draft.map(|d| show(d.is_none())))
                .disabled(disabled)
                .on_click(move |cx| browser.begin(cx)),
        )
        .child(
            button(cx, c, "x", 15.)
                .text_color(c.muted)
                .display(browser.draft.map(|d| show(d.is_some())))
                .on_click(move |cx| browser.cancel(cx)),
        )
}

pub(super) fn gradient_name(kind: rovar_core::paint::GradientKind) -> &'static str {
    use rovar_core::paint::GradientKind::*;
    match kind {
        Linear => "gradient-linear",
        Radial => "gradient-radial",
        Angular => "gradient-angular",
        Diamond => "gradient-diamond",
    }
}

pub(super) fn view(app: App, cx: &mut Context<'_>, stroke: bool) -> Div {
    let c = app.colors;
    let Some(owner) = cx
        .read(app.state)
        .ok()
        .and_then(|s| Field::owner(s.editor()?))
    else {
        return div();
    };
    let active = paints::active(app, cx, stroke);
    let field = *cx.read(active).expect("color style field");
    let browser = Browser {
        app,
        field,
        owner,
        scope: cx.signal(Scope::Document),
        destination: cx.signal(Scope::Document),
        name: cx.signal(TextInputState::new("")),
        query: cx.signal(TextInputState::new("")),
        error: cx.signal(String::new()),
        count: cx.signal(0),
        rows: cx.signal_vec([]),
        draft: cx.signal(None),
    };
    browser.refresh(cx).expect("color styles");
    let title = format!(
        "{} {:02}",
        t(if stroke { "stroke" } else { "fill" }),
        field.index + 1
    );
    let detach = cx
        .derived(move |r| {
            Ok(r.read(browser.draft)?.is_none()
                && r.read(app.state)?
                    .editor()
                    .and_then(|e| field.paint(e)?.linked)
                    .is_some())
        })
        .expect("linked style");
    let hint = cx
        .derived(move |r| {
            let supported = r
                .read(app.state)?
                .editor()
                .and_then(|e| field.paint(e)?.as_style())
                .is_some();
            Ok(SharedString::from(t(if !supported {
                "color-style-unsupported"
            } else if *r.read(browser.scope)? == Scope::Library {
                "color-style-library-hint"
            } else {
                "color-style-document-hint"
            })))
        })
        .expect("style scope");
    let line = || div().h(px(1.)).flex_shrink(0.).bg(alpha(c.text, 20));
    ui::popup(c)
        .w(px(336.))
        .p(px(18.))
        .gap(
            browser
                .draft
                .map(|draft| px(if draft.is_some() { 12. } else { 14. })),
        )
        .rounded(px(16.))
        .child(
            row()
                .h(px(24.))
                .gap(px(8.))
                .child(
                    text(t("color-style-panel-title"))
                        .font_weight(600)
                        .text_size(px(14.))
                        .flex_1(),
                )
                .child(text(title).text_color(c.muted).text_size(px(10.)))
                .child(picker::close(app, cx).size(px(24.))),
        )
        .child(line())
        .child(
            row()
                .justify_between()
                .child(div().w(px(140.)).child(scope(browser, false)))
                .child(
                    text(
                        browser
                            .count
                            .map(|n| SharedString::from(count("color-style-count", *n))),
                    )
                    .text_color(c.muted)
                    .text_size(px(10.)),
                ),
        )
        .child(
            ui::search_input(app, browser.query, t("color-style-search"), move |cx| {
                browser.refresh(cx)
            })
            .px(px(0.)),
        )
        .child(grid(browser, cx))
        .child(line())
        .child(current(browser, cx))
        .child(
            text(hint)
                .text_size(px(11.))
                .text_color(c.muted)
                .display(browser.draft.map(|d| show(d.is_none()))),
        )
        .child(
            action(app, "color-style-detach", false)
                .display(detach.map(|v| show(*v)))
                .on_click(move |cx| browser.apply(None, cx)),
        )
        .child(
            text(browser.error.map(|e| SharedString::from(e.clone())))
                .text_color(c.accent)
                .display(browser.error.map(|s| show(!s.is_empty()))),
        )
        .child_when_some(browser.draft, move |_| form(browser))
}
