use super::{editor::Step, *};
use presentation::{MediaCommand, MediaParameter};

impl Step {
    fn command(self, e: &Canvas) -> Option<MediaCommand> {
        match self.action(e)? {
            Action::Media { command, .. } => Some(*command),
            _ => None,
        }
    }

    fn parameter(self, cx: &mut Context<'_>, p: MediaParameter) -> Div {
        let panel = self.panel;
        let app = panel.app;
        let input = field::bind_number(
            app,
            field::Target::Prototype {
                source: panel.source,
                trigger: panel.trigger,
                step: Some(self.index),
            },
            None,
            field::number_input(app, t(p.label), p.min as f32, p.max as f32, p.step as f32),
            move |e| Some(self.command(e)?.parameter()?.value as f32),
            move |e, value| {
                panel.change(e, |item| {
                    self.change(item, |action| {
                        if let Action::Media { command, .. } = action
                            && let Some(updated) = command.with_parameter(value.into())
                        {
                            *command = updated;
                        }
                    })
                })
            },
        );
        field::frame(app, cx).child(input)
    }
}

pub(super) fn choose_target(step: Step, target: usize, cx: &mut Context<'_>) -> Result<()> {
    let Some(e) = cx.read(step.panel.app.state)?.editor() else {
        return Ok(());
    };
    let Some(kind) = e
        .prototype_media_targets()
        .find(|s| s.id == target)
        .map(|s| s.kind)
    else {
        return Ok(());
    };
    step.edit(cx, |action| {
        if let Action::Media {
            target: id,
            command,
        } = action
        {
            *id = target;
            if !command.supports(kind) {
                *command = MediaCommand::Toggle;
            }
        }
    })
}

pub(super) fn controls(step: Step, cx: &mut Context<'_>) -> Div {
    let app = step.panel.app;
    let kind = app
        .state
        .derived(cx, move |s| {
            let e = s.editor()?;
            let Action::Media { target, .. } = step.action(e)? else {
                return None;
            };
            e.shapes
                .get(*e.scene_index().shapes.get(target)?)
                .map(|s| s.kind)
        })
        .expect("media target");
    let command = app
        .state
        .derived(cx, move |s| {
            s.editor()
                .and_then(|e| step.command(e))
                .map(MediaCommand::label)
        })
        .expect("media command");
    div()
        .items_stretch()
        .gap(px(7.))
        .child(caption(app, "prototype-media-operation"))
        .child_match(kind, move |kind| {
            let kind = (*kind)?;
            let options = MediaCommand::CHOICES
                .into_iter()
                .filter(|c| c.supports(kind))
                .map(|c| SelectOption::new(c.label(), t(c.label())));
            let value = command.map(|key| key.map(SharedString::from));
            Some(field::select(app, value, options).on_change(move |v, cx| {
                step.edit(cx, |action| {
                    if let Action::Media { command, .. } = action
                        && command.label() != v.as_str()
                        && let Some(choice) = MediaCommand::CHOICES
                            .into_iter()
                            .find(|c| c.label() == v.as_str() && c.supports(kind))
                    {
                        *command = choice;
                    }
                })
            }))
        })
        .child_match(command, move |key| {
            let parameter = MediaCommand::CHOICES
                .into_iter()
                .find(|c| Some(c.label()) == *key)?
                .parameter()?;
            Some(component(move |cx| step.parameter(cx, parameter)))
        })
}
