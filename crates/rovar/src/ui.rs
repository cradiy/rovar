pub(crate) mod icons;
mod menu;
pub mod panels;
mod touch;
use crate::app::App;
pub(crate) use menu::Choices;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
pub use menu::NativeMenu;
#[cfg(any(target_os = "android", target_family = "wasm"))]
pub(crate) use menu::server_action;
pub use menu::{ContextKind, Menu, menu_button, shortcut_label};
use rovar_i18n::t;
use solor::{
    Context, Div, Rgba, Signal, Styled, component, div, layout::Origin, pointer::PointerEvent, px,
    rgb, rgba, style::BoxShadow, svg, text, text::TextInputState,
};
use std::{cell::Cell, rc::Rc, time::Duration};
pub(crate) use touch::{long_press_menu, on_long_press, schedule_long_press};

#[derive(Default)]
pub struct DoubleClick<T>(Cell<Option<(solor::Instant, T, rovar_core::geometry::Point)>>);

impl<T: PartialEq> DoubleClick<T> {
    pub fn clear(&self) {
        self.0.set(None);
    }

    pub fn press_at(&self, id: T, at: Origin) -> bool {
        self.press(id, rovar_core::geometry::point(at.x.get(), at.y.get()))
    }

    pub fn press(&self, id: T, at: rovar_core::geometry::Point) -> bool {
        let now = solor::Instant::now();
        let double = self.0.take().is_some_and(|(time, last, p)| {
            let d = at - p;
            last == id
                && now.duration_since(time) < Duration::from_millis(400)
                && d.x.hypot(d.y) < 5.
        });
        self.0.set((!double).then_some((now, id, at)));
        double
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    dark: bool,
    pub workspace: Rgba,
    pub panel: Rgba,
    pub glass: Rgba,
    pub input: Rgba,
    pub surface: Rgba,
    pub border: Rgba,
    pub muted: Rgba,
    pub text: Rgba,
    pub accent: Rgba,
    pub selected: Rgba,
    pub on_selected: Rgba,
    pub on_accent: Rgba,
    pub hover: Rgba,
    pub grid: Rgba,
    pub component: Rgba,
    pub guide: Rgba,
    pub danger: Rgba,
    pub warning: Rgba,
    pub success: Rgba,
    pub danger_surface: Rgba,
    pub overlay: Rgba,
}

impl Palette {
    pub fn new(dark: bool) -> Self {
        let color = |a, b| rgb(if dark { a } else { b });
        Self {
            dark,
            workspace: color(0x15171c, 0xe9eaf0),
            panel: color(0x1d2026, 0xfafafd),
            glass: rgba(if dark { 0x20202acc } else { 0xf8f8fce8 }),
            input: color(0x282b33, 0xedeef4),
            surface: color(0x25252e, 0xffffff),
            border: color(0x30343d, 0xd5d7e0),
            muted: color(0x959ba9, 0x686e80),
            text: color(0xdde0e8, 0x252734),
            accent: color(0xb4a2ee, 0x7250bd),
            selected: color(0x353044, 0xe6dff5),
            on_selected: color(0xdad1f5, 0x5c3e9e),
            on_accent: color(0x171321, 0xffffff),
            hover: color(0x30333d, 0xe1e3ec),
            grid: color(0x2b2e36, 0xc3c6d0),
            component: color(0xf28bd9, 0x9b3287),
            guide: color(0xff4466, 0xd21f4a),
            danger: color(0xff877b, 0xbb302d),
            warning: color(0xf4b860, 0x986017),
            success: color(0x66d2a0, 0x16835c),
            danger_surface: color(0x823f49, 0xf6dcdc),
            overlay: rgba(if dark { 0x00000066 } else { 0x15182840 }),
        }
    }
}

impl solor_widgets::WidgetTheme for Palette {
    fn mode(&self) -> solor_widgets::ThemeMode {
        if self.dark {
            solor_widgets::ThemeMode::Dark
        } else {
            solor_widgets::ThemeMode::Light
        }
    }

