use super::*;
use crate::scene::{bezier::local, mask};
use rovar_core::geometry::{around, center, point};

pub(super) struct Hover {
    // Capture the original hit region so changing variant geometry or actions
    // cannot cause repeated enter/leave cycles under a stationary pointer.
    region: mask::Outline,
    masks: Vec<mask::Outline>,
    view: Viewport,
    bounds: Bounds<Pixels>,
    restore: Option<HoverSnapshot>,
    root: usize,
    exit: HoverExit,
    transition: Transition,
}

struct HoverSnapshot {
    raised: Vec<usize>,
    media: Vec<(usize, super::super::media::MediaSnapshot)>,
    media_only: bool,
    scroll_offsets: std::collections::HashMap<usize, Point<f32>>,
    page: crate::document::Page,
    current: usize,
    history: Vec<usize>,
    view: Viewport,
    bounds: Bounds<Pixels>,
    visual: transition::Visual,
    overlay: Option<overlay::Overlay>,
    overlay_transition: Transition,
}

impl Hover {
    fn contains(&self, position: Point<Pixels>) -> bool {
        let world = self
            .view
            .world((position - self.bounds.origin).map(f32::from));
        let world = local(world);
        self.bounds.contains(&position)
            && self.region.contains(world)
            && self.masks.iter().all(|mask| mask.contains(world))
    }
}

impl Workspace {
    pub(super) fn prototype_component(&self, source: usize) -> Option<usize> {
        std::iter::once(source)
            .chain(self.ancestors(source))
            .find(|id| self.hierarchy.components.contains_key(id))
    }

    pub(super) fn prototype_variants(&self, source: usize) -> Vec<(uuid::Uuid, String)> {
        let Some(root) = self.prototype_component(source) else {
            return Vec::new();
        };
        let component = &self.hierarchy.components[&root].component;
        self.pages
            .component_sets
            .values()
            .find(|set| set.variants.contains_key(component))
            .into_iter()
            .flat_map(|set| &set.variants)
            .filter(|(id, _)| *id != component)
            .filter_map(|(id, name)| Some((uuid::Uuid::parse_str(id).ok()?, name.clone())))
            .collect()
    }

    pub(super) fn activate_prototype(
        &mut self,
        source: usize,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Action::Multiple { actions } = action {
            self.activate_multiple(source, actions, window, cx);
            return;
        }
        if let Action::ScrollTo { target } = action {
            self.playback_scroll_to(target, window, cx);
            return;
        }
        if let Action::SetProperty { target, property } = &action {
            if self.presentation.playback.is_some() {
                let mut page = self.snapshot_page_state(cx);
                if property.apply(&mut page, *target).is_ok() {
                    self.freeze_playback_visual(window, cx);
                    let visibility = matches!(
                        property,
                        crate::scene::presentation::property::Property::Visible(_)
                    )
                    .then(|| page.hierarchy.groups.get(target))
                    .flatten()
                    .filter(|group| group.boolean.is_none())
                    .map(|group| !group.layer.hidden);
                    self.apply_component_page(page, window, cx);
                    if let Some(visible) = visibility {
                        // Revealed containers form a playback-only stack above sibling controls.
                        self.presentation.raised.retain(|id| id != target);
                        if visible {
                            self.presentation.raised.push(*target);
                        }
                    }
                    self.presentation.playback.as_mut().unwrap().visual =
                        transition::Visual::default();
                    cx.notify();
                }
            }
            return;
        }
        if let Action::Media { target, command } = action {
            if self.presentation.playback.is_some() {
                if self
                    .shapes
                    .iter()
                    .any(|s| s.id == target && s.kind == ShapeKind::Audio)
                {
                    self.control_audio(target, command, cx);
                } else {
                    self.control_video(target, command, window, cx);
                }
            }
            return;
        }
        let Action::ChangeVariant { target } = action else {
            self.playback_action(action, cx);
            return;
        };
        if self.presentation.playback.is_none()
            || !self
                .prototype_variants(source)
                .iter()
                .any(|(id, _)| *id == target)
        {
            return;
        }
        let root = self.prototype_component(source).unwrap();
        let mut page = self.snapshot_page_state(cx);
        if let Err(error) = crate::scene::components::variants::switch(
            &mut page,
            root,
            &target.to_string(),
            &self.pages.components,
            &self.pages.component_sets,
        ) {
            log::warn!("Could not switch preview variant: {error:#}");
            return;
        }
        self.pause_media(cx);
        self.freeze_playback_visual(window, cx);
        self.apply_component_page(page, window, cx);
        self.presentation.playback.as_mut().unwrap().visual = transition::Visual::default();
        self.set_selection(BTreeSet::new(), cx);
        cx.notify();
    }

