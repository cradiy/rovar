use super::{Request, Tab, Window};
use crate::{
    app::{App, Documents},
    storage::Startup,
    ui::{self, Palette},
};
use anyhow::Result;
use solor::{
    AsyncContext, Context, Pixels, Styled, Ui, component, div, image,
    layout::{Origin, Size},
    px,
    style::ObjectFit,
    text,
};
use solor_platform::{
    DragSourceWindowPolicy, SystemDragEnd, SystemDragEvent, SystemDragOptions, SystemDragResponse,
    WindowHandle,
};
use solor_widgets::{TabDetachOutcome, TabStrip};
use std::path::PathBuf;
use uuid::Uuid;

pub(super) struct Drag {
    pub(super) source: u64,
    tab: Uuid,
    session: Option<solor_platform::SystemDragSession>,
    #[cfg(target_os = "linux")]
    grabbed: bool,
    width: Pixels,
    index: Option<usize>,
}

// Hold the live editor outside both tab strips until the drop or cancellation.
pub(super) struct Delivery {
    pub(super) source: u64,
    pub(super) target: u64,
    pub(super) tab: Tab,
    from: usize,
    index: Option<usize>,
}

impl Window {
    pub(crate) fn bind_tabs(&self, app: App, cx: &mut Context<'_>, strip: TabStrip) -> TabStrip {
        let (handle, track) = {
            let windows = self.desktop.windows.borrow();
            let entry = &windows[&self.id];
            (entry.handle.clone(), entry.strip.clone())
        };
        let target = self.clone();
        handle
            .set_system_drag_handler(move |event| target.hover(event))
            .bind_to(cx);
        let source = self.clone();
        strip.handle(&track).on_detach_drag(move |request, cx| {
            let desktop = &source.desktop;
            let state = cx.read(app.state)?;
            let Some(tab) = state.tabs.get(request.index) else {
                return Ok(TabDetachOutcome::KeepLocal);
            };
            if desktop.drag.borrow().is_some()
                || desktop.delivery.borrow().is_some()
                || tab.exporting
                || tab.closing
                || state.quitting
            {
                return Ok(TabDetachOutcome::KeepLocal);
            }
            let preview = tab
                .file
                .preview
                .as_ref()
                .map(|name| state.library.directory.join("previews").join(name));
            let title = tab.file.title.clone();
            let colors = app.colors;
            let icon = component(move |_| drag_card(title, preview, colors));
            let options = SystemDragOptions::new()
                .source_window(if request.is_last_tab {
                    DragSourceWindowPolicy::HideWhileNative
                } else {
                    DragSourceWindowPolicy::KeepVisible
                })
                .icon_size(Size {
                    width: px(302.),
                    height: px(208.),
                })
                .icon_hotspot(Origin {
                    x: px(151.),
                    y: px(20.),
                });
            let token = tab.token;
            *desktop.drag.borrow_mut() = Some(Drag {
                source: source.id,
                tab: token,
                session: None,
                #[cfg(target_os = "linux")]
                grabbed: false,
                width: request.tab_width,
                index: None,
            });
            let window = source.clone();
            let drag = desktop.platform.start_system_drag(
                &handle,
                options,
                Some((Ui::new().with_assets(ui::Icons), icon)),
                move |end| window.finish_drag(token, end),
            );
            match drag {
                Ok(session) => {
                    if !request.is_last_tab {
                        // Serialize removal with any save or reload already in flight.
                        state.request(Request::DetachTab(token));
                    }
                    #[cfg(target_os = "linux")]
                    {
                        // A compositor may ignore start_drag without sending cancelled.
                        // The check must outlive the removed tab, but never time out a grab.
                        let window = source.clone();
                        let id = session.id();
                        cx.spawn(move |_| async move {
                            solor_io::sleep(std::time::Duration::from_millis(500)).await?;
                            let refused = window.desktop.drag.borrow().as_ref().is_some_and(|d| {
                                !d.grabbed && d.session.as_ref().is_some_and(|s| s.id() == id)
                            });
                            if refused {
                                window.cancel_drag();
                            }
                            Ok(())
                        })
                        .detach();
                    }
                    if let Some(drag) = desktop.drag.borrow_mut().as_mut() {
                        drag.session = Some(session);
                    }
                }
                Err(error) => {
                    desktop.drag.take();
                    log::warn!("Could not start tab drag: {error:#}");
                    return Ok(TabDetachOutcome::KeepLocal);
                }
            }
            Ok(TabDetachOutcome::Taken)
        })
    }

