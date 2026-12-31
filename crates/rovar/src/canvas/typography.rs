use super::render::{
    color::{ink, rgba},
    origin, project, size,
};
use crate::{app::App, ui};
use anyhow::Result;
use rovar_core::{
    document::Text,
    geometry::{Point, Rect, around, center, point},
    text::{self, SYSTEM_FONT, StyledText, TextFormat, TextStyle},
    viewport::Viewport,
};
#[cfg(not(target_family = "wasm"))]
use solor::text::StyledParagraph;
use solor::{
    Context, Div, PaintContext, Rgba, Signal, Styled, TextShaper, div,
    keyboard::{Key, KeyEvent, Modifier::Secondary},
    layout::Query,
    px,
    semantics::Role,
    style::{FontStyle, TextAlign, TextAttributes, Transform, Typography},
    text::{
        FontFamily, FontRun, InkRun, Paragraph, TextInputState, TextRuns, TextSelection,
        VerticalAlign,
    },
};
#[cfg(target_family = "wasm")]
mod browser;
#[cfg(target_family = "wasm")]
use browser::StyledParagraph;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};
use uuid::Uuid;

mod editing;
mod rotation;

#[cfg(not(target_family = "wasm"))]
pub async fn font_families() -> std::io::Result<Vec<String>> {
    solor_io::run_blocking(|| {
        let mut names: Vec<_> = solor::Fonts::system()
            .families()
            .into_iter()
            .filter(|name| !name.trim().is_empty())
            .map(str::to_owned)
            .collect();
        names.sort_by_cached_key(|name| name.to_lowercase());
        names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        names
    })
    .await
}

#[cfg(target_family = "wasm")]
pub fn browser_families() -> impl Iterator<Item = String> {
    browser::FAMILIES.iter().map(|(name, _)| (*name).into())
}

#[cfg(target_family = "wasm")]
pub async fn font_families() -> Result<Vec<String>> {
    let names = solor_platform::system_font_families().await?;
    Ok(browser_families()
        .chain(names.iter().map(ToString::to_string))
        .collect())
}

pub(crate) fn font_family(name: &str) -> FontFamily {
    if name == SYSTEM_FONT {
        return FontFamily::default();
    }
    #[cfg(target_os = "android")]
    if let Some(fallback) = android_fallback(name) {
        return fallback;
    }
    #[cfg(target_family = "wasm")]
    if let Some((_, family)) = browser::FAMILIES.iter().find(|(css, _)| *css == name) {
        return (*family).into();
    }
    FontFamily::from(name.to_owned())
}

// Documents authored on a desktop often name families absent from Android.
// Request the system face explicitly instead of letting an arbitrary decorative
// font supply the Latin glyphs. Keep the original family in the document.
#[cfg(target_os = "android")]
fn android_fallback(name: &str) -> Option<FontFamily> {
    use std::{collections::HashSet, sync::OnceLock};
    static FAMILIES: OnceLock<HashSet<String>> = OnceLock::new();
    let families = FAMILIES.get_or_init(|| {
        solor::Fonts::system()
            .families()
            .into_iter()
            .map(str::to_owned)
            .collect()
    });
    if families.contains(name) {
        return None;
    }
    let fallback = if name.ends_with(" Serif") || name == "serif" {
        "Noto Serif"
    } else if name.ends_with(" Mono") || name == "monospace" {
        "Droid Sans Mono"
    } else {
        return Some(FontFamily::default());
    };
    Some(if families.contains(fallback) {
        fallback.into()
    } else {
        FontFamily::default()
    })
}

fn slant(s: &TextStyle) -> FontStyle {
    if s.italic {
        FontStyle::Italic
    } else {
        FontStyle::Normal
    }
}

fn alignment(align: text::TextAlign) -> TextAlign {
    match align {
        text::TextAlign::Left => TextAlign::Left,
        text::TextAlign::Center => TextAlign::Center,
        text::TextAlign::Right => TextAlign::Right,
    }
}

fn rotation(angle: f32) -> Rc<[Transform]> {
    Rc::from([Transform::RotateDegrees(angle)])
}

