use crate::{i18n::t, ui::MUTED};
use gpui::{
    Animation, AnimationExt, IntoElement, Transformation, color_svg, div, point, prelude::*, px,
    radians, size,
};
use rovar_core::loading::MOTION;
use std::time::Duration;

pub(super) fn view(token: usize) -> impl IntoElement {
    let motion = &*MOTION;
    div()
        .id("document-loading")
        .flex()
        .flex_col()
        .items_center()
        .gap(px(14.))
        .child(div().relative().size(px(128.)).with_animations(
            ("document-loading-mark", token),
            vec![
                Animation::new(Duration::from_millis(motion.intro_ms)),
                Animation::new(Duration::from_millis(motion.rotation_ms)).repeat(),
            ],
            move |mark, stage, phase| {
                let (spread, orbit) = motion.progress(stage, phase);
                mark.children(motion.pieces.iter().map(|piece| {
                    let pose = piece.pose(spread, orbit);
                    color_svg()
                        .path(format!("loading/{}.svg", piece.name))
                        .absolute()
                        .left(px((128. - motion.mark_width) / 2.))
                        .top(px((128. - motion.mark_width * 710. / 740.) / 2.))
                        .w(px(motion.mark_width))
                        .h(px(motion.mark_width * 710. / 740.))
                        .with_transformation(
                            Transformation::translate(point(px(pose.x), px(pose.y)))
                                .with_rotation(radians(pose.turn))
                                .with_scaling(size(pose.scale, pose.scale)),
                        )
                }))
            },
        ))
        .child(
            div()
                .text_size(px(12.))
                .text_color(MUTED.color())
                .child(t("loading")),
        )
}
