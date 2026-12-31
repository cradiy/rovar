use crate::app::App;
use solor::{
    AsyncContext, Context, Div, Signal, TaskHandle,
    layout::Origin,
    pointer::{TouchPanPhase, TouchPanResponse},
};
use std::{cell::Cell, rc::Rc, time::Duration};

fn long_press_timeout() -> Duration {
    #[cfg(target_os = "android")]
    if let Ok(ms) = solor_platform::android::with_activity(|env, _| {
        let value = env.call_static_method(
            "android/view/ViewConfiguration",
            "getLongPressTimeout",
            "()I",
            &[],
        )?;
        Ok(u64::try_from(value.i()?)?)
    }) {
        return Duration::from_millis(ms);
    }
    Duration::from_millis(500)
}

pub(crate) fn long_press_menu(app: App, target: Div, open: Signal<bool>) -> Div {
    on_long_press(app, target, move |_, cx| cx.set(open, true))
}

/// Captured drags check their own pointer state, since they bypass touch pan.
pub(crate) fn schedule_long_press(
    app: App,
    cx: &mut Context<'_>,
    fire: impl FnOnce(&AsyncContext) -> anyhow::Result<bool> + 'static,
) -> TaskHandle {
    let timeout = long_press_timeout();
    cx.spawn(move |cx| async move {
        solor::sleep(timeout).await?;
        if fire(&cx)? {
            cx.read(app.state, |s| s.window.long_press_feedback())?;
        }
        Ok(())
    })
}

/// Keep tap and scroll handling in Solor until a stationary touch fires.
pub(crate) fn on_long_press(
    app: App,
    target: Div,
    action: impl Fn(Origin, &AsyncContext) -> anyhow::Result<()> + Copy + 'static,
) -> Div {
    if !app.home.mobile() {
        return target;
    }
    let timer = Cell::new(None::<TaskHandle>);
    // A menu can be dismissed before lift. The contact still consumed its tap.
    let fired = Rc::new(Cell::new(false));
    target.on_touch_pan(move |event, cx| {
        if event.phase == TouchPanPhase::Move && !fired.get() {
            let dx = event.sample.position.x - event.start.x;
            let dy = event.sample.position.y - event.start.y;
            // Match Solor's touch scroll threshold in logical pixels.
            if dx.get().hypot(dy.get()) < 8. {
                return Ok(TouchPanResponse::Pending);
            }
        }
        if let Some(task) = timer.take() {
            task.cancel();
        }
        if event.phase == TouchPanPhase::Start {
            let start = event.start;
            let fired = fired.clone();
            fired.set(false);
            timer.set(Some(schedule_long_press(app, cx, move |cx| {
                action(start, cx)?;
                fired.set(true);
                Ok(true)
            })));
            return Ok(TouchPanResponse::Pending);
        }
        Ok(if fired.get() {
            TouchPanResponse::Claim
        } else {
            TouchPanResponse::Ignore
        })
    })
}
