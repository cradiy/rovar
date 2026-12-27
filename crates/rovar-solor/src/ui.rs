mod icons;
mod menu;
use crate::app::App;
pub use icons::Icons;
pub use menu::{Menu, context_menu, menu_button};
use rovar_i18n::{Language, t};
use solor::{
    Context, Div, Rgba, Signal, Styled, Svg, component, div, px, rgb, rgba, style::BoxShadow, svg,
    text, text::TextInputState,
};
use std::rc::Rc;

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
    pub on_accent: Rgba,
    pub hover: Rgba,
    pub grid: Rgba,
    pub danger: Rgba,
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
            on_accent: color(0x171321, 0xffffff),
            hover: color(0x30333d, 0xe1e3ec),
            grid: color(0x2b2e36, 0xc3c6d0),
            danger: color(0xff877b, 0xbb302d),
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

pub fn row() -> Div {
    div().flex_row().items_center()
}
pub fn center() -> Div {
    row().justify_center()
}
pub fn icon(name: impl Into<solor::SvgSource>, size: f32) -> Svg {
    svg(name).size(px(size)).flex_shrink(0.)
}

pub fn button(
    cx: &mut Context<'_>,
    colors: Palette,
    name: impl Into<solor::SvgSource>,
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
        .child(icon(name, size))
}

pub fn empty(colors: Palette, name: &'static str, label: &'static str) -> Div {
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
                .child(icon(name, 20.)),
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

pub fn sidebar(app: App, width: f32) -> Div {
    let c = app.colors;
    div()
        .absolute()
        .top(px(14.))
        .bottom(px(18.))
        .w(px(width))
        .items_stretch()
        .border(px(1.))
        .border_color(alpha(c.text, 72))
        .rounded(px(20.))
        .p(px(8.))
        .bg(alpha(c.panel, 245))
        .backdrop_blur(px(32.))
        .overflow_hidden()
        .on_pointer_down(|_, _| Ok(()))
}

pub fn segment(
    cx: &mut Context<'_>,
    c: Palette,
    active: solor::Signal<bool>,
    name: &'static str,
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
        .when(!name.is_empty(), |node| node.child(icon(name, 14.)))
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

pub fn overlay(app: App) -> Div {
    let c = app.colors;
    floating_layer()
        .items_center()
        .justify_end()
        .px(px(16.))
        .pb(px(88.))
        .child(
            row()
                .display(app.error.map(|s| show(!s.is_empty())))
                .max_w(solor::percent(100.))
                .gap(px(12.))
                .p(px(12.))
                .bg(c.panel)
                .border(px(1.))
                .border_color(c.border)
                .rounded(px(10.))
                .child(
                    text(app.error.map(|s| solor::SharedString::from(s.clone())))
                        .min_w(px(0.))
                        .max_w(px(550.)),
                )
                .child(
                    center()
                        .size(px(24.))
                        .flex_shrink(0.)
                        .cursor_pointer()
                        .child(icon("x", 16.))
                        .on_click(move |cx| cx.set(app.error, String::new())),
                ),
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

pub fn search_input(
    app: App,
    draft: Signal<TextInputState>,
    hint: &'static str,
    change: impl Fn(&mut Context<'_>) -> anyhow::Result<()> + 'static,
) -> Div {
    row()
        .gap(px(8.))
        .px(px(10.))
        .h(px(32.))
        .rounded(px(8.))
        .text_color(app.colors.muted)
        .child(icon("search", 13.))
        .child(
            div().flex_1().min_w(px(0.)).child(
                text_input(app, draft)
                    .placeholder(hint)
                    .on_change(move |_, cx| change(cx)),
            ),
        )
}

pub fn settings(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    let config = &cx.read(app.state).expect("preferences").library.config;
    let theme = config["theme"].as_str().unwrap_or("system");
    let mut sections = div()
        .items_stretch()
        .gap(px(34.))
        .w_full()
        .max_w(px(720.))
        .pt(px(68.));
    let mut sidebar = div()
        .w(px(238.))
        .items_stretch()
        .bg(c.panel)
        .p(px(18.))
        .gap(px(12.));
    let mut language = row().gap(px(8.));
    let mut appearance = row().gap(px(8.));
    let choice = |active, label: &'static str| {
        center()
            .flex_shrink(0.)
            .h(px(34.))
            .px(px(14.))
            .rounded(px(8.))
            .cursor_pointer()
            .text_color(if active { c.accent } else { c.muted })
            .bg(if active { c.selected } else { c.input })
            .child(text(label).whitespace_nowrap())
    };
    for lang in Language::available() {
        language = language.child(
            choice(rovar_i18n::preference() == lang, lang.label()).on_click(move |cx| {
                rovar_i18n::set_language(lang);
                app.preference(cx, "language", lang.id())
            }),
        );
    }
    for (id, key) in [
        ("system", "theme-system"),
        ("light", "theme-light"),
        ("dark", "theme-dark"),
    ] {
        appearance = appearance
            .child(choice(theme == id, t(key)).on_click(move |cx| app.preference(cx, "theme", id)));
    }
    let scroll = solor::ScrollHandle::new();
    for (i, (name, title, label, controls)) in [
        ("settings", "settings-general", "language", language),
        (
            "palette",
            "settings-appearance",
            "settings-theme",
            appearance,
        ),
        (
            "box",
            "settings-about",
            "settings-about-description",
            row().child(text(format!("Rovar {}", env!("CARGO_PKG_VERSION")))),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let handle = scroll.clone();
        sidebar = sidebar.child(
            row()
                .h(px(38.))
                .gap(px(10.))
                .cursor_pointer()
                .child(icon(name, 16.))
                .child(text(t(title)))
                .on_click(move |_| {
                    handle.scroll_to_offset(solor::layout::Origin {
                        x: px(0.),
                        y: px(i as f32 * 180.),
                    })
                }),
        );
        sections = sections.child(
            div()
                .h(px(146.))
                .flex_shrink(0.)
                .gap(px(20.))
                .items_stretch()
                .child(text(t(title)).text_size(px(20.)).font_weight(600))
                .child(
                    row()
                        .justify_between()
                        .bg(c.panel)
                        .p(px(22.))
                        .rounded(px(14.))
                        .border(px(1.))
                        .border_color(c.border)
                        .child(text(t(label)))
                        .child(controls),
                ),
        );
    }
    div()
        .flex_1()
        .items_stretch()
        .bg(c.workspace)
        .text_size(px(13.))
        .text_color(c.text)
        .focusable()
        .auto_focus()
        .on_key_down(move |event, cx| {
            if event.key == solor::keyboard::Key::Escape {
                app.back(cx)?;
                cx.prevent_default();
            }
            Ok(())
        })
        .child(
            row()
                .h(px(46.))
                .gap(px(10.))
                .px(px(16.))
                .window_drag_region()
                .child(button(cx, c, "chevrons-left", 16.).on_click(move |cx| app.back(cx)))
                .child(text(t("settings")).font_weight(600)),
        )
        .child(
            div()
                .flex_1()
                .min_h(px(0.))
                .flex_row()
                .items_stretch()
                .child(sidebar)
                .child(
                    div()
                        .flex_1()
                        .overflow_y_scroll()
                        .track_scroll(&scroll)
                        .flex_col()
                        .items_center()
                        .px(px(32.))
                        .child(sections),
                ),
        )
}
