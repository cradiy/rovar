use super::frames::Board;
use crate::document::{Asset, Canvas};
use rovar_core::{geometry::Rect, shape::Artboard};

pub(super) fn visible(editor: &Canvas) -> impl Iterator<Item = &Artboard<Asset>> {
    editor.boards.iter().filter(|board| !board.layer.hidden)
}

/// The phone reader can inspect any page. Only a visible artboard is playable.
#[derive(Clone, PartialEq)]
pub(super) struct Preview {
    page: String,
    page_name: String,
    pub board: Option<(usize, String)>,
    pub position: usize,
    pub count: usize,
    pub bounds: Option<Rect>,
}

impl Preview {
    pub fn new(editor: &Canvas, index: usize) -> Self {
        let count = visible(editor).count();
        let position = index.min(count.saturating_sub(1));
        let board = visible(editor).nth(position);
        let bounds = match board {
            Some(b) => editor.world_rect(b.id),
            None => editor.content_bounds(false),
        };
        Self {
            page: editor.pages.active.clone(),
            page_name: editor.pages.current().page.name.clone(),
            board: board.map(|b| (b.id, b.name.clone())),
            position,
            count,
            bounds,
        }
    }

    pub fn title(&self) -> &str {
        self.board
            .as_ref()
            .map_or(&self.page_name, |(_, name)| name)
    }

    pub fn playback(&self) -> Option<Board> {
        self.board.as_ref().map(|(id, name)| Board {
            page: self.page.clone(),
            page_name: self.page_name.clone(),
            id: *id,
            name: name.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rovar_core::{
        document::{Document, Page},
        shape::{Shape, ShapeKind},
    };

    #[test]
    fn boardless_pages_fit_visible_artwork_without_enabling_playback() {
        let (_, mut editor) = Canvas::open_document(Document::single(Page::empty("Study".into())));
        let empty = Preview::new(&editor, 0);
        assert!(empty.bounds.is_none());
        assert!(empty.playback().is_none());
        let rect = Rect {
            x: -265.,
            y: 100.,
            width: 90.,
            height: 74.,
        };
        editor.add_shape(Shape::named(
            uuid::Uuid::new_v4(),
            "Circle".into(),
            0,
            None,
            ShapeKind::Ellipse,
            rect,
        ));
        let frame = Rect { x: 70., ..rect };
        editor.add_artboard(frame, "Draft".into());
        editor.boards[0].layer.hidden = true;
        let preview = Preview::new(&editor, 12);
        assert_eq!(preview.title(), "Study");
        assert_eq!(preview.count, 0);
        assert_eq!(preview.bounds, Some(rect));
        assert!(preview.playback().is_none());
        editor.boards[0].layer.hidden = false;
        let preview = Preview::new(&editor, 12);
        assert_eq!(preview.position, 0);
        assert_eq!(preview.count, 1);
        assert_eq!(preview.bounds, Some(frame));
        assert_eq!(preview.title(), "Draft");
        assert_eq!(preview.playback().unwrap().id, editor.boards[0].id);
    }
}
