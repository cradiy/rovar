use super::*;
use presentation::{Easing, Transition, TransitionEffect as Effect, WipeDirection};
use solor_widgets::{DropdownMenu, MenuItem};

impl Panel {
    fn transition(self, e: &Canvas) -> Transition {
        self.item(e)
            .map(|i| i.transition(self.trigger))
            .unwrap_or_default()
    }

    fn set_transition(
        self,
        cx: &mut Context<'_>,
        f: impl FnOnce(Transition) -> Transition,
    ) -> Result<()> {
        self.edit(cx, |i| {
            i.set_transition(self.trigger, f(i.transition(self.trigger)))
        })
    }
}

pub(super) fn summary(p: Panel) -> Div {
    let c = p.app.colors;
    let description = p.app.state.map(move |s| {
        let ty = s.editor().map(|e| p.transition(e)).unwrap_or_default();
        let name = t(ty.label());
        SharedString::from(match ty.duration_ms() {
            Some(ms) => format!("{name} · {ms} ms"),
            None => name.to_owned(),
        })
    });
    row()
        .justify_between()
        .child(caption(p.app, "prototype-transition"))
        .child(
            p.anchor(
                row()
                    .w(px(166.))
                    .h(px(34.))
                    .px(px(10.))
                    .gap(px(4.))
                    .rounded(px(7.))
                    .bg(c.input)
                    .child(text(description).flex_1().text_size(px(11.)).truncate())
                    .child(icon(icons::CHEVRON_DOWN, 12.).text_color(c.muted)),
                Popup::Transition,
            ),
        )
}

fn timing(
    p: Panel,
    cx: &mut Context<'_>,
    current: Signal<Transition>,
    invalid: Signal<bool>,
) -> Div {
    let app = p.app;
    let choices = [
        (Easing::Linear, "prototype-easing-linear"),
        (Easing::EaseIn, "prototype-easing-in"),
        (Easing::EaseOut, "prototype-easing-out"),
        (Easing::EaseInOut, "prototype-easing-in-out"),
    ];
    let easing = field::select(
        app,
        current.map(move |v| {
            choices
                .iter()
                .find(|(ty, _)| *ty == v.easing())
                .map(|(_, key)| SharedString::from(*key))
        }),
        choices.map(|(_, key)| SelectOption::new(key, t(key))),
    )
    .on_change(move |v, cx| {
        if let Some((ty, _)) = choices.into_iter().find(|(_, key)| *key == v.as_str()) {
            p.set_transition(cx, |old| old.with_easing(ty))?;
        }
        Ok(())
    });
    let input = field::bind_number(
        app,
        field::Target::Duration(invalid),
        None,
        // Preserve out-of-range typed values for validation. Drag previews
        // are clamped and commit the displayed duration on release.
        field::number_input(app, t("prototype-duration"), 0., u16::MAX as f32, 1.).suffix("ms"),
        move |e| p.transition(e).duration_ms().map(f32::from),
        move |e, v| {
            let (min, max) = Transition::DURATION_MS.into_inner();
            let ms = (v.round() as u16).clamp(min, max);
            p.change(e, |i| {
                i.set_transition(p.trigger, i.transition(p.trigger).with_duration(ms))
            })
        },
    );
    let items = [100u16, 200, 300, 500, 1000, 2000].map(|ms| {
        MenuItem::radio(
            format!("{ms} ms"),
            current.map(move |t| t.duration_ms() == Some(ms)),
            move |cx| {
                cx.set(invalid, false)?;
                p.set_transition(cx, |t| t.with_duration(ms))
            },
        )
    });
    let c = app.colors;
    let trigger = button(cx, c, icons::CHEVRON_DOWN, 12.).text_color(c.muted);
    let presets = DropdownMenu::custom(items.into(), move |menu| {
        trigger.on_click(move |cx| menu.toggle(cx))
    })
    .accessible_label(t("prototype-duration"))
    .alignment(solor::OverlayAlignment::End)
    .style_with(move |s| {
        s.min_width = px(140.).into();
        s.bg = c.panel.into();
        s.border_color = c.border;
    });
    div()
        .gap(px(12.))
        .items_stretch()
        .display(current.map(|v| show(v.duration_ms().is_some())))
        .child(
            field::frame(app, cx)
                .child(div().flex_1().min_w(px(0.)).child(input))
                .child(presets),
        )
        .child(
            text(t("prototype-duration-range"))
                .text_size(px(10.))
                .text_color(c.danger)
                .display(invalid.map(|&v| show(v))),
        )
        .child(
            row()
                .justify_between()
                .child(caption(app, "prototype-easing"))
                .child(div().w(px(190.)).child(easing)),
        )
}