    pub(super) fn playback_pointer(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(hover) = self
            .presentation
            .playback
            .as_ref()
            .and_then(|p| p.hover.as_ref())
        {
            if hover.contains(position) {
                self.playback_hover(true, cx);
                return;
            }
            self.leave_playback_hover(window, cx);
            self.playback_hover(false, cx);
            return;
        }
        let world = self.playback_world(position);
        let mut click = false;
        let mut hover = None;
        if let Some(hit) = self.playback_target(world) {
            for (id, interaction) in self.playback_interactions(hit) {
                click |= interaction.click.is_some();
                if hover.is_none() {
                    hover = interaction.hover.as_ref().map(|action| (id, action));
                }
                if click && hover.is_some() {
                    break;
                }
            }
        }
        let hover = hover.map(|(id, action)| (id, action.clone()));
        self.playback_hover(click || hover.is_some(), cx);
        // Keep the entry latch across a variant swap so two hover variants cannot
        // repeatedly switch each other while the pointer remains on the component.
        let entered = hover
            .as_ref()
            .map(|(id, _)| self.prototype_component(*id).unwrap_or(*id));
        let Some(playback) = &mut self.presentation.playback else {
            return;
        };
        if playback.entered != entered {
            playback.entered = entered;
            if let Some((source, action)) = hover {
                if action.steps().iter().all(|action| !matches!(action, Action::ChangeVariant { target } if !self.prototype_variants(source).iter().any(|(id, _)| id == target)))
                {
                    let rect = self.world_rect(source).unwrap();
                    let mut region = mask::outline(
                        &self.hierarchy,
                        &self.shapes,
                        &self.boards,
                        &mut self.boolean_cache.borrow_mut(),
                        source,
                    );
                    if region.0.is_empty() {
                        region.0.push(
                            [
                                point(rect.x, rect.y),
                                point(rect.x + rect.width, rect.y),
                                point(rect.x + rect.width, rect.y + rect.height),
                                point(rect.x, rect.y + rect.height),
                            ]
                            .map(|p| {
                                around(
                                    p,
                                    center(rect),
                                    self.object_rotation(source),
                                )
                            })
                            .to_vec(),
                        );
                    }
                    let included = self.layer_ids().into_iter().collect();
                    let offset = local(self.playback_scroll_offset(source));
                    for contour in &mut region.0 {
                        for p in contour {
                            *p -= offset;
                        }
                    }
                    let mut groups = mask::ancestors(&self.hierarchy, source, &included);
                    if mask::source(&self.hierarchy, source).is_some() {
                        groups.push(source);
                    }
                    let masks = groups
                        .into_iter()
                        .map(|id| {
                            let source = mask::source(&self.hierarchy, id).unwrap();
                            let mut outline = mask::outline(
                                &self.hierarchy,
                                &self.shapes,
                                &self.boards,
                                &mut self.boolean_cache.borrow_mut(),
                                source,
                            );
                            let offset = local(self.playback_scroll_offset(source));
                            for contour in &mut outline.0 {
                                for p in contour {
                                    *p -= offset;
                                }
                            }
                            outline
                        })
                        .chain(
                            self.presentation
                                .scroll
                                .nodes
                                .get(&source)
                                .and_then(|n| n.clip)
                                .map(|clip| {
                                    mask::Outline(vec![vec![
                                        local(clip.origin),
                                        local(clip.top_right()),
                                        local(clip.bottom_right()),
                                        local(clip.bottom_left()),
                                    ]])
                                }),
                        )
                        .collect();
                    let page = self.snapshot_page_state(cx);
                    let p = self.presentation.playback.as_ref().unwrap();
                    let restore = Some(HoverSnapshot {
                        raised: self.presentation.raised.clone(),
                        media: action.steps().iter().filter_map(|a| match a { Action::Media { target, .. } => Some(*target), _ => None })
                            .collect::<BTreeSet<_>>().into_iter().map(|target| (target, self.media_snapshot(target, cx))).collect(),
                        media_only: action.steps().iter().all(|a| matches!(a, Action::Media { .. })),
                        scroll_offsets: self.presentation.scroll.offsets.clone(),
                        page,
                        current: p.current,
                        history: p.history.clone(),
                        view: self.view,
                        bounds: self.bounds.get(),
                        visual: p.visual.clone(),
                        overlay: p.overlay,
                        overlay_transition: p.overlay_transition,
                    });
                    let (hover_view, hover_bounds) = self.playback_coordinates();
                    self.presentation.playback.as_mut().unwrap().hover = Some(Hover {
                        region,
                        masks,
                        restore,
                        view: hover_view,
                        bounds: hover_bounds,
                        root: self.prototype_component(source).unwrap_or(source),
                        exit: self.hierarchy.interactions[&source].hover_exit,
                        transition: self.prototype_transition(source, Trigger::Hover),
                    });
                }
                self.presentation.playback.as_mut().unwrap().transition =
                    self.prototype_transition(source, Trigger::Hover);
                self.activate_prototype(source, action, window, cx);
            }
        }
    }

