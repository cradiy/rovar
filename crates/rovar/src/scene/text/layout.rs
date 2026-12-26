use super::*;
use crate::scene::artboard::FillMode;
use crate::scene::paint::PaintBackground;
use std::{rc::Rc, sync::Arc};
use unicode_segmentation::UnicodeSegmentation;

pub(crate) use rovar_core::text::layout::TextFragment;
use rovar_core::text::layout::{self as text_layout, Layout};

struct GpuiLine(ShapedLine);

impl text_layout::ShapedLine for GpuiLine {
    fn text(&self) -> &str {
        &self.0.text
    }
    fn width(&self) -> f32 {
        self.0.width().into()
    }
    fn ascent(&self) -> f32 {
        self.0.ascent.into()
    }
    fn descent(&self) -> f32 {
        self.0.descent.into()
    }
    fn glyphs(&self) -> impl Iterator<Item = (usize, f32)> {
        self.0
            .runs
            .iter()
            .flat_map(|r| &r.glyphs)
            .map(|g| (g.index, g.position.x.into()))
    }
}

#[derive(Clone)]
pub(super) struct TextLayout {
    lines: Rc<Layout<GpuiLine>>,
    pub bounds: Bounds<Pixels>,
}

fn shape(
    text: &str,
    style: &TextStyle,
    zoom: f32,
    text_system: &gpui::WindowTextSystem,
) -> ShapedLine {
    let mut font = gpui::font(crate::platform::font_family(&style.family.clone().into()));
    font.weight = FontWeight(style.weight);
    if style.italic {
        font.style = FontStyle::Italic;
    }
    if style.spacing != 0. {
        font.features = FontFeatures(Arc::new(vec![("liga".into(), 0), ("clig".into(), 0)]));
    }
    let run = TextRun {
        len: text.len(),
        font,
        color: if style.fill_mode == FillMode::Linear {
            gpui::white()
        } else {
            crate::scene::paint::color(style.color).into()
        },
        background_color: None,
        underline: style.underline.then_some(UnderlineStyle {
            thickness: px(style.size / 16. * zoom),
            ..Default::default()
        }),
        strikethrough: style.strikethrough.then_some(StrikethroughStyle {
            thickness: px(style.size / 16. * zoom),
            ..Default::default()
        }),
    };
    let mut line =
        text_system.shape_line(text.to_owned().into(), px(style.size * zoom), &[run], None);
    if style.spacing != 0. && !text.is_empty() {
        let boundaries: Vec<_> = text.grapheme_indices(true).map(|(i, _)| i).collect();
        let spacing = px(style.spacing * zoom);
        let mut runs = line.runs.clone();
        for run in &mut runs {
            for glyph in &mut run.glyphs {
                let index = boundaries
                    .partition_point(|i| *i <= glyph.index)
                    .saturating_sub(1);
                glyph.position.x += spacing * index as f32;
            }
        }
        *line = Arc::new(LineLayout {
            font_size: line.font_size,
            width: line.width() + spacing * boundaries.len().saturating_sub(1) as f32,
            ascent: line.ascent,
            descent: line.descent,
            runs,
            len: line.len(),
        });
    }
    line
}

fn layout(
    content: &str,
    styles: &StyledText,
    zoom: f32,
    width: f32,
    system: &gpui::WindowTextSystem,
) -> Layout<GpuiLine> {
    Layout::new(content, styles, zoom, width, |text, style, zoom| {
        GpuiLine(shape(text, style, zoom, system))
    })
}