pub(crate) fn attributes(s: &TextStyle, zoom: f32) -> Typography {
    Typography {
        size: px(s.size * zoom),
        line_height: px(s.size * s.line_height * zoom),
        letter_spacing: px(s.spacing * zoom),
        attributes: Some(Rc::new(TextAttributes {
            font_family: Some(font_family(&s.family)),
            font_style: Some(slant(s)),
            font_weight: Some(s.weight as u16),
            text_align: Some(alignment(s.align)),
            ..Default::default()
        })),
        ..Default::default()
    }
}
pub(crate) fn runs(styles: &StyledText, zoom: f32) -> TextRuns {
    let mut runs = TextRuns::default();
    for run in &styles.runs {
        if run.range.is_empty() {
            continue;
        }
        let s = &run.style;
        let color = InkRun {
            range: run.range.clone(),
            ink: ink(s.fill_mode, s.color, &s.gradient, 1.),
        };
        runs.fonts.push(FontRun {
            range: run.range.clone(),
            family: Some(font_family(&s.family)),
            style: Some(slant(s)),
            weight: Some(s.weight as u16),
            letter_spacing: Some(px(s.spacing * zoom)),
            metrics: Some(solor::text::TextStyle {
                size: px(s.size * zoom),
                line_height: px(s.size * s.line_height * zoom),
            }),
            vertical_align: match s.vertical_align {
                text::VerticalAlign::Top => VerticalAlign::Top,
                text::VerticalAlign::Bottom => VerticalAlign::Bottom,
                text::VerticalAlign::Baseline => VerticalAlign::Baseline,
                text::VerticalAlign::Center => VerticalAlign::Center,
            },
        });
        if let Some(bg) = s.background {
            runs.backgrounds.push(InkRun {
                range: run.range.clone(),
                ink: rgba(bg).into(),
            });
        }
        if s.underline {
            runs.underlines.push(color.clone());
        }
        if s.strikethrough {
            runs.strikethroughs.push(color.clone());
        }
        runs.foregrounds.push(color);
    }
    runs
}

pub fn measure(shaper: &TextShaper) -> impl FnMut(&Text, f32) -> [f32; 2] + '_ {
    move |text, width| {
        let fonts = runs(&text.styles, 1.).fonts;
        match shaper.measure_text_runs(
            text.content.clone(),
            &attributes(&text.styles.default, 1.),
            &fonts,
            Query::Exact(px(width.max(1.))),
        ) {
            Ok(metrics) => [
                metrics.size.width.get().max(1.),
                metrics.size.height.get().max(1.),
            ],
            Err(error) => {
                log::warn!("Could not measure text: {error:#}");
                [text.rect.width, text.rect.height]
            }
        }
    }
}

struct Entry {
    width: f32,
    styles: StyledText,
    layout: Rc<Paragraph>,
    zoom: f32,
    last_view_zoom: f32,
    paragraph: Rc<StyledParagraph>,
}

// Project from the document layout every time, preserving its line breaks
// and glyph advances even when a line fits exactly.
fn project_text(
    layout: &Rc<Paragraph>,
    styles: &StyledText,
    zoom: f32,
) -> Result<Rc<StyledParagraph>> {
    let mut projected = layout.clone();
    if zoom != 1. {
        let p = Rc::make_mut(&mut projected);
        p.style.size = p.style.size * zoom;
        p.style.line_height = p.style.line_height * zoom;
        p.content.width = p.content.width * zoom;
        p.content.height = p.content.height * zoom;
        p.baseline = p.baseline.map(|y| y * zoom);
        for line in &mut p.lines {
            line.width *= zoom;
            line.height *= zoom;
            line.baseline *= zoom;
            line.top *= zoom;
            // Shaping offsets are in em units and follow the font size.
            for glyph in std::sync::Arc::make_mut(&mut line.glyphs) {
                glyph.x *= zoom;
                glyph.y *= zoom;
                glyph.width *= zoom;
                glyph.font_size = glyph.font_size * zoom;
            }
        }
        #[cfg(target_family = "wasm")]
        if let Some(mask) = p.platform_raster.take() {
            p.platform_raster = Some(browser::scaled_mask(mask, zoom));
        }
    }
    let runs = runs(styles, zoom);
    #[cfg(not(target_family = "wasm"))]
    let paragraph = {
        let source = solor::text::StyledText::new(layout.text.clone(), runs)?;
        StyledParagraph::from_geometry(projected, &source)
            .ok_or_else(|| anyhow::anyhow!("Could not project text layout"))?
    };
    #[cfg(target_family = "wasm")]
    let paragraph = browser::StyledParagraph::from_geometry(projected, runs)?;
    Ok(Rc::new(paragraph))
}

