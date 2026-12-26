use super::*;
use gpui::{App, ContentMask, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId};
use rovar_core::presentation::scroll::Bar;

impl Workspace {
    pub(in crate::editor) fn playback_scrolled_element(
        &self,
        id: usize,
        element: gpui::AnyElement,
    ) -> gpui::AnyElement {
        let Some(node) = self
            .presentation
            .scroll
            .nodes
            .get(&id)
            .filter(|_| self.presentation.scroll.active)
        else {
            return element;
        };
        if node.offset == Default::default() && node.clip.is_none() {
            return element;
        }
        let view = self.view;
        Surface {
            child: div().absolute().inset_0().child(element).into_any_element(),
            offset: ui(node.offset).map(|v| px(-v * view.zoom)),
            clip: node.clip.map(|clip| {
                Bounds::new(
                    view.screen(ui(clip.origin())).map(px),
                    gpui::size(clip.width, clip.height).map(|v| px(v * view.zoom)),
                )
            }),
        }
        .into_any_element()
    }

    pub(in crate::editor::presentation) fn playback_scrollbar(
        &self,
        world: Point<f32>,
    ) -> Option<Bar> {
        let p = self.presentation.playback.as_ref()?;
        let root = p.overlay.map_or(p.current, |o| o.target);
        self.presentation
            .scroll
            .bar_at(root, self.playback_coordinates().0.zoom, local(world))
    }

    pub(in crate::editor::presentation) fn playback_scrollbars(
        &self,
        root: usize,
    ) -> Vec<gpui::AnyElement> {
        if !self.presentation.scroll.active {
            return Vec::new();
        }
        self.presentation
            .scroll
            .bars(root, self.view.zoom)
            .into_iter()
            .map(|bar| {
                let node = &self.presentation.scroll.nodes[&bar.container];
                let origin = self.view.screen(ui(bar.bounds.origin()));
                let track_origin = self.view.screen(ui(bar.track.origin()));
                let track = div()
                    .absolute()
                    .left(px(track_origin.x))
                    .top(px(track_origin.y))
                    .w(px(bar.track.width * self.view.zoom))
                    .h(px(bar.track.height * self.view.zoom))
                    .rounded_full()
                    .bg(gpui::rgba(0x8c939e1c));
                let element = div()
                    .debug_selector(move || {
                        format!(
                            "playback-scrollbar-{}-{}",
                            bar.container,
                            if bar.vertical {
                                "vertical"
                            } else {
                                "horizontal"
                            }
                        )
                    })
                    .absolute()
                    .left(px(origin.x))
                    .top(px(origin.y))
                    .w(px(bar.bounds.width * self.view.zoom))
                    .h(px(bar.bounds.height * self.view.zoom))
                    .rounded_full()
                    .bg(gpui::rgba(0x8c939eaa))
                    .into_any_element();
                Surface {
                    child: div()
                        .absolute()
                        .inset_0()
                        .child(track)
                        .child(element)
                        .into_any_element(),
                    offset: point(px(0.), px(0.)),
                    clip: node.clip.map(|clip| {
                        Bounds::new(
                            self.view.screen(ui(clip.origin())).map(px),
                            gpui::size(clip.width, clip.height).map(|v| px(v * self.view.zoom)),
                        )
                    }),
                }
                .into_any_element()
            })
            .collect()
    }
}

struct Surface {
    child: gpui::AnyElement,
    offset: Point<Pixels>,
    clip: Option<Bounds<Pixels>>,
}

impl IntoElement for Surface {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for Surface {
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
        (self.child.request_layout(window, cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let mask = self.clip.map(|clip| ContentMask {
            bounds: Bounds::new(bounds.origin + clip.origin, clip.size),
        });
        window.with_content_mask(mask, |window| {
            window.with_element_offset(self.offset, |window| self.child.prepaint(window, cx))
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
        let mask = self.clip.map(|clip| ContentMask {
            bounds: Bounds::new(bounds.origin + clip.origin, clip.size),
        });
        window.with_content_mask(mask, |window| self.child.paint(window, cx));
    }
}
