use crate::asset::{AssetContent, FileAsset};
use gpui::{Bounds, Div, Pixels, Window, div, point, prelude::*, px, size};
pub use rovar_core::image_fill::{ImageFit, Placement};
use std::sync::Arc;
pub type ImageFill = rovar_core::image_fill::ImageFill<Arc<FileAsset>>;
pub(crate) trait ImagePaint: Sized {
    fn element(&self) -> Div;
    fn element_with_radii(&self, radii: gpui::Corners<Pixels>) -> Div;
    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &gpui::App);
    fn paint_with_radii(
        &self,
        bounds: Bounds<Pixels>,
        radii: gpui::Corners<Pixels>,
        window: &mut Window,
        cx: &gpui::App,
    );
}
impl ImagePaint for ImageFill {
    fn element(&self) -> Div {
        self.element_with_radii(Default::default())
    }

    fn element_with_radii(&self, radii: gpui::Corners<Pixels>) -> Div {
        let fill = self.clone();
        div().overflow_hidden().opacity(self.opacity).child(
            gpui::canvas(
                |_, _, _| (),
                move |bounds, _, window, cx| fill.paint_with_radii(bounds, radii, window, cx),
            )
            .size_full(),
        )
    }

    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &gpui::App) {
        self.paint_with_radii(bounds, Default::default(), window, cx);
    }

    fn paint_with_radii(
        &self,
        bounds: Bounds<Pixels>,
        radii: gpui::Corners<Pixels>,
        window: &mut Window,
        cx: &gpui::App,
    ) {
        let Some(asset) = &self.asset else {
            return;
        };
        let Some(content) = asset.content() else {
            return;
        };
        let rect = self.placement.rect(
            crate::scene::artboard::Rect {
                x: f32::from(bounds.origin.x),
                y: f32::from(bounds.origin.y),
                width: f32::from(bounds.size.width),
                height: f32::from(bounds.size.height),
            },
            [asset.width, asset.height],
            self.fit,
        );
        let image = match content {
            AssetContent::Svg(svg) => {
                let Some(image) = svg.image(size(px(rect.width), px(rect.height)), window, cx)
                else {
                    return;
                };
                image
            }
            AssetContent::Image(image) => image.render(cx),
            _ => return,
        };
        let _ = window.paint_image_with_clip(
            Bounds::new(
                point(px(rect.x), px(rect.y)),
                size(px(rect.width), px(rect.height)),
            ),
            bounds,
            radii,
            image,
            0,
            false,
        );
    }
}
