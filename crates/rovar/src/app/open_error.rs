use super::{App, Studio};
use crate::ui::{dialog, dialog_button, icon, row};
use rovar_i18n::t;
use solor::{Context, Edges, SharedString, Styled, component, div, px, text};
use uuid::Uuid;

#[derive(serde::Serialize)]
pub(super) struct OpenError {
    tab_id: Uuid,
    title: String,
    message: String,
}

impl Studio {
    pub(super) fn show_open_error(&mut self, tab_id: Uuid, title: String, error: anyhow::Error) {
        log::error!("Could not open {title}: {error:#}");
        self.cancel_gesture();
        self.open_errors.push_back(OpenError {
            tab_id,
            title,
            message: format!("{error:#}"),
        });
    }
}

impl App {
    fn dismiss_open_error(self, cx: &mut Context<'_>) -> anyhow::Result<()> {
        let more = cx.update_in_place(self.state, |studio| {
            studio.open_errors.pop_front();
            !studio.open_errors.is_empty()
        })?;
        cx.set(self.open_failed, more)?;
        if !more {
            cx.focus(self.focus)?;
        }
        Ok(())
    }

    pub(super) fn open_error_dialog(self) -> solor_widgets::Dialog {
        let c = self.colors;
        let dismiss = move |cx: &mut Context<'_>| self.dismiss_open_error(cx);
        dialog(self, self.open_failed, 440.)
            .close_on_backdrop(false)
            .confirm_on_enter(true)
            .on_confirm(dismiss)
            .on_close(dismiss)
            .style_with_cx(|style, _| {
                style.surface_padding = Edges::all(px(24.));
                Ok(())
            })
            .body(move || {
                let field = |f: fn(&OpenError) -> &String| {
                    text(self.state.map(move |s| {
                        SharedString::from(
                            s.open_errors.front().map(f).cloned().unwrap_or_default(),
                        )
                    }))
                };
                div()
                    .w_full()
                    .items_stretch()
                    .gap(px(16.))
                    .text_size(px(12.))
                    .text_color(c.text)
                    .child(
                        row()
                            .gap(px(10.))
                            .child(icon(crate::ui::icons::CIRCLE_ALERT, 20.).text_color(c.danger))
                            .child(text(t("open-error-title")).text_size(px(16.))),
                    )
                    .child(field(|e| &e.title).text_size(px(14.)).truncate())
                    .child(text(t("open-error-hint")).text_color(c.muted))
                    .child(
                        div()
                            .w_full()
                            .max_h(px(160.))
                            .overflow_y_scroll()
                            .p(px(12.))
                            .rounded(px(8.))
                            .bg(c.input)
                            .text_color(c.muted)
                            .child(field(|e| &e.message)),
                    )
            })
            .footer(move || {
                component(move |cx| {
                    let hover = cx.signal(false);
                    row().justify_end().child(
                        dialog_button("close")
                            .px(px(18.))
                            .text_color(c.text)
                            .bg(hover.map(move |h| if *h { c.hover } else { c.selected }))
                            .on_hover(move |h, cx| cx.set(hover, h))
                            .on_click(dismiss),
                    )
                })
            })
    }
}
