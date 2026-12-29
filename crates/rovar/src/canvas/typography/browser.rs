use anyhow::{Context, Result};
use solor::{
    Ink, PaintContext,
    layout::{Query, Size},
    style::Typography,
    text::{self, GenericFontFamily, InkRun, Paragraph, TextRuns},
};
use std::rc::Rc;

pub const FAMILIES: [(&str, GenericFontFamily); 5] = [
    ("sans-serif", GenericFontFamily::SansSerif),
    ("serif", GenericFontFamily::Serif),
    ("monospace", GenericFontFamily::Monospace),
    ("cursive", GenericFontFamily::Cursive),
    ("fantasy", GenericFontFamily::Fantasy),
];

// Browser glyphs are masks. Solor paints colored spans on those masks through
// draw_paragraph_runs, while StyledText only accepts local glyph foregrounds.
pub struct StyledParagraph {
    paragraph: Rc<Paragraph>,
    foregrounds: Vec<InkRun>,
    decorations: Option<text::StyledParagraph>,
}

impl StyledParagraph {
    pub fn shape(
        content: &str,
        mut runs: TextRuns,
        style: &Typography,
        width: Query,
    ) -> Result<Self> {
        let paragraph = crate::web::text_shaper().shape_text_runs(
            content.to_owned(),
            style,
            &runs.fonts,
            width,
        )?;
        let foregrounds = std::mem::take(&mut runs.foregrounds);
        let decorations = if runs.backgrounds.is_empty()
            && runs.underlines.is_empty()
            && runs.strikethroughs.is_empty()
        {
            None
        } else {
            let source = text::StyledText::new(paragraph.text.clone(), runs)?;
            Some(
                text::StyledParagraph::from_geometry(paragraph.clone(), &source)
                    .context("Could not lay out text decorations")?,
            )
        };
        Ok(Self {
            paragraph,
            foregrounds,
            decorations,
        })
    }

    pub fn paragraph(&self) -> &Paragraph {
        &self.paragraph
    }

    pub fn paint(&self, cx: &mut PaintContext<'_>, size: Size, default: Ink) -> Result<()> {
        if let Some(decorations) = &self.decorations {
            decorations.paint(cx, size, solor::rgba(0))?;
        }
        cx.draw_paragraph_runs(self.paragraph.clone(), size, default, &self.foregrounds)
    }
}
