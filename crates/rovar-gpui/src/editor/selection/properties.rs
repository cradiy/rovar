use super::super::inspector::{hex, number};
use super::*;
use crate::i18n::t;
use crate::scene::artboard::{MAX_SIZE, MIN_SIZE};
use crate::scene::property::Property::*;
use crate::ui::theme::Color;
use rovar_core::editor::FillEdit;

impl Workspace {
    pub(in crate::editor) fn batch_color_supported(&self, cx: &gpui::App) -> bool {
        let ids = self.multi_property_ids(Color);
        !ids.is_empty()
            && ids
                .into_iter()
                .all(|id| self.batch_fill(id, |t| t.read(cx)).is_some())
    }

    pub(in crate::editor) fn multi_picker_color(
        &self,
        cx: &gpui::App,
    ) -> Option<rovar_core::paint::Rgba> {
        self.batch_fill(*self.multi_property_ids(Color).first()?, |t| t.read(cx))
            .map(|p| p.color)
    }

    fn object_value(&self, id: usize, property: Property, cx: &gpui::App) -> Option<String> {
        if property.is_geometry() {
            return self.batch_geometry(id, property).map(number);
        }
        let fill = self.batch_fill(id, |t| t.read(cx))?;
        Some(match property {
            Color if !fill.mixed_color => hex(fill.color),
            Opacity if !fill.mixed_opacity => number(fill.color.a * 100.),
            Color | Opacity => String::new(),
            _ => return None,
        })
    }

    pub(in crate::editor) fn multi_field_value(
        &self,
        property: Property,
        cx: &gpui::App,
    ) -> Option<String> {
        if !(property.is_geometry() || matches!(property, Color | Opacity))
            || (matches!(property, Color | Opacity) && !self.batch_color_supported(cx))
        {
            return None;
        }
        let property_ids = self.multi_property_ids(property);
        let mut values = property_ids
            .iter()
            .map(|id| self.object_value(*id, property, cx));
        let first = values.next()??;
        Some(if values.all(|value| value.as_ref() == Some(&first)) {
            first
        } else {
            String::new()
        })
    }

    pub(in crate::editor) fn multi_can_scrub(&self, property: Property, cx: &gpui::App) -> bool {
        (property.is_geometry() || (property == Opacity && self.batch_color_supported(cx)))
            && !(matches!(property, Width | Height) && self.boolean_result_empty())
            && self.multi_property_ids(property).iter().all(|id| {
                self.object_value(*id, property, cx)
                    .is_some_and(|v| v.parse::<f32>().is_ok())
            })
    }

    fn set_batch_numeric(
        &mut self,
        id: usize,
        property: Property,
        value: f32,
        cx: &mut Context<Self>,
    ) {
        if property.is_geometry() {
            self.set_batch_geometry(id, property, value);
        } else if property == Opacity {
            self.set_multi_fill(id, FillEdit::Opacity(value / 100.), cx);
        }
    }

    fn set_multi_fill(&mut self, id: usize, change: FillEdit, cx: &mut Context<Self>) {
        self.set_batch_fill(id, change, |text, change| {
            text.update(cx, |e, cx| e.apply_batch_style(change, cx))
        });
    }

    pub(in crate::editor) fn edit_multi_field(
        &mut self,
        property: Property,
        value: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        if !(property.is_geometry() || matches!(property, Color | Opacity))
            || (matches!(property, Color | Opacity) && !self.batch_color_supported(cx))
            || (matches!(property, Width | Height) && self.boolean_result_empty())
        {
            return false;
        }
        let before = self.before_batch_property(property, |t| t.read(cx).snapshot());
        if property == Color {
            let value = value.trim().trim_start_matches('#');
            if value.len() != 6 || !value.bytes().all(|c| c.is_ascii_hexdigit()) {
                return false;
            }
            let Ok(color) = u32::from_str_radix(value, 16) else {
                return false;
            };
            for id in self.multi_property_ids(property) {
                self.set_multi_fill(id, FillEdit::Color(rovar_core::paint::rgb(color)), cx);
            }
        } else {
            let Ok(value) = value.trim().parse::<f32>() else {
                return false;
            };
            let (min, max) = multi_limits(property);
            if !value.is_finite() || !(min..=max).contains(&value) {
                return false;
            }
            for id in self.multi_property_ids(property) {
                self.set_batch_numeric(id, property, value, cx);
            }
        }
        if self.batch_changed(&before, cx) {
            self.history.borrow_mut().record(
                before,
                Some(Group::SelectionProperty(
                    self.operation_ids().iter().copied().collect(),
                    property,
                )),
            );
        }
        cx.notify();
        true
    }

