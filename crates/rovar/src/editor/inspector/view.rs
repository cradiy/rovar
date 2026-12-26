//! Selection-specific inspector layout.

use super::*;
use crate::ui::theme::Color;

impl Workspace {
    pub(in crate::editor) fn properties(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let selected = self.selected_board().is_some()
            || self.selected_shape.is_some()
            || self.selected_text.is_some();
        let (title, glyph) = if !self.multi_selection.is_empty() {
            (
                if self.multi_selection.len() == 1 {
                    self.multi_selection
                        .first()
                        .and_then(|id| self.hierarchy.groups.get(id))
                        .and_then(|g| g.boolean)
                        .map_or(t("group-selection"), |op| crate::i18n::t(op.key()))
                } else {
                    t("multi-selection")
                },
                GpuiIcons::LucideLayers,
            )
        } else if self.selected_text.is_some() {
            (t("text"), GpuiIcons::LucideType)
        } else if let Some(shape) = self.selected_shape() {
            (
                if shape.kind == ShapeKind::Bezier {
                    t("path")
                } else {
                    crate::scene::shape::label(shape.kind)
                },
                match shape.kind {
                    ShapeKind::Rectangle => GpuiIcons::LucideSquare,
                    ShapeKind::Ellipse => GpuiIcons::LucideCircle,
                    ShapeKind::Arrow => GpuiIcons::LucideArrowUpRight,
                    ShapeKind::Polygon => GpuiIcons::LucideTriangle,
                    ShapeKind::Star => GpuiIcons::LucideStar,
                    ShapeKind::Image => GpuiIcons::LucideImage,
                    ShapeKind::Svg => GpuiIcons::LucideFileCode,
                    ShapeKind::Video => GpuiIcons::LucideFilm,
                    ShapeKind::Audio => GpuiIcons::LucideMusic,
                    ShapeKind::Line => GpuiIcons::LucideMinus,
                    ShapeKind::Pen => GpuiIcons::LucidePencil,
                    ShapeKind::Bezier => GpuiIcons::LucidePenTool,
                },
            )
        } else if selected {
            (t("artboard"), GpuiIcons::LucideFrame)
        } else {
            (t("design"), GpuiIcons::LucideSlidersHorizontal)
        };
        let collapsed = self.panels.right_collapsed;
        let toggle = icon_button(
            "toggle-properties",
            t(if collapsed {
                "expand-properties"
            } else {
                "collapse-properties"
            }),
            if collapsed {
                GpuiIcons::LucideChevronsLeft
            } else {
                GpuiIcons::LucideChevronsRight
            },
            false,
        )
        .size(px(28.))
        .on_click(cx.listener(|this, _, window, cx| this.toggle_properties(window, cx)));
        let surface = layers::sidebar_surface()
            .id("properties-panel")
            .debug_selector(|| "properties-panel".into())
            .absolute()
            .top(px(panels::PANEL_TOP))
            .right(px(14.))
            .flex_shrink_0()
            .rounded(px(panels::PANEL_RADIUS))
            .border_1()
            .border_color(Color::Text.color().opacity(0.12))
            .shadow_lg()
            .occlude()
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
            .on_scroll_wheel(|_, _, cx| cx.stop_propagation());
        if collapsed {
            return surface.p(px(8.)).child(toggle).into_any_element();
        }
        if self.presentation.tab {
            return surface
                .bottom(px(panels::PANEL_BOTTOM))
                .w(px(self.panels.width(panels::Side::Right)))
                .flex()
                .flex_col()
                .child(self.inspector_modes(toggle, cx))
                .child(self.presentation_controls(cx))
                .into_any_element();
        }
        surface
            .bottom(px(panels::PANEL_BOTTOM))
            .w(px(self.panels.width(panels::Side::Right)))
            .flex()
            .flex_col()
            .child(self.inspector_modes(toggle, cx))
            .when(selected || !self.multi_selection.is_empty(), |el| {
                el.child(
                    div()
                        .h(px(52.))
                        .px(px(16.))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .size(px(30.))
                                .rounded(px(10.))
                                .bg(Color::Accent.color().opacity(0.08))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon(glyph, 15.).text_color(ACCENT.color())),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .map(|el| {
                                    if self.selection_ids().len() == 1
                                        && self.selected_board().is_some()
                                        && self.selected_text.is_none()
                                        && self.selected_shape.is_none()
                                    {
                                        el.child(self.frame_preset_control(cx))
                                    } else {
                                        el.child(title)
                                    }
                                }),
                        )
                        .when(self.multi_selection.len() > 1, |el| {
                            el.child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(MUTED.color())
                                    .child(self.multi_selection.len().to_string()),
                            )
                        })
                        .child(div().flex().items_center().gap(px(2.)).when(
                            self.can_create_component(),
                            |el| {
                                el.child(
                                    icon_button(
                                        "inspector-create-component",
                                        t("component-create"),
                                        GpuiIcons::LucideComponent,
                                        false,
                                    )
                                    .size(px(28.))
                                    .on_click(cx.listener(
                                        |this, _, window, cx| this.create_component(window, cx),
                                    )),
                                )
                            },
                        )),
                )
            })
            .when(self.selected_text.is_some(), |el| {
                el.child(self.text_properties(cx))
            })
            .when(selected && self.selected_text.is_none(), |el| {
                el.child(
                    div()
                        .id("properties-scroll")
                        .track_scroll(&self.inspector.inspector_scroll)
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .px(px(20.))
                                .pt(px(2.))
                                .pb(px(10.))
                                .flex()
                                .flex_shrink_0()
                                .child(self.property_field(0, t("name"), cx)),
                        )
                        .child(self.geometry_controls(cx))
                        .child(self.variant_controls(cx))
                        .when(self.vector_edit.is_some(), |el| {
                            el.child(self.node_controls(cx))
                        })
                        .child(self.appearance_controls(cx))
                        .when(
                            self.selected_shape().is_some_and(|s| s.kind.is_polygon()),
                            |el| {
                                el.child(
                                    inspector_section(t("shape")).child(
                                        div()
                                            .flex()
                                            .gap(px(8.))
                                            .child(self.property_field(
                                                9,
                                                if self.selected_shape().unwrap().kind
                                                    == ShapeKind::Star
                                                {
                                                    t("star-points")
                                                } else {
                                                    t("polygon-sides")
                                                },
                                                cx,
                                            ))
                                            .when(
                                                self.selected_shape().unwrap().kind
                                                    == ShapeKind::Star,
                                                |el| {
                                                    el.child(self.property_field(
                                                        10,
                                                        t("inner-radius"),
                                                        cx,
                                                    ))
                                                },
                                            ),
                                    ),
                                )
                            },
                        )
                        .when(
                            self.selected_shape().is_some_and(|s| s.kind.is_asset()),
                            |el| {
                                el.child(
                                    if self
                                        .selected_shape()
                                        .is_some_and(|s| s.kind == ShapeKind::Svg)
                                    {
                                        self.svg_properties()
                                    } else {
                                        self.media_properties(cx)
                                    },
                                )
                            },
                        )
                        .when(
                            self.selected_shape().is_some_and(|s| !s.kind.is_asset()),
                            |el| el.child(self.shape_paint_controls(cx)),
                        )
                        .when(
                            self.selected_shape.is_none() && self.selected_text.is_some(),
                            |el| {
                                el.child(
                                    section_body()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(4.))
                                                .child(self.color_style_control(false, cx))
                                                .child(
                                                    div()
                                                        .text_size(px(12.))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .child(t("fill")),
                                                ),
                                        )
                                        .child(self.paint_value_row(cx)),
                                )
                            },
                        )
                        .when(
                            self.selected_shape.is_none() && self.selected_text.is_none(),
                            |el| el.child(self.paint_layer_section(false, cx)),
                        )
                        .child(self.auto_layout_controls(cx))
                        .child(self.constraint_controls(cx))
                        .child(self.size_limit_controls(cx))
                        .child(self.effect_controls(cx))
                        .child(self.export_properties(cx)),
                )
            })
            .when(!self.multi_selection.is_empty(), |el| {
                el.child(self.multi_properties(cx))
            })
            .when(!selected && self.multi_selection.is_empty(), |el| {
                el.child(
                    panels::empty_state(GpuiIcons::LucideSlidersHorizontal, t("inspector-empty"))
                        .debug_selector(|| "inspector-empty".into()),
                )
            })
            .when(self.export.busy || self.export.status.is_some(), |el| {
                el.child(self.export_feedback(cx))
            })
            .child(self.panel_resize_handle(panels::Side::Right, cx))
            .into_any_element()
    }
    pub(in crate::editor) fn geometry_controls(&self, cx: &mut Context<Self>) -> Div {
        let line = self.selected_shape().is_some_and(|s| s.kind.is_line());
        inspector_section(if line { t("endpoints") } else { t("layout") })
            .gap(px(8.))
            .py(px(12.))
            .child(self.alignment_controls(cx))
            .when(line, |el| el.child(property_caption(t("start-point"))))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(self.property_field(1, "X", cx))
                    .child(self.property_field(2, "Y", cx)),
            )
            .when(line, |el| el.child(property_caption(t("end-point"))))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(self.property_field(3, if line { "X" } else { t("width") }, cx))
                    .child(self.property_field(4, if line { "Y" } else { t("height") }, cx))
                    .when(!line, |el| el.child(self.aspect_button(cx))),
            )
            .when(
                self.selected_shape.is_some() || self.selected_text.is_some(),
                |el| {
                    el.child(
                        div()
                            .flex()
                            .child(self.property_field(15, t("rotation"), cx))
                            .child(div().flex_1().min_w_0()),
                    )
                },
            )
            .children(self.layout_position_control(cx))
    }
}
