use super::*;
use std::cell::RefCell;
use uic::components::input::{Input, InputAppearance};

type Target = (usize, usize, Trigger, usize, Action);

pub(super) struct State {
    input: Entity<TextInput>,
    target: RefCell<Option<Target>>,
    _subscriptions: Vec<Subscription>,
}

impl State {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let input = cx.new(TextInput::new);
        let submit = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Submit(_)) {
                this.apply_media_parameter(window, cx);
            }
        });
        let blur = cx.on_blur(&input.focus_handle(cx), window, |this, window, cx| {
            this.apply_media_parameter(window, cx);
        });
        Self {
            input,
            target: RefCell::new(None),
            _subscriptions: vec![submit, blur],
        }
    }
}

impl Workspace {
    pub(super) fn prototype_media(&self, cx: &gpui::App) -> Vec<(usize, String)> {
        self.prototype_media_targets()
            .map(|s| (s.id, self.layer_name(s.id, cx)))
            .collect()
    }

    pub(super) fn commit_media_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .presentation
            .media
            .input
            .focus_handle(cx)
            .is_focused(window)
        {
            self.apply_media_parameter(window, cx);
        }
    }

    fn apply_media_parameter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((generation, id, trigger, index, action @ Action::Media { target, command })) =
            self.presentation.media.target.borrow().clone()
        else {
            return;
        };
        if generation != self.pages.generation
            || self.selection_ids() != BTreeSet::from([id])
            || self.presentation.trigger != trigger
            || self.prototype_action_index(id, trigger) != index
            || self.prototype_action(id, trigger) != Some(action)
        {
            return;
        }
        let Some(previous) = command.parameter() else {
            return;
        };
        let value = self
            .presentation
            .media
            .input
            .read(cx)
            .value()
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite());
        let updated = value.and_then(|value| command.with_parameter(value));
        if let Some(command) = updated {
            self.set_prototype_action(
                id,
                trigger,
                Some(Action::Media { target, command }),
                window,
                cx,
            );
        }
        let value = updated
            .and_then(MediaCommand::parameter)
            .map_or(previous.value, |parameter| parameter.value);
        self.presentation
            .media
            .input
            .update(cx, |input, cx| input.set_value(value.to_string(), cx));
    }

    pub(super) fn media_action_controls(
        &self,
        id: usize,
        trigger: Trigger,
        action: Option<Action>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let mut el = div().flex().flex_col().gap(px(6.));
        let Some(action @ Action::Media { command, .. }) = action else {
            self.presentation.media.target.replace(None);
            return None;
        };
        el = el
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(MUTED.color())
                    .child(t("prototype-media-operation")),
            )
            .child(self.presentation_menu(Some(id), controls::Menu::MediaControl, cx));
        let Some(parameter) = command.parameter() else {
            self.presentation.media.target.replace(None);
            return Some(el);
        };
        let (label, value) = (parameter.label, parameter.value);
        let key = Some((
            self.pages.generation,
            id,
            trigger,
            self.prototype_action_index(id, trigger),
            action,
        ));
        if self.presentation.media.target.replace(key.clone()) != key {
            self.presentation
                .media
                .input
                .update(cx, |input, cx| input.set_value(value.to_string(), cx));
        }
        el = el
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(MUTED.color())
                    .child(t(label)),
            )
            .child(
                Input::new(&self.presentation.media.input)
                    .w_full()
                    .h(px(32.))
                    .px(px(8.))
                    .rounded(px(6.))
                    .bg(Color::Input.color())
                    .border_color(Color::Hover.color())
                    .text_size(px(12.))
                    .text_color(TEXT.color())
                    .appearance(InputAppearance {
                        caret_height: px(16.),
                        ..crate::ui::theme::input_appearance()
                    }),
            );
        Some(el)
    }
}
