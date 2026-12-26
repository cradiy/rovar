use super::*;
use crate::scene::bezier::{local, ui};
use rovar_core::arrangement::SpacingPlan as Plan;
#[cfg(test)]
mod tests;
mod view;

pub(in crate::editor) struct State {
    input: Entity<TextInput>,
    edit: Option<(Plan, usize)>,
    drag: Option<(Plan, Vec<Change>)>,
    invalid: bool,
    _subscriptions: Vec<Subscription>,
}
impl State {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let input = cx.new(TextInput::new);
        let submit = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Submit(_)) && this.finish_spacing_input(true, cx) {
                this.focus.focus(window, cx);
            }
        });
        let blur = cx.on_blur(&input.focus_handle(cx), window, |this, _, cx| {
            if !this.finish_spacing_input(true, cx) {
                this.finish_spacing_input(false, cx);
            }
        });
        Self {
            input,
            edit: None,
            drag: None,
            invalid: false,
            _subscriptions: vec![submit, blur],
        }
    }
    pub fn editing(&self) -> bool {
        self.edit.is_some()
    }
}

fn label(value: f32) -> String {
    if (value - value.round()).abs() < 0.001 {
        format!("{value:.0}")
    } else {
        format!("{value:.2}").trim_end_matches('0').to_owned()
    }
}

impl Workspace {
    fn spacing_plan(&self) -> Option<Plan> {
        let ids = self.selection_ids();
        let parent = self.layer_parent(*ids.first()?);
        if ids.len() < 2
            || ids.iter().any(|id| {
                !self.layer_editable(*id)
                    || self.layer_parent(*id) != parent
                    || self.is_layout_flow_item(*id)
            })
        {
            return None;
        }
        let rects = ids
            .into_iter()
            .map(|id| self.world_bounds(id).map(|r| (id, r)))
            .collect::<Option<Vec<_>>>()?;
        Plan::new(rects)
    }

    fn apply_spacing(&mut self, plan: &Plan, gap: f32) {
        for (id, target) in plan.positions(gap) {
            if let Some(current) = self.world_bounds(id) {
                self.translate_root(id, ui(plan.delta(current, target)));
            }
        }
    }

    fn begin_spacing(
        &mut self,
        index: usize,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.gesture.is_some() {
            return;
        }
        let Some(plan) = self.spacing_plan() else {
            return;
        };
        let Some(original) = plan.gap(index) else {
            return;
        };
        self.finish_spacing_input(false, cx);
        self.seal_text_edits(cx);
        let kind = GestureKind::Spacing {
            axis: plan.axis(),
            original,
        };
        let before = self.before_geometry();
        self.spacing.drag = Some((plan, before));
        self.begin(kind, event.position, event.button, window, cx);
    }

    pub(in crate::editor) fn move_spacing(
        &mut self,
        original: f32,
        delta: Point<f32>,
        cx: &mut Context<Self>,
    ) {
        let Some((plan, before)) = self.spacing.drag.take() else {
            return;
        };
        if let Some(gap) = plan.dragged_gap(original, local(delta), self.view.zoom) {
            self.apply_spacing(&plan, gap);
        } else {
            self.restore_batch(&before, cx);
        }
        self.spacing.drag = Some((plan, before));
        self.sync_fields(cx);
    }

    pub(in crate::editor) fn finish_spacing(&mut self, commit: bool, cx: &mut Context<Self>) {
        if let Some((_, before)) = self.spacing.drag.take() {
            if !commit {
                self.restore_batch(&before, cx);
            } else if self.batch_changed(&before, cx) {
                self.history.borrow_mut().record(before, None);
            }
            self.sync_fields(cx);
        }
    }

    fn edit_spacing(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.gesture.is_some() {
            return;
        }
        let Some(plan) = self.spacing_plan() else {
            return;
        };
        let Some(original) = plan.gap(index) else {
            return;
        };
        let value = original.to_string();
        self.spacing
            .input
            .update(cx, |input, cx| input.set_value(value, cx));
        self.spacing.edit = Some((plan, index));
        self.spacing.invalid = false;
        self.spacing.input.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    pub(in crate::editor) fn finish_spacing_input(
        &mut self,
        commit: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((plan, index)) = self.spacing.edit.as_ref() else {
            return true;
        };
        if !commit
            || self.spacing.input.read(cx).value().as_ref() == plan.gap(*index).unwrap().to_string()
            || self
                .spacing_plan()
                .is_none_or(|current| current.ids() != plan.ids() || current.axis() != plan.axis())
        {
            self.spacing.edit = None;
            self.spacing.invalid = false;
            cx.notify();
            return true;
        }
        let value = Plan::parse_gap(self.spacing.input.read(cx).value().as_ref());
        let Some(value) = value else {
            self.spacing.invalid = true;
            cx.notify();
            return false;
        };
        let (plan, _) = self.spacing.edit.take().unwrap();
        self.spacing.invalid = false;
        self.seal_text_edits(cx);
        let before = self.before_geometry();
        self.apply_spacing(&plan, value);
        if self.batch_changed(&before, cx) {
            self.history.borrow_mut().record(before, None);
        }
        self.sync_fields(cx);
        cx.notify();
        true
    }
}
