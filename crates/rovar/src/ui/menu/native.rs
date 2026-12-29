use super::{app_items, file_action, file_items};
use crate::{app::App, canvas::Edit, settings::Section};
use anyhow::Result;
use rovar_i18n::t;
use solor::{
    Context, Div, ReadContext, Signal, SignalVec,
    keyboard::{
        Key,
        Modifier::{Secondary, Shift},
        Shortcut,
    },
};
use solor_platform::{AppMenu, AppMenuAction, AppMenuItem as Item, WindowHandle};

#[derive(Default, Clone, Copy, PartialEq)]
struct Availability {
    application: bool,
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
    fn read(app: App, settings: bool, r: &ReadContext<'_>) -> Result<Self> {
        let s = r.read(app.state)?;
        if app.busy(r)? || s.gesture.crop.is_some() {
            return Ok(Self::default());
        }
        if settings {
            return Ok(Self {
                application: true,
                ..Self::default()
            });
        }
        let editor = s.editor();
        let edit = editor.is_some() && !*r.read(app.typing)?;
        let selection = edit && editor.is_some_and(|e| s.gesture.selection_shortcuts(e));
        Ok(Self {
            application: true,
            workspace: true,
            tab: s.tab().is_some(),
            save: editor.is_some(),
            export: s
                .tab()
                .is_some_and(|tab| tab.editor().is_some() && !tab.exporting),
            select_all: selection && Edit::SelectAll.enabled(s),
            undo: edit && Edit::Undo.enabled(s),
            redo: edit && Edit::Redo.enabled(s),
            selection: selection && Edit::Copy.enabled(s),
            paste: selection && Edit::Paste.enabled(s),
        })
    }

    fn enabled(self, id: &str) -> bool {
        match id {
            "menu-about" | "settings" | "menu-quit" | "menu-close-window" => self.application,
            #[cfg(target_os = "macos")]
            "menu-hide-app" | "menu-hide-others" | "menu-show-all" => self.application,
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
        let mut application = vec![item("menu-about", None), Item::Separator];
        application.extend(app_items().map(|(id, _, shortcut)| item(id, shortcut)));
        #[cfg(target_os = "macos")]
        application.extend([
            Item::Separator,
            item("menu-hide-app", Some(Key::H.with(Secondary))),
            item(
                "menu-hide-others",
                Some(Key::H.with(Secondary).with(solor::keyboard::Modifier::Alt)),
            ),
            item("menu-show-all", None),
        ]);
        application.extend([
            Item::Separator,
            item("menu-quit", Some(Key::Q.with(Secondary))),
        ]);
        let mut file = Vec::new();
        for (id, _, shortcut) in file_items() {
            if id == "save-document" {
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
            Item::application_submenu("Rovar", application),
            Item::submenu(t("menu-file"), file),
            Item::submenu(t("menu-edit"), edit),
        ]);
        if let Err(error) = window.set_app_menu(Some(menu)) {
            log::warn!("Could not publish application menu: {error}");
        }
    }
}

#[derive(Clone, Copy)]
pub struct NativeMenu {
    actions: SignalVec<String>,
    pending: Signal<bool>,
}

impl NativeMenu {
    // The window owns the listener. Only the visible page receives frames.
    pub fn new(cx: &mut Context<'_>, window: &WindowHandle) -> Self {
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
        Self { actions, pending }
    }

    pub fn bind(
        self,
        app: App,
        cx: &mut Context<'_>,
        window: &WindowHandle,
        root: Div,
        settings: bool,
    ) -> Div {
        let state = cx
            .derived(move |r| {
                if app.settings_open(r)? != settings {
                    return Ok(None);
                }
                Ok(Some((
                    Availability::read(app, settings, r)?,
                    rovar_i18n::preference(),
                )))
            })
            .expect("menu actions");
        let handle = window.clone();
        let publish = move |next: &Option<(Availability, rovar_i18n::Language)>| {
            if let Some((availability, _)) = next {
                availability.publish(&handle);
            }
        };
        publish(cx.read(state).expect("menu state"));
        cx.subscribe(state, publish).expect("application menu");

        root.on_key_down(move |event, cx| {
            if cx.is_default_prevented() || !cx.read(state)?.is_some_and(|(s, _)| s.application) {
                return Ok(());
            }
            if Key::Q.with(Secondary).matches(event) {
                app.quit(cx)?;
            } else if settings && Key::Comma.with(Secondary).matches(event) {
                app.settings(cx, Section::General)?;
            } else if settings && Key::W.with(Secondary).with(Shift).matches(event) {
                app.close_current(cx, true)?;
            } else {
                return Ok(());
            }
            cx.prevent_default();
            Ok(())
        })
        .on_frame_when(self.pending, move |_, cx| {
            let Some((available, _)) = *cx.read(state)? else {
                return Ok(());
            };
            let id = cx.read(self.actions.item(0, cx)?)?.clone();
            self.actions.remove(0, cx)?;
            if !available.enabled(&id) {
                return Ok(());
            }
            match id.as_str() {
                "menu-about" => app.settings(cx, Section::About),
                "menu-quit" => app.quit(cx),
                #[cfg(target_os = "macos")]
                "menu-hide-app" | "menu-hide-others" | "menu-show-all" => {
                    let mtm = objc2::MainThreadMarker::new().expect("main thread");
                    let application = objc2_app_kit::NSApplication::sharedApplication(mtm);
                    match id.as_str() {
                        "menu-hide-app" => application.hide(None),
                        "menu-hide-others" => application.hideOtherApplications(None),
                        _ => application.unhideAllApplications(None),
                    }
                    Ok(())
                }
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
}
