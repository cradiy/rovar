use super::*;
use rovar_core::{
    canvas::{Item, Renderer, Scene},
    effects::backdrop::Filter,
    layer::LayerState,
    mask::Outline,
    presentation::scroll::Node,
};

type Asset = std::sync::Arc<crate::asset::FileAsset>;
type Binding = crate::scene::text::TextBinding;

struct CanvasRenderer<'a, 'cx> {
    workspace: &'a Workspace,
    cx: &'a mut Context<'cx, Workspace>,
}

impl Renderer<Asset, Binding> for CanvasRenderer<'_, '_> {
    type Element = AnyElement;

    fn editing(&self, binding: &Binding) -> bool {
        binding.read(self.cx).editing
    }

    fn draw(
        &mut self,
        id: usize,
        item: Item<'_, Asset, Binding>,
        scroll: Option<&Node>,
    ) -> Option<AnyElement> {
        let workspace = self.workspace;
        let element = match item {
            Item::Board(board) => workspace.board_element(board, self.cx).into_any_element(),
            Item::Text(text) => workspace.text_element(text, self.cx).into_any_element(),
            Item::Group(bounds) => workspace.group_element(id, bounds, self.cx)?,
            Item::Shape {
                shape,
                contours,
                paint,
                source,
            } => workspace
                .shape_render(shape, contours, paint, source, self.cx)
                .into_any_element(),
        };
        Some(workspace.playback_scrolled_element(scroll, element))
    }

    fn mask(
        &mut self,
        id: usize,
        view: Viewport,
        children: Vec<AnyElement>,
        outline: Rc<Outline>,
    ) -> AnyElement {
        Workspace::mask_element(id, view, children, outline)
    }

    fn composite(
        &mut self,
        background: Vec<AnyElement>,
        foreground: Vec<AnyElement>,
        state: LayerState,
        backdrop: Option<Filter>,
    ) -> AnyElement {
        crate::editor::blend::paint::composite(background, foreground, state, backdrop)
    }
}

impl Workspace {
    #[cfg(test)]
    pub(in crate::editor) fn content_elements(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        self.content_elements_in_frame(
            window,
            cx,
            self.presentation.playback.as_ref().map(|p| p.current),
        )
    }

    pub(in crate::editor) fn content_elements_in_frame(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
        frame: Option<usize>,
    ) -> Vec<AnyElement> {
        self.content_elements_indexed(window, cx, frame, self.scene_index())
    }

    pub(in crate::editor) fn content_elements_indexed(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
        frame: Option<usize>,
        index: Rc<rovar_core::scene_index::Index>,
    ) -> Vec<AnyElement> {
        // Use this frame's window size: canvas bounds still describe the previous
        // layout when the window is resized. The larger viewport is conservative.
        let viewport_size = window.viewport_size();
        let viewport = self
            .view
            .visible_rect(viewport_size.width.into(), viewport_size.height.into());
        let drafts = self
            .draft
            .as_ref()
            .map(|draft| &draft.shape)
            .into_iter()
            .chain(self.bezier_draft.as_ref().map(|draft| &draft.shape));
        self.model.render_canvas(
            Scene {
                index: &index,
                root: frame,
                viewport,
                scroll: &self.presentation.scroll,
            },
            drafts,
            &mut CanvasRenderer {
                workspace: self,
                cx,
            },
        )
    }
}
