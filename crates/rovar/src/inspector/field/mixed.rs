use super::{App, Field, finish, number_hint, number_label, scalar};
use crate::{
    inspector::{Source, batch},
    ui::{self, row},
};
use rovar_i18n::t;
use solor::{
    Context, Div, SharedString, Signal, Styled, component, div,
    keyboard::{FocusHandle, Key},
    pointer::PointerId,
    px,
    style::Cursor,
    text,
    text::TextInputState,
};
use std::rc::Rc;

/// A scalar NumberInput owns a concrete value. Keep the mixed editor mounted
/// until the gesture ends, even if every object reaches the same limit.
pub(super) fn number(app: App, field: Field, label: &'static str) -> Div {
    div()
        .min_w(px(0.))
        .flex_1()
        .items_stretch()
        .child(component(move |cx| {
            let held = cx.signal(false);
            let mixed = cx
                .derived(move |r| {
                    if *r.read(held)? {
                        return Ok(true);
                    }
                    Ok(if field.source == Source::Batch {
                        r.read(app.batch)?
                            .is_some_and(|b| b.number(field.property).is_none())
                    } else {
                        r.read(app.state)?
                            .editor()
                            .is_some_and(|e| field.mixed_text(e))
                    })
                })
                .expect("mixed number");
            row().child_match(mixed, move |&mixed| {
                Some(component(move |cx| {
                    if mixed {
                        editor(app, cx, field, label, held)
                    } else {
                        scalar(app, field, label)
                    }
                }))
            })
        }))
}

#[derive(PartialEq)]
struct Drag {
    pointer: PointerId,
    x: f32,
    originals: Box<[(usize, batch::Original)]>,
}

fn editor(
    app: App,
    cx: &mut Context<'_>,
    field: Field,
    label: &'static str,
    held: Signal<bool>,
) -> Div {
    let property = field.property;
    let title = number_label(property, label);
    let draft = cx.signal(TextInputState::new(""));
    let drag = cx.signal(None::<Rc<Drag>>);
    let amount = cx.signal(0f32);
    let focus = FocusHandle::new();
    let end = move |commit: bool, cx: &mut Context<'_>| -> anyhow::Result<()> {
        finish(app, cx, field, commit)?;
        cx.set(drag, None)?;
        cx.set(amount, 0.)?;
        cx.set(held, false)
    };
    let prefix = row()
        .h_full()
        .px(px(9.))
        .flex_shrink(0.)
        .text_color(app.colors.muted)
        .text_size(px(11.))
        .cursor(Cursor::EwResize)
        .child(text(label))
        .on_pointer_down(move |event, cx| {
            if !event.is_primary_action() || cx.read(drag)?.is_some() {
                return Ok(());
            }
            cx.focus(focus)?;
            let Some(e) = cx.read(app.state)?.editor() else {
                return Ok(());
            };
            let Some(originals) = batch::originals(e, property) else {
                return Ok(());
            };
            cx.capture_pointer();
            cx.set(held, true)?;
            cx.set(
                drag,
                Some(Rc::new(Drag {
                    pointer: event.pointer_id(),
                    x: event.sample.position.x.get(),
                    originals,
                })),
            )
        })
        .on_pointer_move(move |event, cx| {
            let Some(d) = cx
                .read(drag)?
                .clone()
                .filter(|d| d.pointer == event.pointer_id())
            else {
                return Ok(());
            };
            let dx = event.sample.position.x.get() - d.x;
            let shift = event.sample.modifiers.shift;
            let delta = property.scrub_delta(dx, shift);
            if delta == *cx.read(amount)? {
                return Ok(());
            }
            cx.set(amount, delta)?;
            if delta == 0. {
                return finish(app, cx, field, false);
            }
            cx.update_in_place(app.state, |s| {
                s.preview_property(field, |e| batch::scrub(e, field, &d.originals, delta))
            })?;
            app.paint.sync(app, cx)
        })
        .on_pointer_up(move |event, cx| {
            if event.is_primary_action()
                && cx
                    .read(drag)?
                    .as_ref()
                    .is_some_and(|d| d.pointer == event.pointer_id())
            {
                end(true, cx)?;
                cx.focus(app.focus)?;
            }
            Ok(())
        })
        .on_pointer_cancel(move |id, cx| {
            if cx.read(drag)?.as_ref().is_some_and(|d| d.pointer == id) {
                end(false, cx)?;
            }
            Ok(())
        });
    let parse = move |raw: &str| {
        raw.trim()
            .parse::<f32>()
            .ok()
            .filter(|&n| property.accepts_number(n))
    };
    let input = ui::text_input(app, draft)
        .accessible_label(title)
        .placeholder(amount.map(|v| {
            if *v == 0. {
                SharedString::from(t("mixed"))
            } else {
                SharedString::from(format!("{:+}", super::decimal(*v)))
            }
        }))
        .on_focus(move |cx| {
            cx.set(held, true)?;
            cx.set(app.typing, true)
        })
        .on_change(move |_, cx| {
            if let Some(n) = parse(cx.read(draft)?.text()) {
                cx.update_in_place(app.state, |s| {
                    s.preview_property(field, |e| field.set_number(e, n))
                })?;
                app.paint.sync(app, cx)?;
            }
            Ok(())
        })
        .on_submit(move |_, cx| cx.focus(app.focus))
        .on_blur(move |cx| {
            cx.set(app.typing, false)?;
            let valid = parse(cx.read(draft)?.text()).is_some();
            cx.update_in_place(draft, |d| *d = TextInputState::new(""))?;
            end(valid, cx)
        });
    let entry = row()
        .h(px(30.))
        .min_w(px(0.))
        .track_focus(focus)
        .focusable()
        .on_key_down(move |event, cx| {
            if event.key == Key::Escape {
                end(false, cx)?;
                cx.focus(app.focus)?;
                cx.prevent_default();
            }
            Ok(())
        })
        .child(prefix)
        .child(
            div()
                .min_w(px(0.))
                .flex_1()
                .pl(px(4.))
                .pr(px(2.))
                .child(input),
        );
    number_hint(app, property, title, entry, held)
}