impl TextLayout {
    #[cfg(test)]
    pub fn shares_rows(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.lines, &other.lines)
    }

    pub fn new(
        content: &str,
        styles: &StyledText,
        zoom: f32,
        bounds: Bounds<Pixels>,
        window: &Window,
    ) -> Self {
        Self {
            lines: Rc::new(layout(
                content,
                styles,
                zoom,
                bounds.size.width.into(),
                window.text_system(),
            )),
            bounds,
        }
    }
    fn screen_bounds(&self, rect: Rect) -> Bounds<Pixels> {
        Bounds::new(
            self.bounds.origin + point(px(rect.x), px(rect.y)),
            size(px(rect.width), px(rect.height)),
        )
    }
    pub fn caret_bounds(&self, index: usize) -> Bounds<Pixels> {
        self.screen_bounds(self.lines.caret_bounds(index))
    }
    fn painted_caret_bounds(&self, index: usize) -> Bounds<Pixels> {
        let mut caret = self.caret_bounds(index);
        // Keep the caret clear of the selection border without moving glyphs or
        // changing the logical positions used for navigation and IME placement.
        caret.size.width = px(2.).min(self.bounds.size.width);
        let inset = px(2.).min((self.bounds.size.width - caret.size.width) / 2.);
        caret.origin.x = caret.origin.x.clamp(
            self.bounds.left() + inset,
            self.bounds.right() - inset - caret.size.width,
        );
        caret
    }
    pub fn index(&self, position: Point<Pixels>) -> usize {
        let position = position - self.bounds.origin;
        self.lines.index(rovar_core::geometry::point(
            position.x.into(),
            position.y.into(),
        ))
    }
    pub fn navigate(&self, index: usize, key: &str) -> usize {
        use text_layout::Navigation;
        let direction = match key {
            "home" => Navigation::LineStart,
            "end" => Navigation::LineEnd,
            "up" => Navigation::Up,
            "down" => Navigation::Down,
            _ => return index,
        };
        self.lines.navigate(index, direction)
    }
    pub fn paint_selection(&self, selection: Range<usize>, window: &mut Window) {
        for mut rect in self
            .lines
            .range_bounds(selection, self.bounds.size.height.into())
        {
            rect.width = rect.width.max(2.);
            window.paint_quad(fill(
                self.screen_bounds(rect),
                crate::ui::theme::Color::Selection.color(),
            ));
        }
    }

    pub fn paint_artwork(&self, window: &mut Window, cx: &mut App) {
        for row in self.lines.visible_rows(self.bounds.size.height.into()) {
            for fragment in &row.fragments {
                if let Some(color) = fragment.style.background {
                    window.paint_quad(fill(
                        self.screen_bounds(fragment.bounds()),
                        crate::scene::paint::color(color),
                    ));
                }
            }
        }
        // Rows are ordered vertically; clipped overflow needs no paint traversal.
        for row in self.lines.visible_rows(self.bounds.size.height.into()) {
            for fragment in &row.fragments {
                let mut paint = |window: &mut Window| {
                    fragment.line.0.paint(
                        self.bounds.origin + point(px(fragment.origin.x), px(fragment.origin.y)),
                        fragment.line.0.ascent + fragment.line.0.descent,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    )
                };
                let result = if let Some(bounds) = fragment.gradient_bounds {
                    window.with_masked_fill(
                        self.screen_bounds(bounds),
                        fragment.style.gradient.background(),
                        paint,
                    )
                } else {
                    paint(window)
                };
                if let Err(error) = result {
                    log::warn!("Could not render text: {error}");
                }
            }
        }
    }

    pub fn paint_editing(
        &self,
        selection: Range<usize>,
        cursor: usize,
        marked: Option<Range<usize>>,
        focused: bool,
        window: &mut Window,
    ) {
        if let Some(marked) = marked {
            for mut rect in self
                .lines
                .range_bounds(marked, self.bounds.size.height.into())
            {
                rect.y += rect.height - 2.;
                rect.height = 1.;
                window.paint_quad(fill(self.screen_bounds(rect), crate::ui::ACCENT.color()));
            }
        }
        if focused && selection.is_empty() {
            window.paint_quad(fill(
                self.painted_caret_bounds(cursor),
                crate::ui::ACCENT.color(),
            ));
        }
    }
}

pub(crate) fn export_fragments(
    content: &str,
    styles: &StyledText,
    rect: Rect,
    text_system: &gpui::WindowTextSystem,
) -> Vec<TextFragment> {
    layout(content, styles, 1., rect.width, text_system).export_fragments(rect.height)
}

pub(crate) fn measure_content(
    content: &str,
    styles: &StyledText,
    width: f32,
    system: &gpui::WindowTextSystem,
) -> [f32; 2] {
    layout(content, styles, 1., width.max(1.), system).measure()
}

#[cfg(test)]
mod tests {
    use super::TextLayout;
    use crate::scene::text::{StyleChange, StyledText, VerticalAlign};
    use gpui::{Bounds, Empty, TestAppContext, point, px, size};