    pub(in crate::editor) fn begin_multi_property(
        &mut self,
        property: Property,
        event: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.multi_can_scrub(property, cx) {
            return;
        }
        self.batch_values = self
            .multi_property_ids(property)
            .iter()
            .map(|id| {
                (
                    *id,
                    self.object_value(*id, property, cx)
                        .unwrap()
                        .parse()
                        .unwrap(),
                )
            })
            .collect();
        self.batch_before = self.before_batch_property(property, |t| t.read(cx).snapshot());
        self.begin(
            GestureKind::MultiProperty { property },
            event.position,
            event.button,
            window,
            cx,
        );
    }

    pub(in crate::editor) fn move_multi_property(
        &mut self,
        property: Property,
        delta: f32,
        shift: bool,
        cx: &mut Context<Self>,
    ) {
        if delta.abs() < 3. && !self.batch_changed(&self.batch_before, cx) {
            return;
        }
        let (min, max) = multi_limits(property);
        if self.selected_boolean().is_some() && property.is_geometry() {
            self.restore_batch(&self.batch_before.clone(), cx);
        }
        for (id, original) in self.batch_values.clone() {
            let value = (original + (delta * if shift { 10. } else { 1. }).round()).clamp(min, max);
            self.set_batch_numeric(id, property, value, cx);
        }
        self.sync_fields(cx);
    }

    pub(in crate::editor) fn finish_multi_property(&mut self, cx: &mut Context<Self>) {
        let before = std::mem::take(&mut self.batch_before);
        self.batch_values.clear();
        if self.batch_changed(&before, cx) {
            self.history.borrow_mut().record(before, None);
        }
        self.sync_fields(cx);
    }

    pub(in crate::editor) fn multi_properties(
        &self,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let section = super::super::inspector::inspector_section;
        let mut actions =
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(div().flex_1().text_size(px(12.)).child(crate::i18n::count(
                    "selection-count",
                    self.selection_ids().len(),
                )));
        for (id, glyph, label, delete) in [
            (
                "duplicate-selection",
                GpuiIcons::LucideCopy,
                t("duplicate-hint"),
                false,
            ),
            (
                "delete-selection",
                GpuiIcons::LucideTrash2,
                t("delete-selection"),
                true,
            ),
        ] {
            actions = actions.child(
                div()
                    .id(id)
                    .debug_selector(move || id.into())
                    .size(px(28.))
                    .rounded(px(5.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(Color::Accent.color().opacity(0.1333)))
                    .tooltip(move |_, cx| cx.new(|_| toolbar::ToolTip(label.into())).into())
                    .child(icon(glyph, 15.))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.focus.focus(window, cx);
                        if delete {
                            this.delete_selected(cx);
                        } else {
                            this.duplicate_selection(window, cx);
                        }
                    })),
            );
        }
        div()
            .id("multi-properties")
            .track_scroll(&self.inspector.inspector_scroll)
            .debug_selector(|| "multi-properties".into())
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .child(div().p(px(14.)).flex_shrink_0().child(actions))
            .child(self.auto_layout_controls(cx))
            .child(self.variant_controls(cx))
            .children(self.composition_controls(cx))
            .child(self.constraint_controls(cx))
            .child(self.size_limit_controls(cx))
            .child(
                div()
                    .px(px(14.))
                    .pb(px(10.))
                    .flex_shrink_0()
                    .child(self.alignment_controls(cx)),
            )
            .child(
                section(t("position-canvas")).child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(self.property_field(1, "X", cx))
                        .child(self.property_field(2, "Y", cx)),
                ),
            )
            .child(
                section(t("object-dimensions"))
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(self.property_field(3, t("width"), cx))
                            .child(self.property_field(4, t("height"), cx)),
                    )
                    .children(self.layout_position_control(cx)),
            )
            .child(self.appearance_controls(cx))
            .when(self.batch_color_supported(cx), |el| {
                el.child(section(t("color")).child(self.paint_value_row(cx)))
            })
            .children(self.batch_stroke_controls(cx))
            .child(self.effect_controls(cx))
            .child(self.export_properties(cx))
    }
}

fn multi_limits(property: Property) -> (f32, f32) {
    match property {
        X | Y => (-1_000_000., 1_000_000.),
        Width | Height => (MIN_SIZE, MAX_SIZE),
        _ => (0., 100.),
    }
}
