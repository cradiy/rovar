use super::*;

#[derive(Clone, Copy)]
pub struct Bar {
    pub container: usize,
    pub vertical: bool,
    pub bounds: Rect,
    pub track: Rect,
    hit_bounds: Rect,
    pub scale: f32,
}

impl State {
    pub fn bars(&self, root: usize, zoom: f32) -> Vec<Bar> {
        let padding = 10. / zoom;
        let thickness = 6. / zoom;
        let mut bars = Vec::new();
        let order = self
            .index
            .as_ref()
            .map(|index| index.order.as_slice())
            .unwrap_or_default();
        for &id in order {
            let Some(node) = self.nodes.get(&id) else {
                continue;
            };
            if id != root && !node.ancestors.contains(&root) {
                continue;
            }
            let Some(range) = node.range else {
                continue;
            };
            let viewport = node.displayed();
            for vertical in [false, true] {
                let (min, max, offset, size) = if vertical {
                    (
                        range.min.y,
                        range.max.y,
                        self.offsets[&id].y,
                        viewport.height,
                    )
                } else {
                    (
                        range.min.x,
                        range.max.x,
                        self.offsets[&id].x,
                        viewport.width,
                    )
                };
                if max <= min || size <= padding * 4. {
                    continue;
                }
                let other_axis = if vertical {
                    range.max.x > range.min.x
                } else {
                    range.max.y > range.min.y
                };
                let track = size
                    - padding * 2.
                    - if other_axis {
                        thickness + padding / 2.
                    } else {
                        0.
                    };
                let length = (track * size / (size + max - min))
                    .max(32. / zoom)
                    .min(track * 0.85);
                let scale = (max - min) / (track - length);
                let position = padding + (offset - min) / scale;
                let rect = if vertical {
                    Rect {
                        x: viewport.x + (viewport.width - padding - thickness),
                        y: viewport.y + position,
                        width: thickness,
                        height: length,
                    }
                } else {
                    Rect {
                        x: viewport.x + position,
                        y: viewport.y + (viewport.height - padding - thickness),
                        width: length,
                        height: thickness,
                    }
                };
                if node
                    .clip
                    .is_some_and(|clip| clip.intersect(rect).is_empty())
                {
                    continue;
                }
                bars.push(Bar {
                    container: id,
                    vertical,
                    bounds: rect,
                    track: if vertical {
                        Rect {
                            y: viewport.y + padding,
                            height: track,
                            ..rect
                        }
                    } else {
                        Rect {
                            x: viewport.x + padding,
                            width: track,
                            ..rect
                        }
                    },
                    hit_bounds: if vertical {
                        Rect {
                            x: rect.x - 4. / zoom,
                            width: 14. / zoom,
                            ..rect
                        }
                    } else {
                        Rect {
                            y: rect.y - 4. / zoom,
                            height: 14. / zoom,
                            ..rect
                        }
                    },
                    scale,
                });
            }
        }
        bars
    }

    pub fn bar_at(&self, root: usize, zoom: f32, world: Point) -> Option<Bar> {
        self.bars(root, zoom).into_iter().rev().find(|bar| {
            let clip = self.nodes[&bar.container].clip;
            clip.is_none_or(|clip| clip.contains(world)) && bar.hit_bounds.contains(world)
        })
    }
}
