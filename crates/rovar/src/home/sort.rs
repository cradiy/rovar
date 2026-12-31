use crate::{
    app::App,
    ui::{self, Menu, alpha, icon, row},
};
use rovar_core::session::FileSort::{self, *};
use rovar_i18n::t;
use solor::{
    Context, Div, SharedString, Styled, div,
    keyboard::Key,
    px, rgba,
    semantics::{Checked, Role},
    text,
};
use solor_widgets::{
    IconSource, Interactive, Pressable, RovingFocus, RovingOrientation, Segment, Segmented,
};

struct Field {
    label: &'static str,
    icon: &'static str,
    ascending: FileSort,
    descending: FileSort,
}

const FIELDS: [Field; 3] = [
    Field {
        label: "name",
        icon: "case-sensitive",
        ascending: NameAscending,
        descending: NameDescending,
    },
    Field {
        label: "sort-date-created",
        icon: "calendar-plus",
        ascending: CreatedOldest,
        descending: CreatedNewest,
    },
    Field {
        label: "sort-date-modified",
        icon: "calendar-clock",
        ascending: ModifiedOldest,
        descending: ModifiedNewest,
    },
];

impl Field {
    fn order(&self, ascending: bool) -> FileSort {
        if ascending {
            self.ascending
        } else {
            self.descending
        }
    }
}

fn trigger(app: App, cx: &mut Context<'_>, size: f32) -> Div {
    ui::button(cx, app.colors, "arrow-up-down", 18.)
        .size(px(size))
        .label(t("sort-by"))
        .text_color(app.colors.muted)
}

#[cfg(any(target_os = "android", target_family = "wasm"))]
pub(super) fn phone_button(app: App, cx: &mut Context<'_>, wide: bool) -> Div {
    let open = cx.signal(false);
    row()
        .child(trigger(app, cx, 44.).on_click(move |cx| cx.set(open, true)))
        .child(
            super::phone::sheet(app, open)
                .content(move |cx| controls(app, cx, div().flex_shrink(0.).items_stretch(), wide)),
        )
}

pub(super) fn button(app: App, cx: &mut Context<'_>) -> Div {
    let c = app.colors;
    ui::menu_button(
        app,
        Menu::Sort,
        trigger(app, cx, 37.).bind_style(app.menu, false, move |menu, style| {
            style.when(*menu == Some(Menu::Sort), |s| {
                s.bg(c.input).text_color(c.accent)
            })
        }),
    )
}

