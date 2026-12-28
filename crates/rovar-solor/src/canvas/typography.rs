use super::render::{
    color::{ink, rgba},
    origin, project, size,
};
use crate::{app::App, ui::input_style};
use anyhow::Result;
use rovar_core::{
    document::Text,
    geometry::{Point, Rect, point},
    text::{self, SYSTEM_FONT, StyledText, TextStyle},
    viewport::Viewport,
};
#[cfg(not(target_family = "wasm"))]
use solor::text::StyledParagraph;
use solor::{
    Context, Div, PaintContext, Rgba, Signal, Styled, TextShaper, div,
    layout::Query,
    px,
    style::{FontStyle, TextAlign, TextAttributes, Typography},
    text::{FontFamily, FontRun, InkRun, TextInputState, TextRuns, VerticalAlign},
};
#[cfg(target_family = "wasm")]
mod browser;
#[cfg(target_family = "wasm")]
use browser::StyledParagraph;
use solor_widgets::TextArea;
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use uuid::Uuid;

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
    #[cfg(target_family = "wasm")]
    if let Some((_, family)) = browser::FAMILIES.iter().find(|(css, _)| *css == name) {
        return (*family).into();
    }
    FontFamily::from(name.to_owned())
}

fn slant(s: &TextStyle) -> FontStyle {
    if s.italic {
        FontStyle::Italic
    } else {
        FontStyle::Normal
    }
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
            text_align: Some(match s.align {
                text::TextAlign::Left => TextAlign::Left,
                text::TextAlign::Center => TextAlign::Center,
                text::TextAlign::Right => TextAlign::Right,
            }),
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
    zoom: f32,
    width: f32,
    styles: StyledText,
    paragraph: StyledParagraph,
}

