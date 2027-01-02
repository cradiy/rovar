mod account;
mod accounts;
#[cfg(target_family = "wasm")]
mod browser;
#[cfg(target_family = "wasm")]
pub use browser::login_page;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod credentials;
mod login;
mod registry;
mod session;
pub mod spaces;
mod status;
pub use registry::Registry;
use rovar_client::{UserMessage, catalog::Connection};
use session::{Change, Next};
pub use status::{Status, badge, details};

use crate::{
    app::App,
    ui::{self, center, icon, icons, row, show},
};
use anyhow::Result;
use rovar_i18n::t;
use solor::{
    AnyElement, AsyncContext, Context, Div, FocusHandle, IntoElement, SharedString, Signal,
    SignalVec, Styled, component, div, px, text, text::TextInputState,
};
use solor_widgets::{TextInput, TextInputMode};

// Reserve space for typing based on the phone's size before the IME appears.
const PHONE_HINTS_HEIGHT: f32 = 700.;

#[derive(Clone, PartialEq)]
pub struct Server {
    name: String,
    address: String,
}

#[derive(Clone, PartialEq)]
pub struct Workspace {
    pub id: String,
    pub label: String,
    pub server: String,
    pub user: String,
    pub team: bool,
}

fn tabs<T: Copy + PartialEq + 'static>(
    cx: &mut Context<'_>,
    app: App,
    current: Signal<T>,
    choices: impl IntoIterator<Item = (T, &'static str)>,
    select: impl Fn(T, &mut Context<'_>) -> Result<()> + Copy + 'static,
) -> Div {
    row()
        .gap(px(3.))
        .p(px(3.))
        .bg(app.colors.input)
        .rounded(px(10.))
        .children(choices.into_iter().map(|(tab, label)| {
            let active = cx
                .derived(move |r| Ok(*r.read(current)? == tab))
                .expect("selected tab");
            ui::segment(cx, app.colors, active, None, t(label)).on_click(move |cx| select(tab, cx))
        }))
}

impl Workspace {
    fn new(connection: &Connection, server: &str) -> Self {
        Self {
            id: connection.id.clone(),
            label: connection.space_label(),
            server: server.to_owned(),
            user: connection.identity.username.clone(),
            team: connection.space.kind == "team",
        }
    }
}

fn server_input(app: App, input: TextInput) -> Div {
    #[cfg(any(target_os = "android", target_family = "wasm"))]
    if app.home.is_phone() {
        // In landscape only a single row may fit above the keyboard. Solor
        // scrolls the caret line into view, so give it the field's inner height.
        let line = app
            .panels
            .viewport_height
            .map(|h| px(if *h < 480. { 42. } else { 22. }));
        return crate::home::phone::sheet_input(app, input.line_height(line));
    }
    let c = app.colors;
    div().items_stretch().child(component(move |cx| {
        ui::input_frame(app, cx)
            .h(px(44.))
            .rounded(px(9.))
            .px(px(13.))
            .bg(c.surface)
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .child(input.style_with(move |style, _| {
                        ui::input_style(style, c);
                        style.font_size = px(14.);
                        style.line_height = px(20.);
                        style.height = px(42.).into();
                    })),
            )
    }))
}

#[derive(Clone, Copy)]
pub struct Rows {
    servers: SignalVec<Server>,
    pub workspaces: SignalVec<Workspace>,
    memberships: Signal<u64>,
    pub epoch: Signal<u64>,
}

impl Rows {
    pub fn new(cx: &mut Context<'_>, registry: &Registry) -> Self {
        Self {
            servers: cx.signal_vec(registry.entries()),
            workspaces: cx.signal_vec(registry.workspaces()),
            memberships: cx.signal(0),
            epoch: cx.signal(0),
        }
    }

