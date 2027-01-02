use super::{editor::Step, *};
use crate::inspector::{Field, paints, typography};
use presentation::property::{self, Align, Boolean, Direction};
use rovar_core::paint::FillMode;
use solor::{keyboard::Key, text::TextInputState};

type Property = property::Property<Asset>;

impl Step {
    fn property(self, e: &Canvas) -> Option<&Property> {
        match self.action(e)? {
            Action::SetProperty { property, .. } => Some(property),
            _ => None,
        }
    }

    fn update_property(self, cx: &mut Context<'_>, property: Property) -> Result<()> {
        if !property.valid() {
            return Ok(());
        }
        self.edit(cx, |a| {
            if let Action::SetProperty { property: old, .. } = a {
                *old = property;
            }
        })
    }

    fn choose_target(self, cx: &mut Context<'_>, target: usize) -> Result<()> {
        let app = self.panel.app;
        let Some(e) = cx.read(app.state)?.editor() else {
            return Ok(());
        };
        let Some(current) = self.property(e) else {
            return Ok(());
        };
        let page = e.capture_page(|t| t);
        let property = if current.supports(&page, target) {
            current.clone()
        } else {
            Property::Visible(Boolean::Set(
                e.layer_info(target).is_some_and(|(s, _)| s.hidden),
            ))
        };
        self.edit(cx, |a| *a = Action::SetProperty { target, property })
    }

    fn number(
        self,
        cx: &mut Context<'_>,
        p: rovar_core::property::Property,
        key: &'static str,
    ) -> Div {
        let panel = self.panel;
        let app = panel.app;
        let source = field::Target::Action(self.field());
        let prefix = if p == rovar_core::property::Property::LayerOpacity {
            t("prototype-property-opacity-value")
        } else {
            t(key)
        };
        let input = field::bind_number(
            app,
            source,
            Some(p),
            field::numeric_input(app, p, prefix),
            move |e| {
                self.property(e)?
                    .numeric()
                    .filter(|(kind, _)| *kind == p)
                    .map(|(_, n)| n)
            },
            move |e, v| {
                panel.change(e, |item| {
                    self.change(item, |a| {
                        if let Action::SetProperty { property, .. } = a {
                            property.set_numeric(v)
                        }
                    })
                })
            },
        );
        field::frame(app, cx).child(input)
    }