    fn restore_playback_hover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(snapshot) = self
            .presentation
            .playback
            .as_mut()
            .and_then(|p| p.hover.as_mut())
            .and_then(|h| h.restore.take())
        {
            self.restore_hover_snapshot(snapshot, window, cx);
        }
    }

    fn restore_hover_snapshot(
        &mut self,
        snapshot: HoverSnapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if snapshot.media_only {
            for (target, state) in snapshot.media {
                self.restore_media(target, state, window, cx);
            }
            return;
        }
        self.pause_media(cx);
        if self.presentation.playback.as_ref().unwrap().visual != snapshot.visual {
            self.freeze_playback_visual(window, cx);
        }
        self.apply_component_page(snapshot.page, window, cx);
        self.presentation.scroll.offsets = snapshot.scroll_offsets;
        self.presentation.scroll.dirty = true;
        self.refresh_playback_scroll();
        for (target, state) in snapshot.media {
            self.restore_media(target, state, window, cx);
        }
        self.presentation.raised = snapshot.raised;
        self.restore_playback_visual(snapshot.visual);
        let p = self.presentation.playback.as_mut().unwrap();
        p.current = snapshot.current;
        p.history = snapshot.history;
        p.overlay = snapshot.overlay;
        p.overlay_transition = snapshot.overlay_transition;
        self.view = snapshot.view;
        self.bounds.set(snapshot.bounds);
        cx.notify();
    }

    pub(super) fn commit_playback_hover(&mut self) {
        if let Some(p) = &mut self.presentation.playback {
            p.hover = None;
            p.entered = None;
        }
    }

    pub(super) fn leave_playback_hover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let hover = self.presentation.playback.as_mut().and_then(|p| {
            p.entered = None;
            p.hover.take()
        });
        let Some(hover) = hover else {
            return;
        };
        // A click consumes the temporary state and takes precedence over its exit action.
        let Some(snapshot) = hover.restore else {
            return;
        };
        match hover.exit {
            HoverExit::Keep => (),
            HoverExit::Restore | HoverExit::ChangeVariant { .. } => {
                self.presentation.playback.as_mut().unwrap().transition = hover.transition;
                self.restore_hover_snapshot(snapshot, window, cx);
                if let HoverExit::ChangeVariant { target } = hover.exit {
                    self.activate_prototype(
                        hover.root,
                        Action::ChangeVariant { target },
                        window,
                        cx,
                    );
                }
                cx.notify();
            }
        }
    }

    pub(super) fn playback_click(
        &mut self,
        source: usize,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let transition = self.prototype_transition(source, Trigger::Click);
        let root = self.prototype_component(source);
        if let Some(p) = &mut self.presentation.playback
            && let Some(hover) = &mut p.hover
            && hover
                .restore
                .as_ref()
                .is_some_and(|s| s.current != p.current || s.overlay != p.overlay)
        {
            // Clicking the destination commits a hovered navigation before the
            // destination's action runs, preserving its place in the history.
            hover.restore = None;
        }
        self.restore_playback_hover(window, cx);
        // An explicit click commits its own action after removing the temporary
        // hover state. The entry latch remains until the pointer leaves.
        let source = if action
            .steps()
            .iter()
            .any(|a| matches!(a, Action::ChangeVariant { .. }))
        {
            root.unwrap_or(source)
        } else {
            source
        };
        self.presentation.playback.as_mut().unwrap().transition = transition;
        self.activate_prototype(source, action, window, cx);
    }
}