#[derive(Default)]
pub struct Cache {
    entries: RefCell<HashMap<Uuid, Entry>>,
    rotated: rotation::Tiles,
}

impl Cache {
    pub fn paint(
        &self,
        cx: &mut PaintContext<'_>,
        text: &rovar_core::editor::TextBox,
        rect: Rect,
        zoom: f32,
    ) -> Result<()> {
        let t = &text.editor;
        if t.content.is_empty() {
            return Ok(());
        }
        let mut entries = self.entries.borrow_mut();
        if let Some(entry) = entries.get_mut(&text.uid).filter(|entry| {
            entry.width == text.rect.width
                && entry.styles == t.styles
                && entry.layout.text.as_str() == t.content
        }) {
            // The rotated paragraph is a CPU-rendered image. Reuse nearby pixels
            // during a gesture, then redraw exactly on the first stationary frame.
            let reuse = text.layer.rotation != 0.
                && !t.editing
                && entry.last_view_zoom != zoom
                && (0.8..=1.2).contains(&(zoom / entry.zoom));
            entry.last_view_zoom = zoom;
            if entry.zoom != zoom && !reuse {
                entry.paragraph = project_text(&entry.layout, &entry.styles, zoom)?;
                entry.zoom = zoom;
            }
        } else {
            #[cfg(not(target_family = "wasm"))]
            let shaper = cx.text_shaper();
            #[cfg(target_family = "wasm")]
            let shaper = crate::web::text_shaper();
            let layout = shaper.shape_text_runs(
                t.content.clone(),
                &attributes(&t.styles.default, 1.),
                &runs(&t.styles, 1.).fonts,
                Query::Exact(px(text.rect.width.max(1.))),
            )?;
            entries.insert(
                text.uid,
                Entry {
                    paragraph: project_text(&layout, &t.styles, zoom)?,
                    layout,
                    zoom,
                    last_view_zoom: zoom,
                    width: text.rect.width,
                    styles: t.styles.clone(),
                },
            );
        }
        let entry = &entries[&text.uid];
        let para = &entry.paragraph;
        let s = &t.styles.default;
        let color = ink(s.fill_mode, s.color, &s.gradient, 1.);
        if text.layer.rotation != 0. {
            let scale = zoom / entry.zoom;
            let raster = Rect {
                width: text.rect.width * entry.zoom,
                height: text.rect.height * entry.zoom,
                ..rect
            };
            if scale != 1. {
                cx.request_animation_frame();
            }
            return self
                .rotated
                .paint(cx, para, raster, text.layer.rotation, color, scale);
        }
        cx.with_offset(origin(rect.origin()), |cx| {
            para.paint(cx, size(rect.width, rect.height), color)
        })
    }

    pub fn retain(&self, editor: &crate::document::Canvas) {
        let mut entries = self.entries.borrow_mut();
        if entries.len() > editor.texts.len() {
            let live = editor
                .texts
                .iter()
                .map(|t| t.uid)
                .collect::<std::collections::HashSet<_>>();
            entries.retain(|uid, _| live.contains(uid));
            self.rotated.prune();
        }
    }