    fn segments(self, cx: &mut Context<'_>, options: [(&'static str, Property); 3]) -> Div {
        let app = self.panel.app;
        let c = app.colors;
        let mut bar = row().bg(c.workspace).rounded(px(7.)).gap(px(2.)).p(px(3.));
        for (label, value) in options {
            let expected = value.clone();
            let active = app
                .state
                .derived(cx, move |s| {
                    s.editor().and_then(|e| self.property(e)) == Some(&expected)
                })
                .expect("active choice");
            let pick = if let Some(glyph) = label.strip_prefix('@') {
                field::choice(app, cx, glyph, active).flex_1()
            } else {
                ui::segment(cx, c, active, None, t(label))
                    .h(px(26.))
                    .text_size(px(11.))
                    .rounded(px(5.))
                    .border(px(0.))
            };
            bar = bar.child(pick.on_click(move |cx| self.update_property(cx, value.clone())));
        }
        div()
            .items_stretch()
            .gap(px(6.))
            .child(caption(app, "prototype-property-value"))
            .child(bar)
    }

    fn content(self, cx: &mut Context<'_>) -> Div {
        let app = self.panel.app;
        let current = app
            .state
            .derived(cx, move |s| {
                match s.editor().and_then(|e| self.property(e)) {
                    Some(Property::Content(v)) => SharedString::from(v.clone()),
                    _ => SharedString::default(),
                }
            })
            .expect("action text");
        let draft = cx.signal(TextInputState::new(""));
        let editing = cx.signal(false);
        let control = ui::text_input(app, draft)
            .placeholder(current)
            .on_focus(move |cx| {
                let mut value = TextInputState::new(cx.read(current)?.as_str());
                value.select_all();
                cx.update_in_place(draft, |v| *v = value)?;
                cx.set(editing, true)?;
                cx.set(app.typing, true)
            })
            .on_submit(move |_, cx| cx.focus(app.focus))
            .on_blur(move |cx| {
                cx.set(app.typing, false)?;
                if *cx.read(editing)? {
                    let value = cx.read(draft)?.text().to_owned();
                    if cx.read(current)?.as_str() != value {
                        self.update_property(cx, Property::Content(value))?;
                    }
                }
                cx.set(editing, false)?;
                cx.update_in_place(draft, |v| *v = TextInputState::new(""))
            });
        div()
            .items_stretch()
            .gap(px(6.))
            .child(caption(app, "prototype-property-value"))
            .child(
                ui::framed_input(app, control).on_key_down(move |event, cx| {
                    if event.key == Key::Escape {
                        cx.set(editing, false)?;
                        cx.focus(app.focus)?;
                        cx.prevent_default();
                    }
                    Ok(())
                }),
            )
    }

    fn font(self, cx: &mut Context<'_>) -> Div {
        let app = self.panel.app;
        let c = app.colors;
        let label = app
            .state
            .map(move |s| match s.editor().and_then(|e| self.property(e)) {
                Some(Property::FontFamily(name)) => {
                    SharedString::from(typography::family_name(name).to_owned())
                }
                _ => SharedString::default(),
            });
        picker(app, cx, text(label).flex_1().truncate(), move |cx, open| {
            typography::family_picker(
                app,
                cx,
                ui::popup(c),
                move |s, name| matches!(s.editor().and_then(|e| self.property(e)),Some(Property::FontFamily(f)) if f==name),
                move |name, cx| {
                    self.update_property(cx, Property::FontFamily(name.to_owned()))?;
                    cx.set(open, false)?;
                    cx.focus(app.focus)
                },
            )
        })
    }

    fn paint(self, cx: &mut Context<'_>, stroke: bool) -> Div {
        let app = self.panel.app;
        let field = Field {
            source: crate::inspector::Source::Action(self.field()),
            ..Field::layer(stroke, 0)
        };
        let label = app.state.map(move |s| {
            let Some(paint) = s.editor().and_then(|e| field.paint(e)) else {
                return SharedString::default();
            };
            match paint.mode {
                FillMode::Image => t("shape-image").into(),
                FillMode::Points(_) | FillMode::Linear => t("gradient").into(),
                FillMode::Solid => format!("#{}", paint.hex(None)).into(),
            }
        });
        let preview = ui::input_frame(app, cx)
            .px(px(9.))
            .gap(px(8.))
            .child(
                paints::swatch(app, field, true)
                    .rounded(px(4.))
                    .overflow_hidden(),
            )
            .child(text(label).truncate().flex_1())
            .child(icon(icons::CHEVRON_DOWN, 12.).text_color(app.colors.muted));
        crate::inspector::picker::trigger(app, ui::Menu::Picker(field), preview)
    }

    fn value_controls(self, cx: &mut Context<'_>) -> Div {
        let app = self.panel.app;
        let Some(value) = cx
            .read(app.state)
            .ok()
            .and_then(|s| self.property(s.editor()?))
            .cloned()
        else {
            return div();
        };
        if let Some((kind, _)) = value.numeric() {
            return self.number(cx, kind, value.label());
        }
        use property::Property::*;
        match value {
            Content(_) => self.content(cx),
            FontFamily(_) => self.font(cx),
            Fill(_) => self.paint(cx, false),
            Stroke(_) => self.paint(cx, true),
            TextAlign(_) => self.segments(
                cx,
                [
                    ("@text-align-start", TextAlign(Align::Left)),
                    ("@text-align-center", TextAlign(Align::Center)),
                    ("@text-align-end", TextAlign(Align::Right)),
                ],
            ),
            LayoutDirection(_) => self.segments(
                cx,
                [
                    ("layout-horizontal", LayoutDirection(Direction::Horizontal)),
                    ("layout-vertical", LayoutDirection(Direction::Vertical)),
                    ("layout-grid", LayoutDirection(Direction::Grid)),
                ],
            ),
            _ => {
                let constructor: fn(Boolean) -> Property = match value {
                    Visible(_) => Visible,
                    StrokeEnabled(_) => StrokeEnabled,
                    FillEnabled(_) => FillEnabled,
                    LayoutWrap(_) => LayoutWrap,
                    _ => return div(),
                };
                let (on, off) = if matches!(value, Visible(_)) {
                    ("prototype-show", "prototype-hide")
                } else {
                    ("prototype-enabled", "prototype-disabled")
                };
                self.segments(
                    cx,
                    [
                        (on, constructor(Boolean::Set(true))),
                        (off, constructor(Boolean::Set(false))),
                        ("prototype-toggle", constructor(Boolean::Toggle)),
                    ],
                )
            }
        }
    }

    fn fields(self, cx: &mut Context<'_>, target: usize) -> Div {
        let app = self.panel.app;
        let Some(e) = cx.read(app.state).ok().and_then(|s| s.editor()) else {
            return div();
        };
        let mut defaults = property::defaults(&e.capture_page(|t| t), target);
        defaults.sort_by_key(|p| p.category().0);
        let mut options = Vec::new();
        for group in defaults.chunk_by(|a, b| a.category() == b.category()) {
            let heading = group[0].category().1;
            options.push(SelectOption::new(heading, t(heading)).disabled(true));
            options.extend(
                group
                    .iter()
                    .map(|p| SelectOption::new(p.key(), t(p.label()))),
            );
        }
        let kind = app
            .state
            .derived(cx, move |s| {
                s.editor().and_then(|e| self.property(e)).map(|p| p.key())
            })
            .expect("action property");
        let property = field::select(app, kind.map(|k| k.map(SharedString::from)), options)
            .on_change(move |v, cx| {
                if let Some(p) = defaults.iter().find(|p| p.key() == v.as_str()) {
                    self.update_property(cx, p.clone())?;
                }
                Ok(())
            });
        div()
            .items_stretch()
            .gap(px(7.))
            .mt(px(6.))
            .child(caption(app, "prototype-property"))
            .child(property)
            .child_match(kind, move |key| {
                key.map(|_| component(move |cx| self.value_controls(cx)))
            })
    }
}