    #[gpui::test]
    fn gradient_spans_use_text_extents_across_typography_splits_and_export(
        cx: &mut TestAppContext,
    ) {
        use crate::scene::artboard::{FillMode, LinearGradient, Rect};
        let window = cx.open_window(size(px(600.), px(300.)), |_, _| Empty);
        window
            .update(cx, |_, window, _| {
                let content = "Prefix COLORED suffix";
                let range = 7..14;
                let mut styles = StyledText::default();
                styles.replace(0..0, content.len());
                let mut gradient = LinearGradient::default();
                gradient.add_stop_at(0.33).unwrap();
                gradient.add_stop_at(0.66).unwrap();
                styles.apply(
                    range.clone(),
                    &StyleChange::FillMode(FillMode::Linear),
                    false,
                );
                styles.apply(range.clone(), &StyleChange::Gradient(gradient), false);
                styles.apply(7..10, &StyleChange::Weight(700.), false);
                for align in [
                    rovar_core::text::TextAlign::Left,
                    rovar_core::text::TextAlign::Center,
                    rovar_core::text::TextAlign::Right,
                ] {
                    styles.apply(0..content.len(), &StyleChange::Align(align), true);
                    for zoom in [0.5, 2.] {
                        let bounds = Bounds::new(
                            point(px(40.), px(30.)),
                            size(px(1000. * zoom), px(200. * zoom)),
                        );
                        let layout = TextLayout::new(content, &styles, zoom, bounds, window);
                        let fragments: Vec<_> = layout
                            .lines
                            .rows
                            .iter()
                            .flat_map(|row| &row.fragments)
                            .filter(|f| f.style.fill_mode == FillMode::Linear)
                            .collect();
                        assert_eq!(fragments.len(), 2);
                        let paint = fragments[0].gradient_bounds.unwrap();
                        assert_eq!(fragments[1].gradient_bounds, Some(paint));
                        let left = layout.caret_bounds(range.start).left() - bounds.left();
                        let right = layout.caret_bounds(range.end).left() - bounds.left();
                        assert!((f32::from(px(paint.x) - left)).abs() < 0.001);
                        assert!((f32::from(px(paint.x + paint.width) - right)).abs() < 0.001);
                        assert!(px(paint.width) < bounds.size.width / 2.);
                        let exported = super::export_fragments(
                            content,
                            &styles,
                            Rect {
                                x: 0.,
                                y: 0.,
                                width: 1000.,
                                height: 200.,
                            },
                            window.text_system(),
                        );
                        let gradient: Vec<_> =
                            exported.iter().filter_map(|f| f.gradient_bounds).collect();
                        assert_eq!(gradient.len(), 2);
                        assert_eq!(gradient[0], gradient[1]);
                        assert!((gradient[0].x - paint.x / zoom).abs() < 0.001);
                        assert!((gradient[0].width - paint.width / zoom).abs() < 0.001);
                    }
                }
                styles.apply(
                    0..content.len(),
                    &StyleChange::Align(rovar_core::text::TextAlign::Left),
                    true,
                );
                let bounds = Bounds::new(point(px(0.), px(0.)), size(px(55.), px(200.)));
                let wrapped = TextLayout::new(content, &styles, 1., bounds, window);
                let paints: Vec<_> = wrapped
                    .lines
                    .rows
                    .iter()
                    .flat_map(|row| &row.fragments)
                    .filter_map(|f| f.gradient_bounds)
                    .collect();
                assert!(paints.len() > 2);
                assert!(paints.iter().all(|paint| *paint == paints[0]));
                let clipped = TextLayout::new(
                    content,
                    &styles,
                    1.,
                    Bounds::new(bounds.origin, size(bounds.size.width, px(5.))),
                    window,
                );
                let clipped: Vec<_> = clipped
                    .lines
                    .rows
                    .iter()
                    .flat_map(|row| &row.fragments)
                    .filter_map(|f| f.gradient_bounds)
                    .collect();
                assert_eq!(clipped, paints);
            })
            .unwrap();
    }

    #[gpui::test]
    fn caret_stays_inside_selection_edges_without_changing_text_layout(cx: &mut TestAppContext) {
        let window = cx.open_window(size(px(500.), px(400.)), |_, _| Empty);
        window
            .update(cx, |_, window, _| {
                for zoom in [0.25, 1., 4.] {
                    for content in ["", "你好\n\na", "你好你好你好你好"] {
                        let mut styles = StyledText::default();
                        styles.replace(0..0, content.len());
                        for alignment in [
                            rovar_core::text::TextAlign::Left,
                            rovar_core::text::TextAlign::Right,
                        ] {
                            styles.apply(0..content.len(), &StyleChange::Align(alignment), true);
                            let bounds = Bounds::new(
                                point(px(40.5), px(30.25)),
                                size(px(80. * zoom), px(400. * zoom)),
                            );
                            let layout = TextLayout::new(content, &styles, zoom, bounds, window);
                            for row in layout.lines.rows.iter() {
                                for index in [row.range.start, row.range.end] {
                                    let logical = layout.caret_bounds(index);
                                    let painted = layout.painted_caret_bounds(index);
                                    assert!(painted.left() > bounds.left() + px(1.));
                                    assert!(painted.right() < bounds.right() - px(1.));
                                    assert_eq!(painted.size.width, px(2.));
                                    assert_eq!(painted.top(), logical.top());
                                    assert_eq!(painted.size.height, logical.size.height);
                                }
                            }
                            let first = layout.caret_bounds(0);
                            if alignment == rovar_core::text::TextAlign::Left {
                                assert_eq!(first.left(), bounds.left());
                            }
                            assert_eq!(layout.index(first.origin), 0);
                        }
                    }
                }
                // A very narrow box still clips the caret to its own width.
                let bounds = Bounds::new(point(px(40.), px(30.)), size(px(1.), px(100.)));
                let layout = TextLayout::new("", &StyledText::default(), 1., bounds, window);
                let caret = layout.painted_caret_bounds(0);
                assert_eq!(caret.left(), bounds.left());
                assert_eq!(caret.right(), bounds.right());
            })
            .unwrap();
    }