    pub(super) fn paint_selection(
        &self,
        cx: &mut PaintContext<'_>,
        text: &rovar_core::editor::TextBox,
        rect: Rect,
        accent: Rgba,
    ) -> Result<()> {
        let entries = self.entries.borrow();
        let Some(entry) = entries.get(&text.uid) else {
            return Ok(());
        };
        let mut bands = Vec::new();
        entry.paragraph.paragraph().visit_range_bounds(
            text.editor.selection(),
            size(rect.width, rect.height),
            |at, extent| {
                let top = point(at.x.get(), at.y.get());
                let w = point(extent.width.get().max(2.), 0.);
                let h = point(0., extent.height.get());
                let corners = [top, top + w, top + w + h, top + h];
                let project =
                    |p| origin(around(rect.origin() + p, center(rect), text.layer.rotation));
                bands.push(corners.map(project));
            },
        );
        for band in bands {
            cx.fill_polygon(band, ui::alpha(accent, 81))?;
        }
        Ok(())
    }
}

const LABEL_HEIGHT: f32 = 16.;

fn label_style(scale: f32) -> Typography {
    Typography {
        size: px(11. * scale),
        line_height: px(LABEL_HEIGHT * scale),
        ..Default::default()
    }
}

pub(super) fn centered(
    cx: &mut PaintContext<'_>,
    label: String,
    at: Point,
    text: Rgba,
) -> Result<()> {
    let paragraph = cx.shape_text(label, &label_style(1.), Query::Natural)?;
    let width = paragraph.content.width.get().ceil();
    cx.with_offset(origin(at - point(width / 2., 0.)), |cx| {
        cx.draw_paragraph(paragraph, size(width, LABEL_HEIGHT), text);
        Ok(())
    })
}

pub(super) fn badge(
    cx: &mut PaintContext<'_>,
    label: String,
    text: Rgba,
    background: Rgba,
    place: impl FnOnce(f32) -> Point,
) -> Result<()> {
    let paragraph = cx.shape_text(label, &label_style(1.), Query::Natural)?;
    let width = paragraph.content.width.get().ceil();
    let at = place(width + 10.);
    cx.fill_rounded_rect(origin(at), size(width + 10., 20.), px(4.), background)?;
    cx.with_offset(origin(at + point(5., 2.)), |cx| {
        cx.draw_paragraph(paragraph, size(width, LABEL_HEIGHT), text);
        Ok(())
    })
}

pub(super) struct Label {
    bounds: Rect,
    scale: f32,
}

impl Label {
    pub fn new(at: Point, width: f32, scale: f32) -> Self {
        Self {
            bounds: Rect {
                x: at.x,
                y: at.y,
                width,
                height: LABEL_HEIGHT * scale,
            },
            scale,
        }
    }

    pub fn board(view: Viewport, rect: Rect) -> Self {
        let r = project(view, rect);
        let scale = view.zoom.min(1.);
        let at = point(r.x, r.y - (LABEL_HEIGHT + 4.) * scale);
        Self::new(at, r.width.max(24. * scale), scale)
    }

    pub fn selection(view: Viewport, rect: Rect) -> Self {
        let r = project(view, rect);
        let scale = view.zoom.min(1.);
        let at = point(r.x, r.y - (LABEL_HEIGHT + 6.) * scale);
        Self::new(at, r.width.clamp(100. * scale, 240. * scale), scale)
    }

    pub fn visible(&self, screen: Rect) -> bool {
        !self.bounds.intersect(screen).is_empty()
    }

    pub fn hit(&self, p: Point, name: &str) -> bool {
        let pad = 4. * self.scale;
        let mut hit = self.bounds;
        hit.y -= pad;
        hit.height += 2. * pad;
        hit.contains(p) && p.x - hit.x < (name.chars().count() + 1) as f32 * 8. * self.scale
    }

    pub fn paint(&self, cx: &mut PaintContext<'_>, name: &str, color: Rgba) -> Result<()> {
        let paragraph = cx.shape_text(name.to_owned(), &label_style(self.scale), Query::Natural)?;
        let at = origin(self.bounds.origin());
        let area = size(self.bounds.width, self.bounds.height);
        cx.with_clip(at, area, |cx| {
            cx.with_offset(at, |cx| {
                cx.draw_paragraph(paragraph, area, color);
                Ok(())
            })
        })
    }
}

