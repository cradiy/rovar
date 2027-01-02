use solor_icons::{EmbeddedSvg, IconSet, svg};

pub(crate) use solor_icons::lucide::*;

pub(crate) const MARK: EmbeddedSvg = svg!("../../../../assets/rovar-mark.svg");

// These drawings have Rovar-specific paths or stroke widths.
pub(crate) const CALENDAR_CLOCK: EmbeddedSvg = svg!("../../assets/calendar-clock.svg");
pub(crate) const CALENDAR_PLUS: EmbeddedSvg = svg!("../../assets/calendar-plus.svg");
pub(crate) const CASE_SENSITIVE: EmbeddedSvg = svg!("../../assets/case-sensitive.svg");
#[cfg(any(target_os = "android", target_family = "wasm"))]
pub(crate) const CHEVRON_LEFT: EmbeddedSvg = svg!("../../assets/chevron-left.svg");
pub(crate) const CIRCLE_ALERT: EmbeddedSvg = svg!("../../assets/circle-alert.svg");
pub(crate) const CROP: EmbeddedSvg = svg!("../../assets/crop.svg");
pub(crate) const ELLIPSIS: EmbeddedSvg = svg!("../../assets/ellipsis.svg");
pub(crate) const FOLDER: EmbeddedSvg = svg!("../../assets/folder.svg");
pub(crate) const FOLDER_PLUS: EmbeddedSvg = svg!("../../assets/folder-plus.svg");
pub(crate) const GRID_2X2: EmbeddedSvg = svg!("../../assets/grid-2x2.svg");
pub(crate) const GRIP_VERTICAL: EmbeddedSvg = svg!("../../assets/grip-vertical.svg");
pub(crate) const LIST_CHECKS: EmbeddedSvg = svg!("../../assets/list-checks.svg");
pub(crate) const ROTATE_CCW: EmbeddedSvg = svg!("../../assets/rotate-ccw.svg");
pub(crate) const SPLINE: EmbeddedSvg = svg!("../../assets/spline.svg");

// Give local drawings used by signals stable names independent of the asset paths.
solor_icons::icon_set! {
    mod rovar {
        ARROW_LEFT = svg!("../../assets/arrow-left.svg"),
        ARROW_RIGHT = svg!("../../assets/arrow-right.svg"),
        FILE_CODE = svg!("../../assets/file-code.svg"),
        FILM = svg!("../../assets/film.svg"),
        PAUSE = svg!("../../assets/pause.svg"),
        VOLUME_2 = svg!("../../assets/volume-2.svg"),
        VOLUME_X = svg!("../../assets/volume-x.svg"),
    }
}
pub(crate) use rovar::{ARROW_LEFT, ARROW_RIGHT, FILE_CODE, FILM, PAUSE, VOLUME_2, VOLUME_X};

pub(crate) fn disclosure(expanded: bool) -> &'static str {
    if expanded {
        CHEVRON_DOWN
    } else {
        CHEVRON_RIGHT
    }
    .name()
}

pub(crate) fn visibility(visible: bool) -> &'static str {
    if visible { EYE } else { EYE_OFF }.name()
}

// The motion file selects individual ribbons by name.
solor_icons::icon_set! {
    mod loading {
        UPPER = svg!("../../../../assets/loading/upper.svg"),
        BOTTOM = svg!("../../../../assets/loading/bottom.svg"),
        LEFT = svg!("../../../../assets/loading/left.svg"),
    }
}

// Static controls use the Lucide handles directly. Register only reactive names.
const LUCIDE: IconSet = IconSet::new(&[
    &ALIGN_START_VERTICAL,
    &ALIGN_CENTER_VERTICAL,
    &ALIGN_END_VERTICAL,
    &ALIGN_START_HORIZONTAL,
    &ALIGN_CENTER_HORIZONTAL,
    &ALIGN_END_HORIZONTAL,
    &ARROW_DOWN_TO_LINE,
    &ARROW_UP_RIGHT,
    &CHECK,
    &CHEVRON_DOWN,
    &CHEVRON_RIGHT,
    &CIRCLE,
    &COMBINE,
    &COMPONENT,
    &COPY,
    &DIAMOND,
    &EYE,
    &EYE_OFF,
    &FRAME,
    &GROUP,
    &HAND,
    &IMAGE,
    &LAYERS,
    &LINK,
    &LOCK,
    &LOCK_OPEN,
    &MINUS,
    &MOUSE_POINTER_2,
    &MUSIC,
    &PEN_TOOL,
    &PENCIL,
    &PLAY,
    &PLUS,
    &SCAN,
    &SLIDERS_HORIZONTAL,
    &SQUARE,
    &STAR,
    &TRIANGLE,
    &TYPE,
    &UNGROUP,
    &UNLINK,
    &X,
]);

pub(crate) const ASSETS: (IconSet, IconSet, IconSet) = (LUCIDE, rovar::ASSETS, loading::ASSETS);

#[cfg(test)]
mod tests {
    use super::*;
    use solor::AssetSource;

    #[test]
    fn loading_motion_has_artwork_for_every_piece() -> anyhow::Result<()> {
        for piece in &rovar_core::loading::MOTION.pieces {
            let name = format!("loading/{}", piece.name);
            let bytes = ASSETS.svg(&name)?.expect("loading artwork");
            solor::SvgAsset::from_bytes(&bytes)?;
        }
        Ok(())
    }

    #[test]
    fn reactive_controls_resolve_their_drawings() -> anyhow::Result<()> {
        let states = [
            visibility(true),
            visibility(false),
            disclosure(true),
            disclosure(false),
        ];
        let alignments = crate::inspector::ALIGNMENTS[..6]
            .iter()
            .map(|(_, icon)| icon.name());
        for name in states.into_iter().chain(alignments) {
            let bytes = ASSETS
                .svg(name)?
                .unwrap_or_else(|| panic!("unregistered icon {name}"));
            solor::SvgAsset::from_bytes(&bytes)?;
        }
        Ok(())
    }
}
