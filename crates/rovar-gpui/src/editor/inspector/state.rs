//! Persistent inspector controls and the subscriptions that bind them to the editor.

use super::*;

pub(in crate::editor) struct State {
    pub action_target: Option<usize>,
    pub action_key: Option<(
        usize,
        crate::scene::presentation::Trigger,
        usize,
        crate::scene::presentation::property::Property,
    )>,
    pub theme_dark: bool,
    pub effects: super::effects::Controls,
    pub(super) batch_stroke: Option<super::batch_stroke::Controls>,
    pub gradient_menu: Entity<uic::components::dropdown::DropdownState>,
    pub blend_menu: Entity<uic::components::dropdown::DropdownState>,
    pub stroke_editing: bool,
    pub paint_stops: [usize; 2],
    pub paint_object: Option<usize>,
    pub paint_page: String,
    pub paint_layers: [usize; 2],
    pub paint_row_owner: Option<(String, usize)>,
    pub(super) paint_rows: Vec<super::paint_rows::RowInput>,
    pub(super) row_scrub: Option<super::paint_rows::Key>,
    pub paint_popovers: [Entity<uic::components::popover::PopoverState>; 3],
    pub inspector_scroll: gpui::ScrollHandle,
    pub fields: Vec<Entity<TextInput>>,
    pub name_scroll: Rc<Cell<Pixels>>,
    pub pending: Vec<(usize, gpui::SharedString)>,
    pub invalid: [bool; PROPERTY_COUNT * PROPERTY_SURFACES],
    pub active_stop: usize,
    pub gradient_stop_scroll: gpui::ScrollHandle,
    pub(super) gradient_popup_layout: Rc<Cell<Option<super::paint::GradientPopupLayout>>>,
    pub picker: Entity<ColorPickerState>,
    pub alpha_picker: Entity<ColorPickerState>,
    pub background_picker: Entity<ColorPickerState>,
    pub font_picker: Entity<font_picker::FontPicker>,
    _subscriptions: Vec<Subscription>,
}

