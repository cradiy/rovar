use crate::ui::{self, Palette};
use solor::{Div, ImageAsset, Signal, div, style::ObjectFit};
use solor_platform::WindowHandle;
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Motion {
    phase: f32,
    x: f32,
    y: f32,
}

impl Motion {
    pub(super) fn sheen(self) -> f32 {
        self.x * 12. + self.phase.sin() * 4.
    }
}

pub(super) fn surface(c: Palette, motion: Signal<Motion>, window: &WindowHandle) -> Div {
    let ramp = std::array::from_fn::<_, 256, _>(|index| {
        let u = index as f32 / 127.5 - 1.;
        let body = (1. - u * u).max(0.).powf(1.4);
        let crest = (-((u - 0.16) / 0.32).powi(2)).exp();
        body * 0.10 + crest * 0.25
    });
    let pointer = Rc::new(Cell::new((0., 0.)));
    let target = pointer.clone();
    let mut last = None;
    let window = window.clone();
    div()
        .on_pointer_move(move |event, _| {
            let pt = event.content_position();
            let size = event.content_size();
            target.set((
                2. * pt.x.get() / size.width.get().max(1.) - 1.,
                2. * pt.y.get() / size.height.get().max(1.) - 1.,
            ));
            Ok(())
        })
        .on_frame(move |now, cx| {
            let dt = (now - *last.get_or_insert(now)).as_secs_f32();
            if dt < 1. / 30. {
                return Ok(());
            }
            last = Some(now);
            if window.prefers_reduced_motion() {
                return Ok(());
            }
            let dt = dt.min(0.05);
            let (x, y) = pointer.get();
            let ease = 1. - (-dt * 3.).exp();
            cx.update_in_place(motion, |m| {
                m.phase = (m.phase + dt * 0.13) % std::f32::consts::TAU;
                m.x += (x - m.x) * ease;
                m.y += (y - m.y) * ease;
            })
        })
        .child(ui::floating_layer().paint(move |cx| {
            let m = *cx.read(motion)?;
            let w = cx.size.width.get().max(1.);
            let h = cx.size.height.get().max(1.);
            // These broad, soft folds can share a single low-resolution surface.
            let (width, height) = (320_usize, 200_usize);
            let mut bytes =
                [c.workspace.red, c.workspace.green, c.workspace.blue, 255].repeat(width * height);
            for (level, offset, strength) in [(0.19, 0.2, 0.8), (0.53, 2.1, 0.55), (0.86, 4.3, 0.7)]
            {
                let drift = (m.phase + offset).sin();
                for col in 0..width {
                    let x = col as f32 / width as f32;
                    let t = (x - m.x * 12. / w + 0.16) / 1.32;
                    let wave = t * std::f32::consts::TAU * 0.72 + offset;
                    let center =
                        level + m.y * 8. / h + 0.115 * wave.sin() + 0.028 * (m.phase + wave).sin();
                    let radius = w.min(1450.) / h
                        * (0.075 + 0.025 * (wave + drift * 0.4).cos())
                        * (0.72 + 0.28 * (wave + drift * 0.2).cos());
                    let start = (center - radius) * height as f32;
                    let extent = 2. * radius * height as f32;
                    let light = strength * (1. - x * 0.55);
                    for row in start.ceil() as usize..height.min((start + extent).ceil() as usize) {
                        let index = ((row as f32 - start) * 255. / extent) as usize;
                        let weight = light * ramp[index.min(255)];
                        let at = (row * width + col) * 4;
                        for (base, tint) in bytes[at..at + 3].iter_mut().zip([
                            c.accent.red,
                            c.accent.green,
                            c.accent.blue,
                        ]) {
                            *base = (f32::from(*base)
                                + (f32::from(tint) - f32::from(*base)) * weight)
                                .round() as u8;
                        }
                    }
                }
            }
            let image = ImageAsset::from_premultiplied_rgba8(width as u32, height as u32, bytes)?;
            cx.paint_image(Default::default(), cx.size, &image, ObjectFit::Fill)
        }))
}