    pub fn refresh(self, cx: &AsyncContext, registry: &Registry) -> Result<()> {
        fn update<T: PartialEq + 'static>(
            cx: &AsyncContext,
            rows: SignalVec<T>,
            values: Vec<T>,
        ) -> Result<bool> {
            let (n, changed) = cx.items(rows, |items| {
                let changed = items.len() != values.len()
                    || items.iter().zip(&values).any(|(&item, value)| {
                        !cx.read(item, |current| current == value).unwrap_or(false)
                    });
                (items.len(), changed)
            })?;
            if changed {
                cx.splice(rows, 0..n, values)?;
            }
            Ok(changed)
        }
        update(cx, self.servers, registry.entries())?;
        if update(cx, self.workspaces, registry.workspaces())? {
            cx.update_in_place(self.memberships, |v| *v = v.wrapping_add(1))?;
        }
        cx.update_in_place(self.epoch, |epoch| *epoch = epoch.wrapping_add(1))
    }
}

#[derive(Clone, PartialEq)]
pub enum Destination {
    List,
    #[cfg(target_family = "wasm")]
    SignOut(String),
    Reconnect(String),
    Account(String),
}

#[derive(Clone, PartialEq)]
enum Screen {
    List,
    Rename(Server),
    Remove(Server),
    Accounts(Server),
    Account(Server, String),
    Login(session::Form),
    SignOut(Server, String),
}

impl Screen {
    fn parent(&self) -> Option<Self> {
        Some(match self {
            Self::List => return None,
            Self::Login(form) => Self::Accounts(form.server.clone()),
            Self::SignOut(server, _) | Self::Account(server, _) => Self::Accounts(server.clone()),
            Self::Rename(_) | Self::Remove(_) | Self::Accounts(_) => Self::List,
        })
    }
}

#[derive(Clone, Copy)]
struct Panel {
    app: App,
    screen: Signal<Screen>,
    expanded_account: Signal<Option<SharedString>>,
    busy: Signal<bool>,
    error: Signal<Option<UserMessage>>,
}

fn form_dialog<E: IntoElement>(
    app: App,
    open: Signal<bool>,
    label: &'static str,
    width: f32,
    body: impl Fn() -> E + 'static,
    close: impl Fn(&mut Context<'_>) -> Result<()> + 'static,
) -> AnyElement {
    #[cfg(any(target_os = "android", target_family = "wasm"))]
    if app.home.is_phone() {
        return crate::home::phone::form_sheet(app, open)
            .py(app
                .panels
                .viewport_height
                .map(|h| px(if *h < PHONE_HINTS_HEIGHT { 10. } else { 17. })))
            .content(move |_| {
                div()
                    .label(t(label))
                    .items_stretch()
                    .flex_shrink(0.)
                    .child(body())
            })
            .on_close(close)
            .into_element();
    }
    ui::dialog(app, open, width)
        .accessible_label(t(label))
        .body(body)
        .on_close(close)
        .into_element()
}

pub fn dialog(app: App) -> AnyElement {
    // The body and its screen are created afresh each time the dialog opens.
    #[cfg(target_os = "android")]
    let active = std::rc::Rc::new(std::cell::Cell::new(None::<Panel>));
    #[cfg(target_os = "android")]
    let mounted = active.clone();
    let body = move || {
        #[cfg(target_os = "android")]
        let mounted = mounted.clone();
        component(move |cx| {
            let destination = cx.read(app.server_destination).expect("server destination");
            let screen = match destination {
                Destination::List => Screen::List,
                #[cfg(target_family = "wasm")]
                Destination::SignOut(id) => {
                    let registry = &cx.read(app.state).expect("workspace").library.servers;
                    registry.signed_in(id).map_or(Screen::List, |account| {
                        Screen::SignOut(
                            Server {
                                name: account.identity.username,
                                address: account.url,
                            },
                            id.clone(),
                        )
                    })
                }
                Destination::Reconnect(id) | Destination::Account(id) => {
                    let registry = &cx.read(app.state).expect("workspace").library.servers;
                    let engine = registry.read();
                    engine.connection(id).map_or(Screen::List, |account| {
                        let server = Server {
                            name: engine.server_name(&account.url).into(),
                            address: account.url.clone(),
                        };
                        if account.authenticated && matches!(destination, Destination::Account(_)) {
                            return Screen::Account(server, id.clone());
                        }
                        Screen::Login(session::Form::resume(server, id.clone()))
                    })
                }
            };
            let panel = Panel::new(app, cx, screen);
            #[cfg(target_os = "android")]
            mounted.set(Some(panel));
            div()
                .items_stretch()
                .gap(px(14.))
                .text_size(px(13.))
                .text_color(app.colors.text)
                .child_match(panel.screen, move |screen| {
                    let screen = screen.clone();
                    Some(component(move |cx| panel.view(cx, screen)))
                })
                .child(panel.error_label().text_size(px(12.)))
        })
    };
    // Solor dismisses the modal before calling on_close. Keep it open while
    // navigating within the panel, just like its back arrow.
    let close = move |cx: &mut Context<'_>| {
        #[cfg(target_os = "android")]
        if let Some(panel) = active.get()
            && let Some(parent) = cx.read(panel.screen)?.parent()
        {
            cx.set(app.server_dialog, true)?;
            if !*cx.read(panel.busy)? {
                panel.show(cx, parent)?;
            }
            return Ok(());
        }
        cx.focus(app.focus)
    };
    form_dialog(app, app.server_dialog, "server-manage", 460., body, close)
}

