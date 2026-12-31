use super::*;
use crate::ui::theme::Color;
use uic::components::dropdown::{DropdownPlacement, dropdown};
use web_time::{SystemTime, UNIX_EPOCH};

pub(super) use rovar_core::session::FileSort;

pub(super) fn creation_time() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn label(sort: FileSort) -> &'static str {
    match sort {
        FileSort::CreatedNewest => "sort-created-newest",
        FileSort::CreatedOldest => "sort-created-oldest",
        FileSort::ModifiedNewest => "sort-modified-newest",
        FileSort::ModifiedOldest => "sort-modified-oldest",
        FileSort::NameAscending => "sort-name-ascending",
        FileSort::NameDescending => "sort-name-descending",
    }
}

impl Studio {
    pub(super) fn file_sort_control(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        dropdown(&self.sort_menu)
            .placement(DropdownPlacement::BottomEnd)
            .w(px(232.))
            .p(px(4.))
            .rounded(px(9.))
            .bg(Color::Panel.color())
            .border_color(Color::Text.color().opacity(0.0863))
            .text_color(TEXT.color())
            .text_size(px(12.))
            .trigger(
                div()
                    .id("file-sort-menu")
                    .debug_selector(|| "file-sort-menu".into())
                    .h(px(32.))
                    .mb(px(8.))
                    .px(px(8.))
                    .rounded(px(7.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(12.))
                    .text_color(MUTED.color())
                    .cursor_pointer()
                    .hover(|style| {
                        style
                            .bg(Color::Text.color().opacity(0.0314))
                            .text_color(TEXT.color())
                    })
                    .child(t(label(self.file_sort)))
                    .child(icon(GpuiIcons::LucideChevronDown, 12.)),
            )
            .menu(
                div().flex().flex_col().children(
                    [
                        FileSort::CreatedNewest,
                        FileSort::CreatedOldest,
                        FileSort::ModifiedNewest,
                        FileSort::ModifiedOldest,
                    ]
                    .map(|sort| {
                        div()
                            .id(label(sort))
                            .debug_selector(move || label(sort).into())
                            .h(px(32.))
                            .px(px(8.))
                            .rounded(px(5.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .cursor_pointer()
                            .hover(|style| style.bg(Color::Accent.color().opacity(0.1569)))
                            .child(div().w(px(16.)).when(self.file_sort == sort, |el| {
                                el.child(
                                    icon(GpuiIcons::LucideCheck, 14.).text_color(ACCENT.color()),
                                )
                            }))
                            .child(t(label(sort)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.file_sort = sort;
                                this.set_home_page(0, cx);
                                this.sort_menu.update(cx, |menu, cx| menu.close(window, cx));
                                cx.notify();
                            }))
                    }),
                ),
            )
    }
}