impl State {
    pub fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let fields: Vec<_> = (0..PROPERTY_COUNT * PROPERTY_SURFACES)
            .map(|_| cx.new(TextInput::new))
            .collect();
        fields[0].update(cx, |input, cx| {
            input.set_appearance(
                uic::components::input::InputAppearance {
                    caret_height: px(16.),
                    ..crate::ui::theme::input_appearance()
                },
                cx,
            )
        });
        let paint_popovers = std::array::from_fn(|_| {
            cx.new(|cx| uic::components::popover::PopoverState::new(window, cx))
        });
        let picker = cx.new(|cx| ColorPickerState::new(rgb(0xffffff), cx));
        let alpha_picker = cx.new(|cx| ColorPickerState::new(rgb(0xffffff), cx));
        let background_picker = cx.new(|cx| ColorPickerState::new(rgb(0xffe066), cx));
        let mut subscriptions = Vec::new();
        subscriptions.push(cx.observe(&fields[0], |_, _, cx| cx.notify()));
        for (index, popover) in paint_popovers.iter().enumerate() {
            subscriptions.push(cx.subscribe_in(
                popover,
                window,
                move |this, _, event: &uic::components::popover::PopoverEvent, window, cx| {
                    if *event == uic::components::popover::PopoverEvent::Opened {
                        this.inspector.gradient_popup_layout.set(None);
                        for (other, popover) in this.inspector.paint_popovers.iter().enumerate() {
                            if other == index {
                                continue;
                            }
                            popover.update(cx, |state, cx| {
                                state.dismiss(
                                    uic::components::popover::PopoverDismissReason::Programmatic,
                                    false,
                                    window,
                                    cx,
                                )
                            });
                        }
                        if this.action_paint().is_some() {
                            this.sync_fields(cx);
                        } else if this.selected_shape.is_some() && index < 2 {
                            this.activate_paint(index == 1, cx);
                        }
                    }
                    cx.notify();
                },
            ));
        }
        let font_picker = cx.new(|cx| font_picker::FontPicker::new(window, cx));
        subscriptions.push(cx.subscribe(
            &font_picker,
            |this, _, event: &font_picker::FontChosen, cx| {
                this.history.borrow_mut().break_group();
                if matches!(
                    this.inspector_action().map(|a| a.2),
                    Some(crate::scene::presentation::property::Property::FontFamily(
                        _
                    ))
                ) {
                    this.edit_action_property(
                        crate::scene::presentation::property::Property::FontFamily(
                            event.0.to_string(),
                        ),
                        false,
                        cx,
                    );
                    return;
                }
                if let Some(text) = this.selected_text_mut() {
                    text.editor.update(cx, |editor, cx| {
                        editor.apply_style(StyleChange::Family(event.0.clone().into()), cx)
                    });
                    cx.notify();
                }
            },
        ));
        for (index, field) in fields.iter().enumerate() {
            subscriptions.push(cx.subscribe(field, move |this, _, event: &InputEvent, cx| {
                this.edit_field(index, event, cx);
            }));
            let focus = field.read(cx).focus_handle(cx);
            subscriptions.push(cx.on_blur(&focus, window, move |this, _, cx| {
                this.history.borrow_mut().break_group();
                this.sync_input_field(index, cx);
            }));
        }
        for (state, alpha_only) in [(&picker, false), (&alpha_picker, true)] {
            subscriptions.push(cx.subscribe(
                state,
                move |this, _, event: &ColorPickerEvent, cx| {
                    let (ColorPickerEvent::Preview(color) | ColorPickerEvent::Commit(color)) =
                        *event;
                    let color = crate::scene::paint::from_color(color);
                    if this.action_paint().is_some() {
                        let stop = this.inspector.active_stop;
                        this.edit_action_paint(
                            |board| {
                                if let Some(target) = board.editable_color_mut(stop) {
                                    if alpha_only {
                                        target.a = color.a;
                                    } else {
                                        target.r = color.r;
                                        target.g = color.g;
                                        target.b = color.b;
                                    }
                                }
                            },
                            cx,
                        );
                        if matches!(event, ColorPickerEvent::Commit(_)) {
                            this.history.borrow_mut().break_group();
                        }
                        this.sync_fields(cx);
                        return;
                    }
                    if !this.multi_selection.is_empty() {
                        let index = if alpha_only { 6 } else { 5 };
                        let value = if alpha_only {
                            inspector::number(color.a * 100.)
                        } else {
                            inspector::hex(color)
                        };
                        this.edit_multi_field(
                            if alpha_only {
                                Property::Opacity
                            } else {
                                Property::Color
                            },
                            &value,
                            cx,
                        );
                        if matches!(event, ColorPickerEvent::Commit(_)) {
                            this.history.borrow_mut().break_group();
                        }
                        this.sync_field(index, cx);
                        if let Some(color) = this.multi_picker_color(cx) {
                            this.sync_picker(color, cx);
                        }
                        return;
                    }
                    let stop = this.inspector.active_stop;
                    let target = this.selected_text.or(this.selected_shape).or(this.selected);
                    if let Some(id) = target {
                        this.history
                            .borrow_mut()
                            .set_scope(Group::Color(id, stop), true);
                    }
                    let alpha_key = alpha_only
                        .then(|| {
                            this.simple_paint_opacity_key(
                                if this.selected_shape.is_some() && this.inspector.stroke_editing {
                                    17
                                } else {
                                    6
                                },
                            )
                        })
                        .flatten();
                    if let Some(key) = alpha_key {
                        this.edit_paint_layer_opacity(key, &number(color.a * 100.));
                    } else if this.selected_text.is_some() {
                        this.change_text_color(color, alpha_only, cx);
                    } else if this.selected_shape.is_some() {
                        let stroke = this.inspector.stroke_editing;
                        this.edit_shape_paint(|shape| {
                            if let Some(target) = shape.paint_color_mut(stop, stroke) {
                                if alpha_only {
                                    target.a = color.a;
                                } else {
                                    target.r = color.r;
                                    target.g = color.g;
                                    target.b = color.b;
                                }
                            }
                        });
                    } else {
                        this.edit_board_paint(None, |board| {
                            if let Some(target) = board.editable_color_mut(stop) {
                                if alpha_only {
                                    target.a = color.a;
                                } else {
                                    target.r = color.r;
                                    target.g = color.g;
                                    target.b = color.b;
                                }
                            }
                        });
                    }
                    this.history.borrow_mut().clear_scope();
                    if matches!(event, ColorPickerEvent::Commit(_)) {
                        this.history.borrow_mut().break_group();
                    }
                    this.sync_field(
                        if this.selected_shape.is_some() && this.inspector.stroke_editing {
                            if alpha_only { 17 } else { 16 }
                        } else {
                            if alpha_only { 6 } else { 5 }
                        },
                        cx,
                    );
                    this.sync_picker(color, cx);
                    cx.notify();
                },
            ));
        }
        subscriptions.push(cx.subscribe(
            &background_picker,
            |this, _, event: &ColorPickerEvent, cx| {
                if !this.inspector.paint_popovers[2].read(cx).is_open() {
                    return;
                }
                let (ColorPickerEvent::Preview(color) | ColorPickerEvent::Commit(color)) = *event;
                let color = crate::scene::paint::from_color(color);
                if let Some(text) = this.selected_text() {
                    text.editor.update(cx, |editor, cx| {
                        editor.apply_style(StyleChange::Background(Some(color)), cx)
                    });
                }
                if matches!(event, ColorPickerEvent::Commit(_)) {
                    this.history.borrow_mut().break_group();
                }
                this.sync_field(22, cx);
                this.sync_field(23, cx);
                cx.notify();
            },
        ));
        Self {
            action_target: None,
            action_key: None,
            theme_dark: crate::ui::theme::is_dark(),
            effects: Default::default(),
            batch_stroke: None,
            gradient_menu: cx.new(|cx| uic::components::dropdown::DropdownState::new(window, cx)),
            blend_menu: cx.new(|cx| uic::components::dropdown::DropdownState::new(window, cx)),
            name_scroll: Rc::new(Cell::new(px(0.))),
            stroke_editing: false,
            paint_stops: [0; 2],
            paint_object: None,
            paint_page: String::new(),
            paint_layers: [0; 2],
            paint_row_owner: None,
            paint_rows: Vec::new(),
            row_scrub: None,
            paint_popovers,
            inspector_scroll: Default::default(),
            fields,
            pending: Vec::new(),
            invalid: [false; PROPERTY_COUNT * PROPERTY_SURFACES],
            active_stop: 0,
            gradient_stop_scroll: gpui::ScrollHandle::default(),
            gradient_popup_layout: Rc::new(Cell::new(None)),
            picker,
            alpha_picker,
            background_picker,
            font_picker,
            _subscriptions: subscriptions,
        }
    }
}
