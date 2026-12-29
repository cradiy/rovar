use crate::scene::layer::LayerState;
use gpui::*;

pub(super) fn shader() -> EffectShader {
    EffectShader::wgsl_two_images(include_str!("blend.wgsl"))
}

pub(in crate::editor) fn composite(
    background: Vec<AnyElement>,
    foreground: Vec<AnyElement>,
    state: LayerState,
    backdrop: Option<crate::scene::effects::backdrop::Filter>,
) -> AnyElement {
    let surface = |elements| {
        div()
            .absolute()
            .inset_0()
            .children(elements)
            .into_any_element()
    };
    Blended {
        background: (!background.is_empty()).then(|| surface(background)),
        foreground: surface(foreground),
        state,
        backdrop,
    }
    .into_any_element()
}

struct Blended {
    background: Option<AnyElement>,
    foreground: AnyElement,
    state: LayerState,
    backdrop: Option<crate::scene::effects::backdrop::Filter>,
}

impl IntoElement for Blended {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for Blended {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut children: Vec<_> = self
            .background
            .iter_mut()
            .map(|el| el.request_layout(window, cx))
            .collect();
        children.push(self.foreground.request_layout(window, cx));
        let style = Style {
            position: Position::Absolute,
            size: size(relative(1.).into(), relative(1.).into()),
            ..Default::default()
        };
        (window.request_layout(style, children, cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(background) = &mut self.background {
            window.prepaint_subtree_effect(|window| {
                background.prepaint(window, cx);
            });
        }
        window.prepaint_subtree_effect(|window| {
            self.foreground.prepaint(window, cx);
        });
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let capture = bounds.intersect(&window.content_mask().bounds);
        if capture.is_empty() {
            return;
        }
        if let Some(backdrop) = self.backdrop {
            let pass = crate::scene::effects::backdrop::pass(
                backdrop,
                bounds.origin,
                capture,
                window.raster_scale_factor(),
            );
            window.with_subtree_effect_chain(capture, &[pass], 1., |window| {
                self.foreground.paint(window, cx)
            });
            return;
        }
        if self.background.is_none() || !window.supports_subtree_effects() {
            if let Some(background) = &mut self.background {
                background.paint(window, cx);
            }
            window.with_subtree_effect_chain(capture, &[], self.state.opacity, |window| {
                self.foreground.paint(window, cx)
            });
            return;
        }
        window.with_subtree_pair(
            capture,
            shader(),
            EffectUniforms::default().with_slot(
                0,
                [self.state.blend as u32 as f32, self.state.opacity, 0., 0.],
            ),
            0.,
            1.,
            |input, window| match input {
                SubtreeInput::First => self.background.as_mut().unwrap().paint(window, cx),
                SubtreeInput::Second => self.foreground.paint(window, cx),
            },
        );
    }
}