    #[cfg(target_os = "linux")]
    pub(in crate::app) fn pointer_left(&self) {
        if let Some(drag) = self.desktop.drag.borrow_mut().as_mut()
            && drag.source == self.id
        {
            drag.grabbed = true;
        }
    }

    pub(in crate::app) fn cancel_drag(&self) -> bool {
        let session = self
            .desktop
            .drag
            .borrow()
            .as_ref()
            .filter(|drag| drag.source == self.id)
            .and_then(|drag| drag.session.clone().map(|session| (drag.tab, session)));
        if let Some((token, session)) = session {
            self.finish_drag(token, SystemDragEnd::Cancelled);
            session.cancel();
            return true;
        }
        false
    }

    fn hover(&self, event: SystemDragEvent) -> SystemDragResponse {
        let mut active = self.desktop.drag.borrow_mut();
        let Some(drag) = active.as_mut() else {
            return SystemDragResponse::reject();
        };
        #[cfg(target_os = "linux")]
        {
            drag.grabbed = true;
        }
        let windows = self.desktop.windows.borrow();
        let Some(target) = windows.get(&self.id) else {
            return SystemDragResponse::reject();
        };
        let strip = &target.strip;
        let position = match &event {
            SystemDragEvent::Enter { position, .. }
            | SystemDragEvent::Move { position, .. }
            | SystemDragEvent::Drop { position, .. } => *position,
            SystemDragEvent::Leave { .. } => {
                strip.set_external_hover(None);
                return SystemDragResponse::reject();
            }
        };
        let over = strip.contains_view_point(position, px(14.));
        if matches!(event, SystemDragEvent::Drop { .. }) {
            drag.index = over
                .then(|| strip.insertion_index_for_view_x(position.x, false))
                .flatten();
            strip.set_external_hover(None);
        } else {
            strip.set_external_hover_view_x(over.then_some(position.x), Some(drag.width), false);
        }
        SystemDragResponse { accept: over }
    }

    fn finish_drag(&self, token: Uuid, end: SystemDragEnd) {
        let Some(drag) = self
            .desktop
            .drag
            .borrow_mut()
            .take_if(|d| d.source == self.id && d.tab == token)
        else {
            return;
        };
        let windows = self.desktop.windows.borrow();
        for window in windows.values() {
            window.strip.set_external_hover(None);
        }
        let target = match end {
            SystemDragEnd::Dropped { target, .. } => {
                let Some((&id, _)) = windows.iter().find(|(_, w)| w.handle == target) else {
                    self.return_delivery(self.id);
                    return;
                };
                Some(id)
            }
            SystemDragEnd::Unaccepted => None,
            SystemDragEnd::Cancelled => {
                self.return_delivery(self.id);
                return;
            }
        };
        self.send(
            self.id,
            Request::Transfer {
                tab: drag.tab,
                target,
                index: drag.index,
            },
        );
    }

    pub(super) fn return_delivery(&self, target: u64) {
        let mut slot = self.desktop.delivery.borrow_mut();
        if let Some(delivery) = slot.as_mut()
            && delivery.target == target
        {
            delivery.target = delivery.source;
            delivery.index = Some(delivery.from);
            self.send(delivery.source, Request::Receive);
        }
    }
}

fn drag_card(title: String, preview: Option<PathBuf>, c: Palette) -> solor::Div {
    let mut cover = ui::center()
        .w_full()
        .flex_1()
        .min_h(px(0.))
        .bg(c.workspace)
        .rounded(px(7.))
        .overflow_hidden();
    cover = match preview {
        Some(path) => cover.child(
            image(path)
                .absolute()
                .inset(px(0.))
                .w_full()
                .h_full()
                .object_fit(ObjectFit::Contain),
        ),
        None => cover.child(ui::icon("frame", 30.).text_color(c.muted)),
    };
    div()
        .w_full()
        .h_full()
        .p(px(10.))
        .rounded(px(12.))
        .border(px(1.))
        .border_color(c.border)
        .gap(px(10.))
        .bg(c.surface)
        .child(
            ui::row()
                .gap(px(8.))
                .w_full()
                .text_color(c.text)
                .child(ui::icon("pen-tool", 15.))
                .child(text(title).text_size(px(12.)).truncate()),
        )
        .child(cover)
}