impl Panel {
    fn new(app: App, cx: &mut Context<'_>, screen: Screen) -> Self {
        Self {
            app,
            screen: cx.signal(screen),
            expanded_account: cx.signal(None),
            busy: cx.signal(false),
            error: cx.signal(None),
        }
    }

    fn error_label(self) -> solor::Label {
        text(
            self.error
                .map(|error| SharedString::from(error.as_ref().map_or("", UserMessage::as_str))),
        )
        .display(self.error.map(|e| show(e.is_some())))
        .text_color(self.app.colors.danger)
        .line_height(px(18.))
    }

    fn show(self, cx: &mut Context<'_>, screen: Screen) -> Result<()> {
        cx.set(self.error, None)?;
        cx.set(self.screen, screen)
    }

    fn submit(self, cx: &mut Context<'_>, change: Change) -> Result<()> {
        if *cx.read(self.busy)? {
            return Ok(());
        }
        let registry = cx.read(self.app.state)?.library.servers.clone();
        cx.set(self.error, None)?;
        cx.set(self.busy, true)?;
        cx.spawn(move |cx| async move {
            let result = change.apply(&registry).await;
            cx.set(self.busy, false)?;
            match result {
                Ok(Next::Screen(screen)) => cx.set(self.screen, screen),
                Ok(Next::Enter(source)) => {
                    cx.set(self.app.server_dialog, false)?;
                    #[cfg(target_family = "wasm")]
                    cx.set(self.app.error, String::new())?;
                    if cx.read(self.app.server_destination, |d| {
                        !matches!(d, Destination::Reconnect(_))
                    })? {
                        cx.update_in_place(self.app.state, |s| s.select_source(Some(source)))?;
                    }
                    Ok(())
                }
                Err(error) => cx.set(self.error, Some(UserMessage::from_error(&error))),
            }
        })
        .detach();
        Ok(())
    }

