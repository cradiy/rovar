use anyhow::{Context, Result};
use solor::{
    Ink, PaintContext,
    layout::{Origin, Size},
    raster::{Clip, RasterScale},
    text::{
        self, GenericFontFamily, InkRun, Paragraph, PlatformTextRaster, TextMaskSink,
        TextMaskSource, TextRuns,
    },
};
use std::rc::Rc;

pub const FAMILIES: [(&str, GenericFontFamily); 5] = [
    ("sans-serif", GenericFontFamily::SansSerif),
    ("serif", GenericFontFamily::Serif),
    ("monospace", GenericFontFamily::Monospace),
    ("cursive", GenericFontFamily::Cursive),
    ("fantasy", GenericFontFamily::Fantasy),
];

struct ScaledMask {
    source: PlatformTextRaster,
    zoom: f32,
}

impl TextMaskSource for ScaledMask {
    fn rasterize(
        &self,
        origin: Origin,
        scale: RasterScale,
        clip: Clip,
        sink: &mut TextMaskSink<'_>,
    ) -> std::io::Result<()> {
        // Browser mask positions are local to the unscaled layout. Keep the
        // device-space origin and clip unchanged while scaling glyphs.
        let at = Origin {
            x: origin.x / self.zoom,
            y: origin.y / self.zoom,
        };
        self.source
            .rasterize(at, RasterScale(scale.0 * f64::from(self.zoom)), clip, sink)
    }
}

pub(super) fn scaled_mask(source: PlatformTextRaster, zoom: f32) -> PlatformTextRaster {
    PlatformTextRaster::new(ScaledMask { source, zoom })
}

// Browser glyphs are masks. Solor paints colored spans on those masks through
// draw_paragraph_runs, while StyledText only accepts local glyph foregrounds.
pub struct StyledParagraph {
    paragraph: Rc<Paragraph>,
    foregrounds: Vec<InkRun>,
    decorations: Option<text::StyledParagraph>,
}

impl StyledParagraph {
    pub fn from_geometry(paragraph: Rc<Paragraph>, mut runs: TextRuns) -> Result<Self> {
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