pub(super) fn format_shortcut(event: &KeyEvent) -> Option<TextFormat> {
    if Key::B.with(Secondary).matches(event) {
        Some(TextFormat::Bold)
    } else if Key::I.with(Secondary).matches(event) {
        Some(TextFormat::Italic)
    } else if Key::U.with(Secondary).matches(event) {
        Some(TextFormat::Underline)
    } else {
        None
    }
}

#[derive(Clone, Copy, PartialEq)]
struct InputRevision {
    text: std::num::NonZeroU64,
    selection: TextSelection,
    zoom: f32,
}

#[derive(Clone, Copy)]
struct Editing {
    app: App,
    id: usize,
    uid: Uuid,
    input: Signal<TextInputState>,
    zoom: Signal<f32>,
    applied: Signal<Option<InputRevision>>,
}

pub fn input(app: App, cx: &mut Context<'_>, id: usize) -> Div {
    let Ok(studio) = cx.read(app.state) else {
        return div();
    };
    let Some(editor) = studio.editor() else {
        return div();
    };
    let Some(t) = editor.text_by_id(id) else {
        return div();
    };
    let angle = t.layer.rotation;
    let initial = editor.world_rect(id).unwrap_or(t.rect);
    let initial = (project(editor.view, initial), editor.view.zoom);
    let style = t.editor.styles.default.clone();
    let uid = t.uid;
    let buffer = editing::input_state(&t.editor, editor.view.zoom).expect("document text");
    let input = cx.signal(buffer);
    let line_height = style.size * style.line_height;
    let placement = app
        .state
        .derived(cx, move |s| {
            let Some(e) = s.editor() else { return initial };
            let Some(bounds) = e.world_rect(id) else {
                return initial;
            };
            (project(e.view, bounds), e.view.zoom)
        })
        .expect("text placement");
    let zoom = placement.derived(cx, |p| p.1).expect("text zoom");
    let applied = cx.signal(None);
    let edit = Editing {
        app,
        id,
        uid,
        input,
        zoom,
        applied,
    };
    let preferred_x = Cell::new(None);
    let changed = cx
        .derived(move |r| {
            let revision = InputRevision::new(r.read(input)?, *r.read(zoom)?);
            Ok(*r.read(applied)? != Some(revision))
        })
        .expect("text editing");
    div()
        .absolute()
        .left(placement.map(|p| px(p.0.x)))
        .top(placement.map(|p| px(p.0.y)))
        .w(placement.map(|p| px(p.0.width.max(1.))))
        .h(placement.map(move |p| px(p.0.height.max(line_height * p.1))))
        .when(angle != 0., |v| {
            v.transform(rotation(angle))
                .transform_origin_y(placement.map(|p| px(p.0.height * 0.5)))
        })
        .overflow_y_scroll()
        .on_frame_when(changed, move |_, cx| edit.sync(cx))
        .child(
            // Canvas edits and formatting share the document's undo stack.
            div()
                .w_full()
                .min_h(placement.map(|p| px(p.0.height)))
                .flex_shrink(0.)
                .cursor_text()
                .role(Role::TextInput)
                .multiline_text_input(input)
                .auto_focus()
                .on_text_input(move |_, cx| {
                    // Preserve the selection before the host replaces it, even within a frame.
                    edit.sync(cx)?;
                    Ok(false)
                })
                .on_key_down(move |event, cx| edit.key(event, cx, &preferred_x))
                .on_focus(move |cx| cx.set(app.typing, true))
                .on_blur(move |cx| {
                    edit.sync(cx)?;
                    edit.finish(cx, true)
                })
                .child(
                    solor::text(input)
                        .w_full()
                        .text_size(zoom.map(move |z| px(style.size * z)))
                        .line_height(zoom.map(move |z| px(line_height * z)))
                        .text_color(rgba(style.color))
                        .font_family(font_family(&style.family))
                        .font_weight(style.weight as u16)
                        .font_style(slant(&style))
                        .letter_spacing(zoom.map(move |z| px(style.spacing * z)))
                        .text_align(alignment(style.align))
                        .selection_color(ui::alpha(app.colors.accent, 81))
                        .caret_color(app.colors.accent),
                ),
        )
}