    fn view(self, cx: &mut Context<'_>, screen: Screen) -> Div {
        let app = self.app;
        let c = app.colors;
        let (label, subtitle) = match &screen {
            Screen::List => ("server-manage", t("server-address-first").to_owned()),
            Screen::Rename(server) => ("server-rename", server.address.clone()),
            Screen::Remove(server) => ("server-remove", server.name.clone()),
            Screen::Accounts(server) => ("server-accounts", server.name.clone()),
            Screen::Account(server, _) => ("account-settings", server.name.clone()),
            Screen::Login(form) => ("server-sign-in", form.server.name.clone()),
            Screen::SignOut(server, _) => ("server-sign-out", server.name.clone()),
        };
        let mode = cx.signal(session::Mode::Login);
        let phone = app.home.is_phone();
        let height = app.panels.viewport_height;
        let header = row()
            .gap(px(12.))
            .when(phone, |el| el.display(height.map(|h| show(*h >= 200.))))
            .when_some(
                screen.parent().filter(|_| !cfg!(target_family = "wasm")),
                |bar, back| {
                    bar.child(
                        ui::button(cx, c, icons::ARROW_LEFT, 18.)
                            .when(phone, |b| b.size(px(44.)))
                            .inert(self.busy)
                            .on_click(move |cx| self.show(cx, back.clone())),
                    )
                },
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(5.))
                    .child(
                        text(mode.map(move |m| {
                            SharedString::from(t(if *m == session::Mode::Login {
                                label
                            } else {
                                "server-register"
                            }))
                        }))
                        .text_size(px(20.))
                        .font_weight(600),
                    )
                    .child(
                        text(subtitle)
                            .when(phone, |el| {
                                el.display(height.map(|h| show(*h >= PHONE_HINTS_HEIGHT)))
                            })
                            .text_size(px(12.))
                            .text_color(c.muted)
                            .truncate(),
                    ),
            )
            .child(
                ui::button(cx, c, icons::X, 17.)
                    .when(phone, |b| b.size(px(44.)))
                    .text_color(c.muted)
                    .on_click(move |cx| {
                        cx.set(app.server_dialog, false)?;
                        cx.focus(app.focus)
                    }),
            );
        let content = match screen {
            Screen::List => self.list(cx),
            Screen::Accounts(server) => self.accounts(server),
            Screen::Account(_, id) => self.settings(cx, &id),
            Screen::Login(form) => {
                let username = form.resume.as_ref().and_then(|id| {
                    cx.read(app.state)
                        .ok()?
                        .library
                        .servers
                        .read()
                        .connection(id)
                        .map(|c| c.identity.username.clone())
                });
                let fields = login::LoginFields::new(cx, username.as_deref().unwrap_or_default());
                self.login(cx, form, mode, fields)
            }
            Screen::SignOut(server, id) => {
                let cancel = server.clone();
                div()
                    .items_stretch()
                    .gap(px(16.))
                    .child(
                        text(t("server-sign-out-confirm"))
                            .line_height(px(19.))
                            .text_color(c.muted),
                    )
                    .child(ui::dialog_choices(
                        app,
                        cx,
                        ("cancel", move |cx| {
                            if cfg!(target_family = "wasm") {
                                cx.set(app.server_dialog, false)
                            } else {
                                self.show(cx, Screen::Accounts(cancel.clone()))
                            }
                        }),
                        ("server-sign-out", move |cx| {
                            #[cfg(target_family = "wasm")]
                            {
                                app.sign_out(cx, id.clone())
                            }
                            #[cfg(not(target_family = "wasm"))]
                            {
                                self.submit(cx, Change::SignOut(server.clone(), id.clone()))
                            }
                        }),
                        true,
                    ))
            }
            Screen::Rename(server) => self.rename(cx, server),
            Screen::Remove(server) => div()
                .items_stretch()
                .gap(px(16.))
                .child(
                    text(t("server-remove-confirm"))
                        .line_height(px(19.))
                        .text_color(c.muted),
                )
                .child(ui::dialog_choices(
                    app,
                    cx,
                    ("cancel", move |cx| self.show(cx, Screen::List)),
                    ("server-remove", move |cx| {
                        self.submit(cx, Change::Remove(server.address.clone()))
                    }),
                    true,
                )),
        };
        div()
            .items_stretch()
            .gap(px(20.))
            .when(phone, |el| {
                el.gap(height.map(|h| px(if *h < PHONE_HINTS_HEIGHT { 8. } else { 14. })))
            })
            .child(header)
            .child(content.inert(self.busy))
    }

    fn field(self, label: &'static str, input: TextInput) -> Div {
        let height = self.app.panels.viewport_height;
        div()
            .items_stretch()
            .gap(px(8.))
            .when(self.app.home.is_phone(), |el| {
                el.gap(height.map(|h| px(if *h < PHONE_HINTS_HEIGHT { 4. } else { 8. })))
            })
            .child(
                text(t(label))
                    .font_weight(500)
                    .text_color(self.app.colors.text)
                    .when(self.app.home.is_phone(), |label| {
                        label.display(height.map(|h| show(*h >= 340.)))
                    })
                    .text_size(px(12.)),
            )
            .child(server_input(
                self.app,
                input
                    .accessible_label(t(label))
                    .on_change(move |_, cx| cx.set(self.error, None)),
            ))
    }

    fn password(self, field: Signal<TextInputState>) -> TextInput {
        ui::text_input(self.app, field)
            .mode(TextInputMode::Password)
            .password_toggle(true)
    }

    fn rename(self, cx: &mut Context<'_>, server: Server) -> Div {
        let mut draft = TextInputState::new(&server.name);
        draft.select_all();
        let name = cx.signal(draft);
        let submit = move |cx: &mut Context<'_>| {
            self.submit(
                cx,
                Change::Rename {
                    address: server.address.clone(),
                    name: cx.read(name)?.text().trim().to_owned(),
                },
            )
        };
        let enter = submit.clone();
        div()
            .items_stretch()
            .gap(px(16.))
            .child(
                self.field(
                    "server-name",
                    ui::text_input(self.app, name)
                        .placeholder(t("server-name-placeholder"))
                        .auto_focus(true)
                        .on_submit(move |_, cx| enter(cx)),
                ),
            )
            .child(ui::dialog_choices(
                self.app,
                cx,
                ("cancel", move |cx| self.show(cx, Screen::List)),
                ("server-save-name", submit),
                false,
            ))
    }

    fn list(self, cx: &mut Context<'_>) -> Div {
        let app = self.app;
        let c = app.colors;
        let add = cx.signal(false);
        let empty = cx
            .derived(move |r| Ok(app.server_rows.servers.read_items(r)?.is_empty()))
            .expect("server list");
        let editing = cx
            .derived(move |r| Ok(*r.read(empty)? || *r.read(add)?))
            .expect("server form");
        let hover = cx.signal(false);
        div()
            .items_stretch()
            .gap(px(18.))
            .child(
                div()
                    .display(empty.map(|empty| show(!*empty)))
                    .items_stretch()
                    .gap(px(8.))
                    .max_h(px(240.))
                    .overflow_y_scroll()
                    .keyed_children(app.server_rows.servers, move |item| {
                        component(move |cx| self.entry(cx, item))
                    }),
            )
            .child_match(editing, move |&editing| {
                Some(component(move |cx| {
                    if editing {
                        return self.add(cx, add);
                    }
                    center()
                        .h(px(38.))
                        .gap(px(8.))
                        .border(px(1.))
                        .border_color(c.border)
                        .rounded(px(8.))
                        .bg(hover.map(move |h| if *h { c.hover } else { c.panel }))
                        .on_hover(move |value, cx| cx.set(hover, value))
                        .cursor_pointer()
                        .child(icon(icons::PLUS, 16.).text_color(c.accent))
                        .child(text(t("server-add")))
                        .on_click(move |cx| cx.set(add, true))
                }))
            })
            .child(
                row()
                    .gap(px(8.))
                    .text_size(px(12.))
                    .text_color(c.muted)
                    .when(app.home.is_phone(), |el| {
                        el.display(
                            app.panels
                                .viewport_height
                                .map(|h| show(*h >= PHONE_HINTS_HEIGHT)),
                        )
                    })
                    .child(icon(icons::LAPTOP, 15.))
                    .child(text(t("server-local-available"))),
            )
    }

    fn entry(self, cx: &mut Context<'_>, item: Signal<Server>) -> Div {
        let c = self.app.colors;
        let hover = cx.signal(false);
        row()
            .gap(px(10.))
            .px(px(12.))
            .h(px(62.))
            .flex_shrink(0.)
            .bg(hover.map(move |over| if *over { c.hover } else { c.input }))
            .rounded(px(10.))
            .child(
                row()
                    .gap(px(10.))
                    .h_full()
                    .min_w(px(0.))
                    .flex_1()
                    .cursor_pointer()
                    .on_hover(move |over, cx| cx.set(hover, over))
                    .on_click(move |cx| self.show(cx, Screen::Accounts(cx.read(item)?.clone())))
                    .child(
                        center()
                            .size(px(32.))
                            .rounded(px(9.))
                            .bg(c.selected)
                            .child(icon(icons::SERVER, 16.).text_color(c.accent)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .items_stretch()
                            .gap(px(4.))
                            .child(
                                text(item.map(|s| SharedString::from(s.name.clone())))
                                    .truncate()
                                    .font_weight(500),
                            )
                            .child(
                                text(item.map(|s| SharedString::from(s.address.clone())))
                                    .truncate()
                                    .text_size(px(11.))
                                    .text_color(c.muted),
                            ),
                    ),
            )
            .child(
                row()
                    .gap(px(2.))
                    .child(
                        ui::button(cx, c, icons::PENCIL, 15.)
                            .text_color(c.muted)
                            .on_click(move |cx| {
                                self.show(cx, Screen::Rename(cx.read(item)?.clone()))
                            }),
                    )
                    .child(
                        ui::button(cx, c, icons::TRASH_2, 15.)
                            .text_color(c.muted)
                            .on_click(move |cx| {
                                self.show(cx, Screen::Remove(cx.read(item)?.clone()))
                            }),
                    ),
            )
    }

    fn add(self, cx: &mut Context<'_>, adding: Signal<bool>) -> Div {
        use solor::{
            Length,
            style::{Align, FlexDirection},
            text::{TextInputAction, TextInputPurpose},
        };
        const INLINE: f32 = 480.;
        let app = self.app;
        let c = app.colors;
        let name = cx.signal(TextInputState::new(""));
        let address = cx.signal(TextInputState::new(""));
        let address_focus = FocusHandle::new();
        let submit = move |cx: &mut Context<'_>| {
            self.submit(
                cx,
                Change::Add {
                    address: cx.read(address)?.text().trim().to_owned(),
                    name: cx.read(name)?.text().trim().to_owned(),
                },
            )
        };
        let phone = app.home.is_phone();
        let width = app.panels.viewport_width;
        let field = |name, input, weight| {
            self.field(name, input).min_w(px(0.)).when(phone, |el| {
                el.flex_basis(width.map(|w| {
                    if *w >= INLINE {
                        px(0.).into()
                    } else {
                        Length::Auto
                    }
                }))
                .flex_grow(width.map(move |w| if *w >= INLINE { weight } else { 0. }))
            })
        };
        div()
            .items_stretch()
            .gap(px(12.))
            .when(phone, |el| {
                el.flex_direction(width.map(|w| {
                    if *w >= INLINE {
                        FlexDirection::Row
                    } else {
                        FlexDirection::Column
                    }
                }))
                .align_items(width.map(|w| {
                    if *w >= INLINE {
                        Align::End
                    } else {
                        Align::Stretch
                    }
                }))
            })
            .when(*cx.read(adding).expect("add server"), |el| {
                el.pt(px(16.)).border_t(px(1.)).border_color(c.border)
            })
            .child(field(
                "server-name",
                ui::text_input(app, name)
                    .auto_focus(!phone)
                    .submit_action(TextInputAction::Next)
                    .on_submit(move |_, cx| cx.focus(address_focus))
                    .placeholder(t("server-name-placeholder")),
                2.,
            ))
            .child(field(
                "server-address",
                ui::text_input(app, address)
                    .focus_handle(address_focus)
                    .purpose(TextInputPurpose::Url)
                    .submit_action(TextInputAction::Go)
                    .placeholder("https://design.example.com")
                    .on_submit(move |_, cx| submit(cx)),
                3.,
            ))
            .child(
                center()
                    .h(px(if phone { 44. } else { 38. }))
                    .when(phone, |el| el.px(px(18.)).flex_shrink(0.))
                    .rounded(px(8.))
                    .bg(c.accent)
                    .text_color(c.on_accent)
                    .cursor_pointer()
                    .child(text(self.busy.map(|busy| {
                        SharedString::from(t(if *busy {
                            "server-connecting"
                        } else {
                            "server-continue"
                        }))
                    })))
                    .on_click(submit),
            )
    }
}
