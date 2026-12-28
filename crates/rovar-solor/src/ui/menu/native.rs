use super::{file_action, file_items};
use crate::{app::App, canvas::Edit};
use anyhow::Result;
use rovar_i18n::t;
use solor::{
    Context, Div, ReadContext,
    keyboard::{
        Key,
        Modifier::{Secondary, Shift},
        Shortcut,
    },
};
use solor_platform::{AppMenu, AppMenuAction, AppMenuItem as Item, WindowHandle};

#[derive(Default, Clone, Copy, PartialEq)]
struct Availability {
    workspace: bool,
    tab: bool,
    save: bool,
    export: bool,
    select_all: bool,
    undo: bool,
    redo: bool,
    selection: bool,
    paste: bool,
}

impl Availability {
    fn read(app: App, r: &ReadContext<'_>) -> Result<Self> {
        let s = r.read(app.state)?;
        if app.workspace_busy(r)? || s.gesture.crop.is_some() {
            return Ok(Self::default());
        }
        let editor = s.editor();
        let edit = editor.is_some() && !*r.read(app.typing)? && s.gesture.drag.is_none();
        Ok(Self {
            workspace: true,
            tab: s.tab().is_some(),
            save: editor.is_some(),
            export: s
                .tab()
                .is_some_and(|tab| tab.editor().is_some() && !tab.exporting),
            select_all: edit && Edit::SelectAll.enabled(s),
            undo: edit && Edit::Undo.enabled(s),
            redo: edit && Edit::Redo.enabled(s),
            selection: edit && Edit::Copy.enabled(s),
            paste: edit && Edit::Paste.enabled(s),
        })
    }

    fn enabled(self, id: &str) -> bool {
        match id {
            "save-document" => self.save,
            "export-document" => self.export,
            "menu-close-document" => self.tab,
            "undo" => self.undo,
            "redo" => self.redo,
            "cut" | "copy" => self.selection,
            "paste" => self.paste,
            "menu-select-all" => self.select_all,
            _ => self.workspace,
        }
    }

    fn publish(self, window: &WindowHandle) {
        let item = |id: &'static str, shortcut: Option<Shortcut>| {
            let mut a = AppMenuAction::new(id, t(id)).enabled(self.enabled(id));
            a.shortcut = shortcut;
            Item::Action(a)
        };
        let mut file = Vec::new();
        for (id, _, shortcut) in file_items() {
            if matches!(id, "save-document" | "settings") {
                file.push(Item::Separator);
            }
            file.push(item(id, shortcut));
        }
        file.extend([
            Item::Separator,
            item("menu-close-document", Some(Key::W.with(Secondary))),
            item(
                "menu-close-window",
                Some(Key::W.with(Secondary).with(Shift)),
            ),
        ]);
        let edit = vec![
            item("undo", Some(Key::Z.with(Secondary))),
            item("redo", Some(Key::Z.with(Secondary).with(Shift))),
            Item::Separator,
            item("cut", Some(Key::X.with(Secondary))),
            item("copy", Some(Key::C.with(Secondary))),
            item("paste", Some(Key::V.with(Secondary))),
            item("menu-select-all", Some(Key::A.with(Secondary))),
        ];
        let menu = AppMenu::from([
            Item::submenu(t("menu-file"), file),
            Item::submenu(t("menu-edit"), edit),
        ]);
        if let Err(error) = window.set_app_menu(Some(menu)) {
            log::warn!("Could not publish application menu: {error}");
        }
    }
}

pub fn native_menu(app: App, cx: &mut Context<'_>, window: &WindowHandle, root: Div) -> Div {
    let state = cx
        .derived(move |r| Ok((Availability::read(app, r)?, rovar_i18n::preference())))
        .expect("menu actions");
    cx.read(state).expect("menu state").0.publish(window);
    let handle = window.clone();
    cx.subscribe(state, move |(next, _)| next.publish(&handle))
        .expect("application menu");

    // Native callbacks run outside the UI dispatch. Drain clicks in order with a
    // live Context, without requesting frames when the queue is empty.
    let (send, receive) = async_channel::unbounded();
    window
        .observe_app_menu_actions(move |id| {
            let _ = send.try_send(id);
        })
        .bind_to(cx);
    let actions = cx.signal_vec([]);
    cx.spawn(move |cx| async move {
        while let Ok(id) = receive.recv().await {
            cx.extend(actions, [id])?;
        }
        Ok(())
    });
    let pending = cx
        .derived(move |r| Ok(!actions.read_items(r)?.is_empty()))
        .expect("menu queue");
    root.on_frame_when(pending, move |_, cx| {
        let id = cx.read(actions.item(0, cx)?)?.clone();
        actions.remove(0, cx)?;
        if !cx.read(state)?.0.enabled(&id) {
            return Ok(());
        }
        match id.as_str() {
            "menu-close-document" => app.close_current(cx, false),
            "menu-close-window" => app.close_current(cx, true),
            "undo" => Edit::Undo.run(app, cx),
            "redo" => Edit::Redo.run(app, cx),
            "cut" => Edit::Cut.run(app, cx),
            "copy" => Edit::Copy.run(app, cx),
            "paste" => Edit::Paste.run(app, cx),
            "menu-select-all" => Edit::SelectAll.run(app, cx),
            id => file_action(app, id, cx),
        }
    })
}
