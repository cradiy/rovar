use super::{Canvas, PaintContext, Result, Rgba, alpha, origin, point, px, typography};
use crate::document::Tab;
use rovar_core::geometry::{around, center};

pub(super) fn paint(
    cx: &mut PaintContext<'_>,
    tab: &Tab,
    editor: &Canvas,
    accent: Rgba,
) -> Result<()> {
    let Some(id) = editor.layout_target() else {
        return Ok(());
    };
    let parent = || editor.layer_parent(editor.grid_item_target()?);
    let Some((id, grid)) = tab.grid(id).map(|g| (id, g)).or_else(|| {
        let id = parent()?;
        Some((id, tab.grid(id)?))
    }) else {
        return Ok(());
    };
    if editor
        .layer_info(id)
        .is_none_or(|(layer, parent)| editor.effective_layer(layer, parent).hidden)
    {
        return Ok(());
    }
    let rect = editor.world_rect(id).unwrap_or(grid.bounds);
    let rotation = editor.object_rotation(id);
    let view = editor.view;
    for (vertical, tracks, other, limit, cross) in [
        (true, &grid.columns, &grid.rows, rect.width, rect.height),
        (false, &grid.rows, &grid.columns, rect.height, rect.width),
    ] {
        let screen = |pos, offset| {
            let delta = if vertical {
                point(pos, offset)
            } else {
                point(offset, pos)
            };
            view.project(around(rect.origin() + delta, center(rect), rotation))
        };
        let lo = other.first().map_or(0., |t| t[0]).clamp(0., cross);
        let hi = other.last().map_or(cross, |t| t[1]).clamp(lo, cross);
        let mut last = None;
        for (index, &[start, end]) in tracks.iter().enumerate() {
            for pos in [start, end] {
                if !(0. ..=limit).contains(&pos) || last == Some(pos) {
                    continue;
                }
                last = Some(pos);
                cx.stroke_polyline(
                    [origin(screen(pos, lo)), origin(screen(pos, hi))],
                    px(1.),
                    alpha(accent, 102),
                )?;
            }
            if (end - start) * view.zoom >= 28. && start < limit {
                let label = (index + 1).to_string();
                let width = 6.5 * label.len() as f32;
                let shift = if vertical {
                    point(width * 0.5, 15.)
                } else {
                    point(width + 5., 8.)
                };
                let at = screen((start + end.min(limit)) / 2., lo) - shift;
                typography::Label::new(at, width + 4., 1.).paint(cx, &label, accent)?;
            }
        }
    }
    Ok(())
}
