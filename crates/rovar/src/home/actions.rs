use crate::{app::App, ui};
use anyhow::Result;
use rovar_i18n::t;
use solor::{AnyElement, Context, Div, IntoElement, style::Property};
use solor_widgets::MenuItem;
use std::rc::Rc;

type Activate = Rc<dyn Fn(&mut Context<'_>) -> Result<()>>;

/// File commands share one handler and availability rule across pointer menus
/// and phone sheets. Only the presentation changes with the device.
pub(crate) struct FileAction {
    pub(super) label: &'static str,
    pub(super) glyph: &'static str,
    pub(super) activate: Activate,
    pub(super) destructive: bool,
    pub(super) disabled: Property<bool>,
}

impl FileAction {
    pub(crate) fn new(
        label: &'static str,
        glyph: &'static str,
        activate: impl Fn(&mut Context<'_>) -> Result<()> + 'static,
    ) -> Self {
        Self {
            label: t(label),
            glyph,
            activate: Rc::new(activate),
            destructive: false,
            disabled: false.into(),
        }
    }

    pub(crate) fn destructive(mut self, destructive: bool) -> Self {
        self.destructive = destructive;
        self
    }

    pub(crate) fn disabled(mut self, disabled: Property<bool>) -> Self {
        self.disabled = disabled;
        self
    }

    pub(crate) fn menu_item(self) -> MenuItem {
        MenuItem::action(self.label, move |cx| (self.activate)(cx))
            .icon(self.glyph)
            .destructive(self.destructive)
            .disabled(self.disabled)
    }
}

pub(super) fn card(
    app: App,
    cx: &mut Context<'_>,
    _title: &str,
    actions: Vec<FileAction>,
    build: impl FnOnce(AnyElement) -> Div,
) -> AnyElement {
    #[cfg(any(target_os = "android", target_family = "wasm"))]
    if app.home.is_phone() {
        let open = cx.signal(false);
        let more = super::phone::more_button(app, cx, open);
        return build(more.into_element())
            .on_context_menu(move |_, cx| cx.set(open, true))
            .child(super::phone::action_sheet(
                app,
                open,
                _title.to_owned(),
                actions,
            ))
            .into_element();
    }
    let items: Vec<_> = actions.into_iter().map(FileAction::menu_item).collect();
    let menu = ui::ContextKind::Document;
    let more = menu.more(app, cx, &items);
    menu.wrap(app, build(more.into_element()), items)
        .into_element()
}
