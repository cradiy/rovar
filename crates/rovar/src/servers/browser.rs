use super::{Change, Panel, Screen, login::LoginFields, session::Mode};
use crate::{
    app::App,
    chrome,
    ui::{self, alpha, icon, row},
};
use rovar_i18n::t;
use solor::{
    Context, Div, SharedString, Styled, color_stop, component, div, linear_gradient, percent, px,
    style::BoxShadow, text,
};
use solor_platform::WindowHandle;
use std::rc::Rc;

mod silk;

pub fn login_page(app: App, cx: &mut Context<'_>, window: &WindowHandle) -> Div {
    let c = app.colors;
    let panel = Panel::new(app, cx, Screen::List);
    let mode = cx.signal(Mode::Login);
    let motion = cx.signal(silk::Motion::default());
    let fields = LoginFields::new(cx, "");
    let language = app
        .state
        .derived(cx, |_| rovar_i18n::preference())
        .expect("login language");
    panel
        .submit(cx, Change::BrowserSession)
        .expect("browser session");
    silk::surface(c, motion, window)
        .relative()
        .w_full()
        .h_full()
        .overflow_hidden()
        .track_focus(app.focus)
        .focusable()
        .text_size(px(14.))
        .text_color(c.text)
        .bg(c.workspace)
        .child(
            div()
                .w_full()
                .h_full()
                .overflow_y_scroll()
                .items_stretch()
                .child(
                    ui::center()
                        .min_h(percent(100.))
                        .flex_shrink(0.)
                        .p(px(20.))
                        .child_match(language, move |_| {
                            Some(component(move |cx| card(cx, panel, mode, motion, fields)))
                        }),
                ),
        )
}

fn card(
    cx: &mut Context<'_>,
    panel: Panel,
    mode: solor::Signal<Mode>,
    motion: solor::Signal<silk::Motion>,
    fields: LoginFields,
) -> Div {
    let app = panel.app;
    let c = app.colors;
    let heading = move |login, register| {
        mode.map(move |m| SharedString::from(t(if *m == Mode::Login { login } else { register })))
    };
    div()
        .w(px(424.))
        .max_w(percent(100.))
        .rounded(px(20.))
        .border(px(1.))
        .border_color(alpha(c.accent, 51))
        .bg(motion
            .derived(cx, move |m| {
                linear_gradient(
                    160. + m.sheen(),
                    [
                        color_stop(alpha(c.selected, 245), 0.),
                        color_stop(alpha(c.workspace, 250), 0.6),
                    ],
                )
                .expect("login card gradient")
            })
            .expect("login card"))
        .shadow(Rc::<[_]>::from([BoxShadow::new(
            px(0.),
            px(14.),
            solor::rgba(0x00000022),
        )
        .blur(px(40.))]))
        .items_stretch()
        .p(px(32.))
        .gap(px(24.))
        .child(
            row()
                .gap(px(12.))
                .child(icon(ui::icons::MARK, 32.).preserve_colors())
                .child(
                    div()
                        .flex_1()
                        .child(text("Rovar").text_size(px(18.)).font_weight(500)),
                )
                .child(chrome::language_button(app)),
        )
        .child(
            div()
                .gap(px(8.))
                .child(
                    text(heading("server-welcome", "server-register"))
                        .font_weight(600)
                        .text_size(px(24.)),
                )
                .child(
                    text(heading(
                        "server-welcome-subtitle",
                        "server-register-subtitle",
                    ))
                    .text_size(px(13.))
                    .line_height(px(19.))
                    .text_color(c.muted),
                ),
        )
        .child_match(panel.screen, move |screen| {
            let Screen::Login(form) = screen else {
                return None;
            };
            let form = form.clone();
            Some(component(move |cx| {
                panel.login(cx, form, mode, fields).inert(panel.busy)
            }))
        })
        .child(panel.error_label().text_size(px(13.)))
        .child_match(panel.screen, move |screen| {
            (!matches!(screen, Screen::Login(_))).then(|| {
                ui::dialog_button_text(panel.busy.map(|busy| {
                    SharedString::from(t(if *busy {
                        "server-connecting"
                    } else {
                        "server-login-retry"
                    }))
                }))
                .bg(c.input)
                .inert(panel.busy)
                .on_click(move |cx| panel.submit(cx, Change::BrowserSession))
            })
        })
}