#[derive(Default)]
pub struct Cache {
    entries: RefCell<HashMap<Uuid, Entry>>,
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
        if !entries.get(&text.uid).is_some_and(|entry| {
            entry.width == rect.width
                && entry.zoom == zoom
                && entry.styles == t.styles
                && entry.paragraph.paragraph().text.as_str() == t.content
        }) {
            let runs = runs(&t.styles, zoom);
            let style = attributes(&t.styles.default, zoom);
            let width = Query::Exact(px(rect.width.max(1.)));
            #[cfg(not(target_family = "wasm"))]
            let paragraph = cx.shape_styled_text(
                &solor::text::StyledText::new(t.content.clone(), runs)?,
                &style,
                width,
            )?;
            #[cfg(target_family = "wasm")]
            let paragraph = browser::StyledParagraph::shape(&t.content, runs, &style, width)?;
            entries.insert(
                text.uid,
                Entry {
                    zoom,
                    width: rect.width,
                    styles: t.styles.clone(),
                    paragraph,
                },
            );
        }
        let para = &entries[&text.uid].paragraph;
        let s = &t.styles.default;
        cx.with_offset(origin(rect.origin()), |cx| {
            para.paint(
                cx,
                size(rect.width, rect.height),
                ink(s.fill_mode, s.color, &s.gradient, 1.),
            )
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
        }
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

fn sync(
    app: App,
    cx: &mut Context<'_>,
    id: usize,
    uid: Uuid,
    input: Signal<TextInputState>,
) -> Result<()> {
    let buffer = cx.read(input)?;
    let selection = buffer.selection();
    let Some(active) = cx
        .read(app.state)?
        .editor()
        .and_then(|e| e.selected_text())
        .filter(|t| t.uid == uid)
    else {
        return Ok(());
    };
    let changed = (active.editor.content != buffer.text()).then(|| buffer.text().to_owned());
    cx.update_in_place(app.state, |s| {
        if s.gesture.text != Some(id) {
            return;
        }
        let Some(e) = s.editor_mut() else { return };
        let Some(t) = e.texts.iter_mut().find(|t| t.uid == uid) else {
            return;
        };
        t.editor.editing = true;
        if let Some(content) = changed.as_deref() {
            let old = &t.editor.content;
            let common = |a: char, b: char| a == b;
            let start = old
                .chars()
                .zip(content.chars())
                .take_while(|&(a, b)| common(a, b))
                .map(|(ch, _)| ch.len_utf8())
                .sum::<usize>();
            let suffix = old[start..]
                .chars()
                .rev()
                .zip(content[start..].chars().rev())
                .take_while(|&(a, b)| common(a, b))
                .map(|(ch, _)| ch.len_utf8())
                .sum::<usize>();
            let range = start..old.len() - suffix;
            e.history.borrow_mut().replace_text(
                id,
                &mut t.editor,
                range,
                &content[start..content.len() - suffix],
                true,
            );
        }
        t.editor.move_cursor(selection.anchor, false);
        t.editor.move_cursor(selection.head, true);
        if changed.is_some() {
            s.changed();
        }
    })
}

pub fn input(app: App, cx: &mut Context<'_>, id: usize) -> Div {
    let Ok(studio) = cx.read(app.state) else {
        return div();
    };
    let Some(editor) = studio.editor() else {
        return div();
    };
    let Some(t) = editor.texts.iter().find(|t| t.id == id) else {
        return div();
    };
    let rect = project(editor.view, editor.world_rect(id).expect("mounted text"));
    let zoom = editor.view.zoom;
    let style = t.editor.styles.default.clone();
    let uid = t.uid;
    let mut buffer = TextInputState::new(t.editor.content.clone());
    if !t.editor.content.is_empty() {
        buffer
            .set_runs(.., runs(&t.editor.styles, zoom))
            .expect("document styles");
        buffer.select_all();
    }
    let input = cx.signal(buffer);
    let version = input
        .derived(cx, |v| (v.text_revision(), v.selection()))
        .expect("text revision");
    let applied = cx.signal(None);
    let changed = cx
        .derived(move |r| Ok(*r.read(applied)? != Some(*r.read(version)?)))
        .expect("text editing");
    let height = rect.height.max(style.size * style.line_height * zoom);
    div()
        .absolute()
        .left(px(rect.x))
        .top(px(rect.y))
        .w(px(rect.width.max(1.)))
        .h(px(height))
        .on_frame_when(changed, move |_, cx| {
            cx.set(applied, Some(*cx.read(version)?))?;
            sync(app, cx, id, uid, input)
        })
        .on_key_down(move |event, cx| {
            if event.key == solor::keyboard::Key::Escape {
                cx.update_in_place(input, |buffer| {
                    buffer.select(solor::text::TextSelection::caret(buffer.selection().head))
                })??;
                cx.focus(app.focus)?;
                cx.prevent_default();
            }
            Ok(())
        })
        .child(
            TextArea::new(input)
                .auto_focus(true)
                .resizable(false)
                .full_width(true)
                .on_focus(move |cx| cx.set(app.typing, true))
                .on_blur(move |cx| {
                    cx.set(app.typing, false)?;
                    sync(app, cx, id, uid, input)?;
                    cx.update_in_place(app.state, |s| {
                        if s.gesture.text == Some(id) {
                            s.gesture.text = None;
                            if let Some(e) = s.editor_mut() {
                                e.seal_text_edits();
                                if let Some(t) = e.texts.iter_mut().find(|t| t.uid == uid) {
                                    // Retain a non-empty range while focus moves to a property.
                                    t.editor.editing = e.selected_text == Some(id)
                                        && !t.editor.selection().is_empty();
                                }
                            }
                        }
                    })
                })
                .style_with(move |input, _| {
                    input_style(input, app.colors);
                    input.focus_ring = Default::default();
                    input.height = px(height).into();
                    input.font_size = px(style.size * zoom);
                    input.line_height = px(style.size * style.line_height * zoom);
                    input.text_color = rgba(style.color);
                    input.font_weight = style.weight as u16;
                }),
        )
}
