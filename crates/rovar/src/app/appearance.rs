use std::time::Duration;

use anyhow::Result;
use solor::{AsyncContext, Context, Div, Signal, SnapshotTransition, snapshot_transition};
use solor_effects::WaveReveal;
use solor_platform::WindowHandle;

use super::Studio;
use crate::settings;

const CENTER: [f32; 2] = [0.5, 0.5];
const BOTTOM_SHEET: [f32; 2] = [0.5, 0.85];

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Appearance {
    pub dark: bool,
    origin: [f32; 2],
    revision: u64,
}

#[cfg(any(test, target_os = "android"))]
impl Appearance {
    pub fn system_bars(
        self,
        progress: f32,
        width: f32,
        height: f32,
    ) -> solor_platform::SystemBarAppearance {
        use solor_platform::{SystemBarAppearance, SystemBarStyle};

        // Android draws the icons outside the snapshot. Match the reveal at
        // the status icons near the corners and the bottom gesture handle.
        let [x, y] = self.origin;
        let radius = progress * (width * x.max(1. - x)).hypot(height * y.max(1. - y));
        let style = |u: f32, v: f32| {
            let covered = progress >= 1. || radius >= ((x - u) * width).hypot((y - v) * height);
            if self.dark == covered {
                SystemBarStyle::Light
            } else {
                SystemBarStyle::Dark
            }
        };
        SystemBarAppearance {
            status: style(0.1, 0.02),
            navigation: style(0.5, 0.98),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Theme {
    pub current: Signal<Appearance>,
    pending: Signal<Option<[f32; 2]>>,
    pointer: Signal<[f32; 2]>,
    #[cfg(target_os = "android")]
    pub progress: Signal<f32>,
}

impl Theme {
    pub fn new(cx: &mut Context<'_>, dark: bool, transition: &SnapshotTransition) -> Self {
        transition.prewarm(WaveReveal::shader());
        #[cfg(target_os = "android")]
        let progress = {
            let active = transition.active_signal();
            let progress = transition.progress_signal();
            cx.derived(move |r| {
                Ok(if *r.read(active)? {
                    solor::ease_out_cubic(*r.read(progress)?)
                } else {
                    1.
                })
            })
            .expect("theme reveal progress")
        };
        Self {
            current: cx.signal(Appearance {
                dark,
                origin: CENTER,
                revision: 0,
            }),
            pending: cx.signal(None),
            pointer: cx.signal(CENTER),
            #[cfg(target_os = "android")]
            progress,
        }
    }

    // Only track the settings page. Canvas pointer motion must stay off this path.
    pub fn track(self, view: Div) -> Div {
        view.on_hover_position(move |position, cx| {
            // The select overlay temporarily takes hover away from the page.
            if let Some(p) = position
                && p.size.width.get() > 0.
                && p.size.height.get() > 0.
            {
                let x = p.position.x.get() / p.size.width.get();
                let y = p.position.y.get() / p.size.height.get();
                cx.set(self.pointer, [x, y])?;
            }
            Ok(())
        })
    }

    pub fn select(self, cx: &mut Context<'_>, phone: bool) -> Result<()> {
        let origin = if phone {
            BOTTOM_SHEET
        } else {
            *cx.read(self.pointer)?
        };
        cx.set(self.pending, Some(origin))
    }

    // Changes from the system or another window have no local pointer origin.
    pub fn sync(self, cx: &AsyncContext) -> Result<()> {
        cx.set(self.pending, Some(CENTER))
    }

    pub fn remount(self, cx: &mut Context<'_>) -> Result<()> {
        cx.update(self.current, |a| a.revision += 1)
    }

    fn apply(
        self,
        cx: &mut Context<'_>,
        transition: &SnapshotTransition,
        dark: bool,
        duration: Duration,
    ) -> Result<()> {
        let Some(origin) = cx.update_in_place(self.pending, Option::take)? else {
            return Ok(());
        };
        let old = *cx.read(self.current)?;
        if old.dark == dark {
            return self.remount(cx);
        }
        let next = Appearance {
            dark,
            origin,
            revision: old.revision + 1,
        };
        let spec = WaveReveal::new()
            .origin(origin[0], origin[1])
            .amplitude(8.)
            .duration(duration)
            .into_spec();
        transition.start(cx, spec, move |cx| cx.set(self.current, next))
    }

    pub fn host(
        self,
        transition: SnapshotTransition,
        window: WindowHandle,
        state: Signal<Studio>,
        content: Div,
    ) -> Div {
        // Keep the snapshot host mounted while the page tree changes palettes.
        let view = content.on_frame_when(self.pending.map(Option::is_some), {
            let transition = transition.clone();
            move |_, cx| {
                let dark = settings::dark_theme(
                    &cx.read(state)?.library.config.borrow(),
                    window.color_scheme(),
                );
                let duration = if window.prefers_reduced_motion() {
                    Duration::ZERO
                } else {
                    Duration::from_millis(460).mul_f32(window.animation_scale())
                };
                self.apply(cx, &transition, dark, duration)
            }
        });
        snapshot_transition(transition, view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use solor::{Draw, Styled, Ui, component, div, layout::Size, px, rgb};
    use solor_platform::SystemBarStyle::{Dark, Light};

    #[test]
    fn only_a_palette_change_captures_the_old_page() -> Result<()> {
        let mut ui = Ui::new();
        let transition = SnapshotTransition::new(&mut ui.context());
        let theme = Theme::new(&mut ui.context(), false, &transition);
        let content = div().w_full().h_full().child_match(theme.current, |a| {
            let color = rgb(if a.dark { 0 } else { 0xffffff });
            Some(div().w_full().h_full().bg(color))
        });
        let host = snapshot_transition(transition.clone(), content);
        let view = ui.mount(component(move |_| host))?;
        let size = Size {
            width: px(320.),
            height: px(200.),
        };
        ui.flush()?;
        ui.layout(view, size)?;
        let frame = ui.record_frame(view)?;
        assert!(!frame.requests_animation_frame());
        ui.accept_pointer_frame(frame.into_pointer_frame())?;

        let duration = Duration::from_millis(460);
        theme.select(&mut ui.context(), false)?;
        theme.apply(&mut ui.context(), &transition, false, duration)?;
        ui.flush()?;
        assert!(!transition.is_active());
        assert_eq!(ui.context().read(theme.current)?.revision, 1);

        ui.layout(view, size)?;
        theme.select(&mut ui.context(), true)?;
        theme.apply(&mut ui.context(), &transition, true, duration)?;
        assert!(!ui.context().read(theme.current)?.dark);
        ui.flush()?;
        ui.layout(view, size)?;
        let frame = ui.record_frame(view)?;
        let [Draw::LayerPair { params, .. }] = frame.draws() else {
            panic!("expected a theme reveal");
        };
        assert_eq!(params[1..3], BOTTOM_SHEET);
        assert!(ui.context().read(theme.current)?.dark);

        // Turning off animation during a reveal must also discard its snapshot.
        theme.select(&mut ui.context(), false)?;
        theme.apply(&mut ui.context(), &transition, false, Duration::ZERO)?;
        assert!(!transition.is_active());
        assert!(!ui.context().read(theme.current)?.dark);
        Ok(())
    }

    #[test]
    fn bottom_sheet_reveal_reaches_navigation_before_status_icons() {
        for (dark, from, to) in [(true, Dark, Light), (false, Light, Dark)] {
            let page = Appearance {
                dark,
                origin: BOTTOM_SHEET,
                revision: 1,
            };
            for (progress, status, nav) in [(0., from, from), (0.5, from, to), (1., to, to)] {
                let bars = page.system_bars(progress, 412., 915.);
                assert_eq!((bars.status, bars.navigation), (status, nav));
            }
        }
    }
}