impl Documents {
    pub(in crate::app) fn detach_tab(&self, cx: &AsyncContext, token: Uuid) -> Result<()> {
        let desktop = &self.window.desktop;
        if desktop
            .drag
            .borrow()
            .as_ref()
            .is_some_and(|d| d.source == self.window.id && d.tab == token)
            && desktop.delivery.borrow().is_none()
        {
            self.stage_tab(cx, token)?;
        }
        Ok(())
    }

    fn stage_tab(&self, cx: &AsyncContext, token: Uuid) -> Result<()> {
        let delivery = cx.update_in_place(self.state, |s| {
            let from = s
                .tabs
                .iter()
                .position(|tab| tab.token == token && !tab.exporting && !tab.closing)?;
            let active = s.active == Some(from);
            let tab = s.remove(from);
            if active && !s.tabs.is_empty() {
                s.activate(Some(from.min(s.tabs.len() - 1)));
            }
            Some(Delivery {
                source: self.window.id,
                target: self.window.id,
                from,
                index: Some(from),
                tab,
            })
        })?;
        if let Some(delivery) = delivery {
            let from = delivery.from;
            self.window.desktop.delivery.replace(Some(delivery));
            cx.splice(self.headers, from..from + 1, [])?;
        }
        Ok(())
    }

    pub(in crate::app) fn transfer(
        &self,
        cx: &AsyncContext,
        token: Uuid,
        destination: Option<u64>,
        index: Option<usize>,
    ) -> Result<()> {
        let desktop = &self.window.desktop;
        let target = destination.unwrap_or_else(|| desktop.next.get());
        // A single tab stays in its hidden window. A quick drop can also
        // arrive before the source has processed the detach request.
        let detached = desktop.delivery.borrow().is_some();
        if !detached {
            self.stage_tab(cx, token)?;
        }
        {
            let mut slot = desktop.delivery.borrow_mut();
            let Some(delivery) = slot
                .as_mut()
                .filter(|d| d.source == self.window.id && d.tab.token == token)
            else {
                return Ok(());
            };
            delivery.target = target;
            delivery.index = if !detached && target == self.window.id {
                index.map(|i| i - usize::from(i > delivery.from))
            } else {
                index
            };
        }
        if target != self.window.id {
            cx.update_in_place(self.images, crate::media::Images::prune)?;
        }
        if destination.is_none() {
            let startup = Startup {
                library: cx.read(self.state, |s| s.library.clone())?,
                warning: String::new(),
                unlisted: Default::default(),
            };
            if let Err(error) = desktop.open(startup, Ui::new()) {
                self.window.return_delivery(target);
                return Err(error);
            }
        } else if !self.window.send(target, Request::Receive) {
            self.window.return_delivery(target);
        }
        Ok(())
    }

    pub(in crate::app) fn receive(&self, cx: &AsyncContext, handle: &WindowHandle) -> Result<()> {
        let Some(delivery) = self
            .window
            .desktop
            .delivery
            .borrow_mut()
            .take_if(|d| d.target == self.window.id)
        else {
            return Ok(());
        };
        let header = delivery.tab.header();
        let index = cx.update_in_place(self.state, |s| {
            s.activate(None);
            let end = s.tabs.len();
            let index = delivery.index.unwrap_or(end).min(end);
            s.tabs.insert(index, delivery.tab);
            s.next = s.next.max(s.tabs.len() + 1);
            s.window.publish(&s.tabs);
            s.activate(Some(index));
            s.request(if s.quitting {
                Request::Quit
            } else {
                Request::Change
            });
            index
        })?;
        cx.splice(self.headers, index..index, [header])?;
        if delivery.source != self.window.id {
            handle.activate();
            self.window.send(delivery.source, Request::Transferred);
        }
        Ok(())
    }
}