    fn palette(&self) -> solor_widgets::ThemePalette {
        solor_widgets::ThemePalette {
            canvas: self.workspace,
            surface: self.panel,
            surface_raised: self.surface,
            surface_sunken: self.input,
            foreground: self.text,
            foreground_secondary: self.muted,
            foreground_muted: self.muted,
            foreground_disabled: alpha(self.muted, 158),
            border: self.border,
            border_strong: self.muted,
            divider: self.border,
            primary: self.accent,
            on_primary: self.on_accent,
            primary_subtle: self.selected,
            accent: self.accent,
            on_accent: self.on_accent,
            focus_ring: self.accent,
            selection: self.selected,
            on_selection: self.text,
            ..Default::default()
        }
    }

    fn tooltip_style(&self, spec: solor_widgets::TooltipSpec<'_>) -> solor_widgets::TooltipStyle {
        let mut style =
            solor_widgets::TooltipStyle::from_palette(self.palette(), self.mode(), spec);
        style.padding.top = px(7.);
        style.padding.bottom = px(7.);
        style.radius = px(7.);
        style.gap = px(6.);
        style.bg = self.input.into();
        style.border_color = self.border;
        style.text_color = self.text;
        style.font_size = px(12.);
        style.shortcut_color = self.text;
        style.shortcut_font_size = style.font_size;
        style
    }
}

pub fn alpha(color: Rgba, alpha: u8) -> Rgba {
    Rgba { alpha, ..color }
}

pub fn show(visible: bool) -> solor::style::Display {
    if visible {
        solor::style::Display::Block
    } else {
        solor::style::Display::None
    }
}

pub fn floating_layer() -> Div {
    div()
        .absolute()
        .inset(px(0.))
        .pointer_events(solor::style::PointerEvents::None)
}

pub fn floating_shadow() -> Rc<[BoxShadow]> {
    let color = rgba(0x0000001a);
    Rc::from([
        BoxShadow::new(px(0.), px(10.), color)
            .blur(px(15.))
            .spread(px(-3.)),
        BoxShadow::new(px(0.), px(4.), color)
            .blur(px(6.))
            .spread(px(-4.)),
    ])
}

pub fn drag_origin(event: &PointerEvent, start: Origin) -> Origin {
    let origin = event.bounds().origin;
    let at = event.sample.position;
    Origin {
        x: origin.x + at.x - start.x,
        y: origin.y + at.y - start.y - px(crate::chrome::HEIGHT),
    }
}

pub fn drag_preview(position: Signal<Option<Origin>>) -> Div {
    div()
        .absolute()
        .pointer_events(solor::style::PointerEvents::None)
        .display(position.map(|p| show(p.is_some())))
        .left(position.map(|p| p.unwrap_or_default().x))
        .top(position.map(|p| p.unwrap_or_default().y))
        .shadow(floating_shadow())
}

pub fn row() -> Div {
    div().flex_row().items_center()
}

pub fn floating_toolbar(c: Palette, radius: f32, tools: Div) -> Div {
    // Paint the full surface, including the space around the buttons.
    let tools = tools
        .gap(px(6.))
        .rounded(px(radius))
        .border(px(1.))
        .border_color(c.border)
        .on_pointer_down(|_, _| Ok(()));
    let glass = solor_effects::LiquidGlass::regular()
        .dark(c.dark)
        .tint(c.glass)
        .radius(px(radius))
        .bevel(px(12.))
        .frost(0.88)
        .refraction(px(3.))
        .dispersion(0.)
        .rim_light(0.24)
        .apply(tools)
        .w_auto()
        .h_auto();
    div()
        .absolute()
        .inset_x(px(0.))
        .flex_row()
        .justify_center()
        .pointer_events(solor::style::PointerEvents::None)
        .child(glass)
}

pub fn center() -> Div {
    row().justify_center()
}
pub fn icon(source: impl Into<solor_icons::IconSource>, size: f32) -> solor_icons::Icon {
    solor_icons::icon(source).size(px(size))
}

pub fn hint(
    label: impl Into<solor::style::Property<solor::SharedString>>,
    target: impl solor::IntoElement,
) -> solor_widgets::Tooltip {
    // A hint above the next row must leave its controls clickable.
    solor_widgets::Tooltip::new(label, target)
        .hide_delay(Duration::ZERO)
        .decorate(|bubble, _| bubble.inert(true))
}

pub fn wide_hint(
    label: impl Into<solor::style::Property<solor::SharedString>>,
    target: Div,
) -> Div {
    div()
        .flex_1()
        .min_w(px(0.))
        .items_stretch()
        .child(hint(label, target.w_full()))
}

pub fn button(
    cx: &mut Context<'_>,
    colors: Palette,
    source: impl Into<solor_icons::IconSource>,
    size: f32,
) -> Div {
    let hover = cx.signal(false);
    center()
        .size(px(30.))
        .rounded(px(7.))
        .cursor_pointer()
        .flex_shrink(0.)
        .bg(hover.map(move |active| if *active { colors.hover } else { rgba(0) }))
        .on_hover(move |active, cx| cx.set(hover, active))
        .child(icon(source, size))
}

pub fn empty(colors: Palette, glyph: solor::EmbeddedSvg, label: &'static str) -> Div {
    div()
        .flex_1()
        .items_stretch()
        .justify_center()
        .items_center()
        .gap(px(16.))
        .px(px(12.))
        .child(
            center()
                .size(px(52.))
                .rounded(px(18.))
                .bg(alpha(colors.accent, 18))
                .text_color(colors.accent)
                .child(icon(glyph, 20.)),
        )
        .child(
            text(label)
                .max_w(px(198.))
                .text_center()
                .text_color(colors.muted)
                .line_height(px(20.)),
        )
}

pub fn popup(c: Palette) -> Div {
    div()
        .items_stretch()
        .max_w(solor::percent(100.))
        .max_h(solor::percent(94.))
        .overflow_y_scroll()
        .bg(c.panel)
        .rounded(px(12.))
        .border(px(1.))
        .border_color(c.border)
        .shadow(Rc::<[_]>::from([BoxShadow::new(
            px(0.),
            px(8.),
            rgba(0x00000038),
        )
        .blur(px(24.))]))
        .text_color(c.text)
        .text_size(px(12.))
}

pub fn dialog(app: App, open: Signal<bool>, width: f32) -> solor_widgets::Dialog {
    let c = app.colors;
    solor_widgets::Dialog::new(open)
        .width(px(width))
        .show_close_button(false)
        .close_on_backdrop(true)
        .confirm_on_enter(false)
        .style_with(move |style| {
            style.backdrop_bg = c.overlay.into();
            style.surface_bg = c.panel.into();
            style.surface_radius = px(14.);
            style.surface_padding = solor::Edges::all(px(20.));
            style.surface_border_width = px(1.);
            style.surface_border_color = alpha(c.text, 32);
            style.surface_gap = px(16.);
            style.title_size = px(15.);
            style.title_color = c.text;
            style.title_weight = 400;
            style.body_color = c.text;
            style.body_padding = solor::Edges::all(px(0.));
            style.focus_ring = Default::default();
        })
        .on_close(move |cx| cx.focus(app.focus))
}

pub fn dialog_actions(
    app: App,
    cx: &mut Context<'_>,
    open: Signal<bool>,
    label: &'static str,
    delete: bool,
    confirm: impl Fn(&mut Context<'_>) -> anyhow::Result<()> + 'static,
) -> Div {
    dialog_choices(
        app,
        cx,
        ("cancel", move |cx: &mut Context<'_>| {
            cx.set(open, false)?;
            cx.focus(app.focus)
        }),
        (label, confirm),
        delete,
    )
}

pub fn dialog_button(label: &'static str) -> Div {
    dialog_button_text(t(label))
}

pub fn dialog_button_text(label: impl Into<solor::TextContent>) -> Div {
    center()
        .flex_shrink(0.)
        .h(px(32.))
        .px(px(14.))
        .rounded(px(7.))
        .cursor_pointer()
        .text_size(px(12.))
        .child(text(label).whitespace_nowrap())
}

pub fn dialog_choices(
    app: App,
    cx: &mut Context<'_>,
    (secondary, cancel): (
        &'static str,
        impl Fn(&mut Context<'_>) -> anyhow::Result<()> + 'static,
    ),
    (label, confirm): (
        &'static str,
        impl Fn(&mut Context<'_>) -> anyhow::Result<()> + 'static,
    ),
    delete: bool,
) -> Div {
    let c = app.colors;
    let cancel_hover = cx.signal(false);
    let button = |label| {
        dialog_button(label).when(app.home.mobile(), |button| {
            button
                .h(px(44.))
                .text_size(px(14.))
                .when(app.home.is_phone(), |b| b.rounded(px(22.)))
        })
    };
    row()
        .flex_shrink(0.)
        .justify_end()
        .gap(px(8.))
        .child(
            button(secondary)
                .text_color(c.text)
                .bg(cancel_hover.map(move |hover| if *hover { c.hover } else { c.input }))
                .on_hover(move |hover, cx| cx.set(cancel_hover, hover))
                .on_click(cancel),
        )
        .child(
            button(label)
                .bg(if delete { c.danger_surface } else { c.accent })
                .text_color(if delete { c.text } else { c.on_accent })
                .on_click(confirm),
        )
}

pub fn segment(
    cx: &mut Context<'_>,
    c: Palette,
    active: solor::Signal<bool>,
    glyph: Option<solor::EmbeddedSvg>,
    label: &'static str,
) -> Div {
    let hover = cx.signal(false);
    let background = cx
        .derived(move |r| {
            Ok(if *r.read(active)? {
                c.selected
            } else if *r.read(hover)? {
                c.hover
            } else {
                rgba(0)
            })
        })
        .expect("active section");
    center()
        .h(px(32.))
        .flex_1()
        .rounded(px(9.))
        .gap(px(6.))
        .cursor_pointer()
        .border(px(1.))
        .border_color(active.map(move |v| if *v { alpha(c.accent, 54) } else { rgba(0) }))
        .bg(background)
        .on_hover(move |v, cx| cx.set(hover, v))
        .text_color(active.map(move |v| if *v { c.accent } else { c.muted }))
        .font_weight(500)
        .when_some(glyph, |node, glyph| node.child(icon(glyph, 14.)))
        .child(text(label))
}

pub fn loading(colors: Palette, cx: &mut Context<'_>) -> Div {
    use rovar_core::loading::MOTION;
    use solor::style::Transform;
    let motion = &*MOTION;
    let progress = cx.signal((0., 0.));
    let mut start = None;
    let mut mark = div().relative().size(px(128.)).on_frame(move |now, cx| {
        let elapsed = (now - *start.get_or_insert(now)).as_secs_f32() * 1000.;
        let intro = motion.intro_ms as f32;
        let phase = if elapsed < intro {
            motion.progress(0, elapsed / intro)
        } else {
            motion.progress(1, ((elapsed - intro) / motion.rotation_ms as f32).fract())
        };
        cx.set(progress, phase)
    });
    let width = motion.mark_width;
    let height = width * 710. / 740.;
    for piece in &motion.pieces {
        mark = mark.child(
            svg(format!("loading/{}", piece.name))
                .preserve_colors()
                .absolute()
                .w(px(width))
                .h(px(height))
                .left(px((128. - width) / 2.))
                .top(px((128. - height) / 2.))
                .transform(progress.map(move |&(spread, orbit)| {
                    let pose = piece.pose(spread, orbit);
                    Rc::<[Transform]>::from([
                        Transform::Translate(px(pose.x).into(), px(pose.y).into()),
                        Transform::RotateDegrees(pose.turn.to_degrees()),
                        Transform::Scale(pose.scale, pose.scale),
                    ])
                })),
        );
    }
    div()
        .flex_1()
        .justify_center()
        .items_center()
        .gap(px(14.))
        .bg(colors.panel)
        .child(mark)
        .child(
            text(t("loading"))
                .text_size(px(12.))
                .text_color(colors.muted),
        )
}

pub fn error(key: &str, reason: impl std::fmt::Display) -> String {
    log::warn!("{key}: {reason:#}");
    rovar_i18n::message(key, &[("error", reason.to_string())])
}

pub fn spinner(c: Palette, label: &'static str) -> solor_widgets::Progress {
    solor_widgets::Progress::new(None::<f32>)
        .shape(solor_widgets::ProgressShape::Ring)
        .show_value(false)
        .accessible_label(label)
        .style_with(move |style, _| {
            style.graphic_width = px(16.).into();
            style.graphic_height = px(16.).into();
            style.thickness = px(2.);
            style.track_color = alpha(c.accent, 42);
            style.fill_color = c.accent;
        })
}

pub fn notice(c: Palette) -> Div {
    row()
        .gap(px(10.))
        .px(px(12.))
        .py(px(8.))
        .bg(c.panel)
        .border(px(1.))
        .border_color(alpha(c.accent, 40))
        .rounded(px(8.))
        .text_color(c.text)
        .text_size(px(12.))
}

pub fn overlay(app: App) -> Div {
    let c = app.colors;
    floating_layer()
        .items_center()
        .justify_end()
        .gap(px(8.))
        .px(px(16.))
        .pb(px(88.))
        .child(
            notice(c)
                .display(app.state.map(|s| {
                    show(
                        s.tab()
                            .is_some_and(|tab| tab.exported.is_some() || tab.exporting),
                    )
                }))
                .child(text(app.state.map(|s| {
                    solor::SharedString::from(s.tab().map_or_else(String::new, |tab| {
                        if tab.exporting {
                            t("export-progress").to_owned()
                        } else {
                            tab.exported.map_or_else(String::new, |(_, n)| {
                                rovar_i18n::count("export-complete", n)
                            })
                        }
                    }))
                }))),
        )
}

pub fn error_banner(app: App) -> Div {
    row()
        .display(app.error.map(|s| show(!s.is_empty())))
        .bg(app.colors.danger_surface)
        .flex_shrink(0.)
        .gap(px(12.))
        .px(px(24.))
        .py(px(8.))
        .text_size(px(12.))
        .child(div().flex_1().min_w(px(0.)).child(
            text(app.error.map(|s| solor::SharedString::from(s.clone()))).line_height(px(18.)),
        ))
        .child(
            center()
                .size(px(22.))
                .flex_shrink(0.)
                .cursor_pointer()
                .child(icon(icons::X, 14.))
                .on_click(move |cx| cx.set(app.error, String::new())),
        )
}

pub fn input_style(style: &mut solor_widgets::InputStyle, c: Palette) {
    style.bg = rgba(0).into();
    style.border_width = px(0.);
    style.height = px(30.).into();
    style.min_height = px(0.).into();
    style.min_width = px(0.).into();
    style.font_size = px(12.);
    style.line_height = px(18.);
    style.text_color = c.text;
    style.placeholder_color = c.muted;
    style.caret_color = c.accent;
    style.focus_ring = Default::default();
    style.selection_bg = alpha(c.accent, 81);
    style.padding = Default::default();
    style.shadows = Default::default();
}

pub fn text_input(app: App, draft: Signal<TextInputState>) -> solor_widgets::TextInput {
    solor_widgets::TextInput::new(draft)
        .full_width(true)
        .on_focus(move |cx| cx.set(app.typing, true))
        .on_blur(move |cx| cx.set(app.typing, false))
        .style_with(move |style, _| input_style(style, app.colors))
}

pub fn input_frame(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let focused = cx.signal(false);
    row()
        .min_w(px(0.))
        .h(px(32.))
        .rounded(px(8.))
        .bg(c.input)
        .border(px(1.))
        .border_color(focused.map(move |f| if *f { c.accent } else { c.border }))
        .on_focus_within(move |v, cx| cx.set(focused, v))
}

pub fn framed_input(app: App, input: solor_widgets::TextInput) -> Div {
    div().items_stretch().child(component(move |cx| {
        input_frame(app, cx)
            .px(px(9.))
            .child(div().flex_1().min_w(px(0.)).child(input))
    }))
}

pub fn search_input(app: App, input: solor_widgets::TextInput) -> Div {
    #[cfg(target_os = "android")]
    let input = input
        .submit_action(solor::text::TextInputAction::Search)
        .on_submit(move |_, cx| cx.focus(app.focus));
    row()
        .gap(px(8.))
        .px(px(10.))
        .h(px(32.))
        .rounded(px(8.))
        .text_color(app.colors.muted)
        .child(icon(icons::SEARCH, 13.))
        .child(div().flex_1().min_w(px(0.)).child(input))
}