fn controls(app: App, cx: &mut Context<'_>, panel: Div, wide: bool) -> Div {
    let c = app.colors;
    let mobile = app.home.mobile();
    let phone = app.home.is_phone();
    let sort = app.home.sort;
    let field = sort
        .derived(cx, |s| {
            FIELDS
                .iter()
                .position(|f| f.ascending == *s || f.descending == *s)
                .expect("sort field")
        })
        .expect("selected field");
    let ascending = sort
        .derived(cx, |s| FIELDS.iter().any(|f| f.ascending == *s))
        .expect("sort direction");
    let choose = move |index: usize, cx: &mut Context<'_>| {
        let next = FIELDS[index].order(*cx.read(ascending)?);
        app.home.sort(app, cx, next)
    };
    let focus = RovingFocus::new(field, choose).orientation(RovingOrientation::Vertical);
    let height = if phone && !wide {
        50.
    } else if mobile {
        44.
    } else {
        36.
    };
    let viewport = app.panels.viewport_height;
    let heading = |key| {
        row()
            .flex_shrink(0.)
            .px(px(8.))
            .h(px(if mobile { 32. } else { 28. }))
            .mb(px(4.))
            .when(wide, |d| d.h(px(20.)).mb(px(0.)))
            // Make room for the toolbar before reducing any touch target.
            .when(mobile && !wide, |d| {
                d.bind_style(viewport, true, |&h, s| {
                    s.display(ui::show(h >= 330.))
                        .when(h < 364., |s| s.h(px(20.)).mb(px(0.)))
                })
            })
            .text_color(c.muted)
            .text_size(px(if phone { 14. } else { 12. }))
            .font_weight(500)
            .child(text(t(key)))
    };
    let mut fields = div()
        .items_stretch()
        .flex_shrink(0.)
        .gap(px(if wide { 1. } else { 4. }))
        .role(Role::Group)
        .label(t("sort-by"));
    for (index, option) in FIELDS.iter().enumerate() {
        let selected = field
            .derived(cx, move |&i| i == index)
            .expect("selected sort field");
        let hover = cx.signal(false);
        let bg = cx
            .derived(move |r| {
                Ok(if *r.read(selected)? {
                    c.selected
                } else if *r.read(hover)? {
                    c.hover
                } else {
                    rgba(0)
                })
            })
            .expect("sort field background");
        fields = fields.child(
            row()
                .h(px(height))
                .gap(px(9.))
                .px(px(9.))
                .rounded(px(if phone { 14. } else { 8. }))
                .cursor_pointer()
                .bg(bg)
                .text_size(px(if mobile { 15. } else { 14. }))
                .text_color(selected.map(move |&on| if on { c.on_selected } else { c.text }))
                .role(Role::Radio)
                .label(t(option.label))
                .checked(selected.map(|&on| Checked::from(on)))
                .selected(selected)
                .pressable(Pressable::new(move |cx| choose(index, cx)))
                .roving_item(&focus, index)
                .when(
                    !phone && *cx.read(selected).expect("initial sort field"),
                    |d| d.auto_focus(),
                )
                .on_hover(move |over, cx| cx.set(hover, over))
                .child(
                    icon(option.icon, if mobile { 17. } else { 16. })
                        .text_color(selected.map(move |&on| if on { c.accent } else { c.muted })),
                )
                .child(text(t(option.label)).flex_1().truncate())
                .child(
                    icon("check", 15.)
                        .text_color(c.accent)
                        .opacity(selected.map(|&on| if on { 1. } else { 0. })),
                ),
        );
    }
    let order = Segmented::new(
        [
            Segment::new("asc", t("sort-ascending")).icon(IconSource::svg("arrow-up")),
            Segment::new("desc", t("sort-descending")).icon(IconSource::svg("arrow-down")),
        ],
        ascending.map(|&up| SharedString::from(if up { "asc" } else { "desc" })),
    )
    .accessible_label(t("sort-order"))
    .full_width(true)
    .style_with(move |s| {
        s.height = px(height + 8.).into();
        s.bg = c.workspace.into();
        s.radius = px(9.);
        s.padding_x = px(4.);
        s.padding_y = px(4.);
        s.border_width = px(0.);
        s.indicator_bg = c.selected.into();
        s.indicator_radius = px(6.);
    })
    .item_style_with(move |s, state| {
        s.padding_x = px(4.);
        s.gap = px(5.);
        s.font_size = px(if mobile { 13. } else { 12. });
        s.font_weight = 400;
        s.icon_size = px(13.);
        s.fg = if state.selected {
            c.on_selected
        } else if state.hovered {
            c.text
        } else {
            c.muted
        };
        s.icon_color = s.fg;
    })
    .on_change(move |value, cx| {
        let next = FIELDS[*cx.read(field)?].order(value.as_str() == "asc");
        app.home.sort(app, cx, next)
    });
    if wide {
        return panel
            .flex_row()
            .gap(px(16.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .items_stretch()
                    .child(heading("sort-by"))
                    .child(fields),
            )
            .child(div().w(px(1.)).bg(alpha(c.text, 28)))
            .child(
                div()
                    .w(px(244.))
                    .items_stretch()
                    .child(heading("sort-order"))
                    .child(order),
            );
    }
    panel
        .child(heading("sort-by"))
        .child(fields)
        .child(
            div()
                .h(px(1.))
                .flex_shrink(0.)
                .mt(px(11.))
                .mb(px(6.))
                .bg(alpha(c.text, 28)),
        )
        .child(heading("sort-order"))
        .child(order)
}

pub(crate) fn menu(app: App, cx: &mut Context<'_>, popup: Div) -> Div {
    let c = app.colors;
    let mobile = app.home.mobile();
    let viewport = app.panels.viewport_height;
    let panel = popup
        .w(px(if mobile { 352. } else { 296. }))
        .max_w(app.panels.viewport_width.map(|w| px((w - 32.).max(1.))))
        .p(px(8.))
        .bg(c.surface)
        .border_color(alpha(c.text, 26))
        .rounded(px(12.))
        .focus_trap(true)
        .restore_focus(true)
        .on_key_down(move |event, cx| {
            if event.key == Key::Escape {
                cx.prevent_default();
                cx.set(app.menu, None)?;
            }
            Ok(())
        });
    let panel = controls(app, cx, panel, false);
    if !mobile {
        return panel;
    }
    // Anchored overlays clamp to the full window, outside Android's safe area.
    let insets = solor_widgets::resolve_window_insets(cx, None);
    div()
        .pb(insets.map(|i| i.effective().bottom))
        .child(panel.max_h(viewport.map(|h| px((h - 16.).max(1.)))))
}