fn picker(
    app: App,
    cx: &mut Context<'_>,
    content: impl solor::IntoElement,
    body: impl Fn(&mut Context<'_>, Signal<bool>) -> Div + Copy + 'static,
) -> Div {
    let anchor = AnchorHandle::new();
    let open = cx.signal(false);
    let overlay = Overlay::new(open, move || component(move |cx| body(cx, open)))
        .anchored(
            anchor,
            AnchorOptions::new()
                .placement(OverlayPlacement::Left)
                .gap(px(24.))
                .viewport_padding(px(12.)),
        )
        .ignore_declarer_on_outside_pointer(true)
        .on_dismiss(move |cx| cx.set(open, false));
    ui::input_frame(app, cx)
        .px(px(9.))
        .gap(px(6.))
        .cursor_pointer()
        .track_anchor(anchor)
        .child(content)
        .child(icon(icons::CHEVRON_DOWN, 12.).text_color(app.colors.muted))
        .on_click(move |cx| cx.set(open, !*cx.read(open)?))
        .overlay(overlay)
}

pub(super) fn view(step: Step, cx: &mut Context<'_>) -> Div {
    let app = step.panel.app;
    let Some(e) = cx.read(app.state).ok().and_then(|s| s.editor()) else {
        return div();
    };
    let options: Vec<_> = e
        .layer_ids()
        .into_iter()
        .map(|id| {
            let mut path = e.ancestors(id);
            path.reverse();
            path.push(id);
            let label = path
                .into_iter()
                .map(|id| layers::label(e, id))
                .collect::<Vec<_>>()
                .join(" / ");
            SelectOption::new(id.to_string(), label)
        })
        .collect();
    let target = app
        .state
        .derived(cx, move |s| match s.editor().and_then(|e| step.action(e)) {
            Some(Action::SetProperty { target, .. }) => Some(*target),
            _ => None,
        })
        .expect("action target");
    let selected = target.map(|id| id.map(|n| SharedString::from(n.to_string())));
    let select = field::select(app, selected, options)
        .on_change(move |v, cx| step.choose_target(cx, v.as_str().parse()?));
    div()
        .items_stretch()
        .gap(px(7.))
        .p(px(16.))
        .child(caption(app, "prototype-element-target"))
        .child(select)
        .child_match(target, move |id| {
            id.map(|id| component(move |cx| step.fields(cx, id)))
        })
}