pub(super) fn view(p: Panel, cx: &mut Context<'_>) -> Div {
    let app = p.app;
    let c = app.colors;
    let invalid = cx.signal(false);
    let current = app
        .state
        .derived(cx, move |s| {
            s.editor().map(|e| p.transition(e)).unwrap_or_default()
        })
        .expect("current transition");
    let mut menu = ui::popup(c)
        .w(px(304.))
        .bg(c.surface)
        .p(px(16.))
        .gap(px(12.))
        .child(caption(app, "prototype-transition"));
    let effect = |ty| Transition::effect(ty, 200);
    for (title, items) in [
        (
            "prototype-transitions-basic",
            vec![
                Transition::Instant,
                Transition::dissolve(200),
                Transition::blur(200),
            ],
        ),
        (
            "prototype-transitions-motion",
            vec![
                effect(Effect::Slide),
                effect(Effect::Push),
                effect(Effect::ZoomIn),
                effect(Effect::ZoomOut),
                effect(Effect::Rotate),
                effect(Effect::Flip),
            ],
        ),
        (
            "prototype-transitions-reveal",
            vec![
                Transition::wipe(WipeDirection::Right, 200),
                effect(Effect::Iris),
                effect(Effect::Blinds),
                effect(Effect::Pixelate),
                effect(Effect::Noise),
            ],
        ),
    ] {
        let mut group = div()
            .items_stretch()
            .gap(px(4.))
            .flex_shrink(0.)
            .child(caption(app, title));
        for pair in items.chunks(2) {
            let mut line = row().gap(px(4.));
            for &ty in pair {
                let active = current
                    .derived(cx, move |v| v.label() == ty.label())
                    .expect("selected effect");
                line = line.child(option(app, cx, active, ty.label()).on_click(move |cx| {
                    cx.set(invalid, false)?;
                    p.set_transition(cx, |old| {
                        ty.with_duration(old.duration_ms().unwrap_or(200))
                            .with_direction(old.direction().unwrap_or_default())
                            .with_easing(old.easing())
                    })
                }));
            }
            if pair.len() == 1 {
                line = line.child(div().flex_1());
            }
            group = group.child(line);
        }
        menu = menu.child(group);
    }
    let mut directions = row()
        .gap(px(4.))
        .display(current.map(|v| show(v.direction().is_some())));
    for (dir, key) in [
        (WipeDirection::Left, "prototype-wipe-left"),
        (WipeDirection::Right, "prototype-wipe-right"),
        (WipeDirection::Up, "prototype-wipe-up"),
        (WipeDirection::Down, "prototype-wipe-down"),
    ] {
        let active = current
            .derived(cx, move |v| v.direction() == Some(dir))
            .expect("active direction");
        directions = directions.child(
            option(app, cx, active, key)
                .on_click(move |cx| p.set_transition(cx, |old| old.with_direction(dir))),
        );
    }
    menu.child(directions)
        .child(timing(p, cx, current, invalid))
}

fn option(app: App, cx: &mut Context<'_>, active: Signal<bool>, label: &'static str) -> Div {
    let c = app.colors;
    let hover = cx.signal(false);
    let bg = cx
        .derived(move |r| {
            Ok(if *r.read(active)? {
                c.selected
            } else if *r.read(hover)? {
                c.hover
            } else {
                c.input
            })
        })
        .expect("option");
    ui::center()
        .flex_1()
        .h(px(28.))
        .rounded(px(5.))
        .cursor_pointer()
        .bg(bg)
        .on_hover(move |v, cx| cx.set(hover, v))
        .child(text(t(label)))
}
