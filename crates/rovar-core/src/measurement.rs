use crate::geometry::Rect;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dimension {
    pub axis: usize,
    pub start: f32,
    pub end: f32,
    pub cross: f32,
}

pub fn interval(rect: Rect, axis: usize) -> (f32, f32) {
    if axis == 0 {
        (rect.x, rect.x + rect.width)
    } else {
        (rect.y, rect.y + rect.height)
    }
}

pub fn distances(source: Rect, target: Rect) -> Vec<Dimension> {
    let mut result = Vec::new();
    for axis in 0..2 {
        let (a, b) = interval(source, axis);
        let (c, d) = interval(target, axis);
        let (lo, hi) = interval(source, 1 - axis);
        let (other_lo, other_hi) = interval(target, 1 - axis);
        let cross = if lo.max(other_lo) <= hi.min(other_hi) {
            (lo.max(other_lo) + hi.min(other_hi)) / 2.
        } else {
            (lo + hi) / 2.
        };
        let spans = if b <= c {
            vec![(b, c)]
        } else if d <= a {
            vec![(d, a)]
        } else if (a >= c && b <= d) || (c >= a && d <= b) {
            vec![(a.min(c), a.max(c)), (b.min(d), b.max(d))]
        } else if (a - c).abs() <= (b - d).abs() {
            vec![(a.min(c), a.max(c))]
        } else {
            vec![(b.min(d), b.max(d))]
        };
        for (start, end) in spans {
            if end - start > 0.001 {
                result.push(Dimension {
                    axis,
                    start,
                    end,
                    cross,
                });
            }
        }
    }
    result
}