    #[gpui::test]
    fn mixed_size_vertical_alignment_preserves_wrapping_hit_testing_and_zoom(
        cx: &mut TestAppContext,
    ) {
        let window = cx.open_window(size(px(500.), px(400.)), |_, _| Empty);
        window
            .update(cx, |_, window, _| {
                use rovar_core::text::layout::ShapedLine as _;
                let content = "AB\nCD";
                let mut styles = StyledText::default();
                styles.replace(0..0, content.len());
                styles.apply(0..1, &StyleChange::Size(72.), false);
                let bounds = Bounds::new(point(px(20.), px(30.)), size(px(400.), px(200.)));
                let baseline = TextLayout::new(content, &styles, 1., bounds, window);
                let first = &baseline.lines.rows[0].fragments;
                assert_eq!(first.len(), 2);
                assert!(
                    (first[0].origin.y + first[0].line.ascent()
                        - first[1].origin.y
                        - first[1].line.ascent())
                    .abs()
                        < 0.001
                );
                let narrow_bounds = Bounds::new(bounds.origin, size(px(1.), bounds.size.height));
                let baseline_wrapped = TextLayout::new(content, &styles, 1., narrow_bounds, window);
                for alignment in [
                    VerticalAlign::Top,
                    VerticalAlign::Center,
                    VerticalAlign::Bottom,
                ] {
                    styles.apply(1..2, &StyleChange::VerticalAlign(alignment), false);
                    let layout = TextLayout::new(content, &styles, 1., bounds, window);
                    let large = &layout.lines.rows[0].fragments[0];
                    let small = &layout.lines.rows[0].fragments[1];
                    let fraction = match alignment {
                        VerticalAlign::Top => 0.,
                        VerticalAlign::Center => 0.5,
                        _ => 1.,
                    };
                    let large_edge = large.origin.y
                        + (large.line.ascent() + large.line.descent().abs()) * fraction;
                    let small_edge = small.origin.y
                        + (small.line.ascent() + small.line.descent().abs()) * fraction;
                    assert!((large_edge - small_edge).abs() < 0.001);
                    assert_eq!(large.origin, first[0].origin);
                    assert_eq!(
                        layout.lines.rows[1].fragments[0].origin,
                        baseline.lines.rows[1].fragments[0].origin
                    );
                    for index in [0, 1, 2, 3, 4, 5] {
                        assert_eq!(layout.caret_bounds(index), baseline.caret_bounds(index));
                        assert_eq!(layout.index(layout.caret_bounds(index).origin), index);
                    }
                    let half = TextLayout::new(
                        content,
                        &styles,
                        0.5,
                        Bounds::new(
                            bounds.origin,
                            size(bounds.size.width * 0.5, bounds.size.height * 0.5),
                        ),
                        window,
                    );
                    assert!(
                        (half.lines.rows[0].fragments[1].origin.y * 2. - small.origin.y).abs()
                            < 0.001
                    );
                    // Each soft-wrapped row computes its own alignment band.
                    let wrapped = TextLayout::new(
                        content,
                        &styles,
                        1.,
                        Bounds::new(bounds.origin, size(px(1.), bounds.size.height)),
                        window,
                    );
                    assert_eq!(wrapped.lines.rows.len(), 4);
                    assert_eq!(wrapped.lines.rows[1].range, 1..2);
                    assert_eq!(
                        wrapped.lines.rows[1].fragments[0].origin,
                        baseline_wrapped.lines.rows[1].fragments[0].origin
                    );
                }
            })
            .unwrap();
    }
}
