use super::{
    catalog::{Card, Crumb, Listing, Target},
    dialogs::Prompts,
    frames::Probe,
};
use crate::app::{App, Studio};
use anyhow::Result;
use rovar_core::session::FileSort;
use solor::{
    AsyncContext, Context, ScrollHandle, Signal, SignalVec, layout::Origin, text::TextInputState,
};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Device {
    Desktop,
    Tablet,
    Phone,
}

impl Device {
    fn current() -> Self {
        #[cfg(target_os = "android")]
        {
            if super::phone::is_phone() {
                Self::Phone
            } else {
                Self::Tablet
            }
        }
        #[cfg(target_family = "wasm")]
        {
            let Some(window) = web_sys::window() else {
                return Self::Desktop;
            };
            let nav = window.navigator();
            Self::browser(
                &nav.user_agent().unwrap_or_default(),
                nav.max_touch_points(),
            )
        }
        #[cfg(not(any(target_os = "android", target_family = "wasm")))]
        {
            Self::Desktop
        }
    }

    /// A narrow desktop window or a zoomed page still uses the desktop library.
    #[cfg(any(test, target_family = "wasm"))]
    fn browser(agent: &str, touches: i32) -> Self {
        if agent.contains("iPad") || (agent.contains("Macintosh") && touches > 1) {
            Self::Tablet
        } else if agent.contains("iPhone")
            || agent.contains("iPod")
            || (agent.contains("Android") && agent.contains("Mobile"))
        {
            Self::Phone
        } else if agent.contains("Android") {
            Self::Tablet
        } else {
            Self::Desktop
        }
    }

    fn initial(self) -> Section {
        if self == Self::Tablet {
            Section::ROOT
        } else {
            Section::Recent
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Section {
    Recent,
    Files(Option<Uuid>),
    Frames,
}

impl Section {
    pub const ROOT: Self = Self::Files(None);

    pub(crate) fn folder(self) -> Option<Uuid> {
        match self {
            Self::Files(id) => id,
            _ => None,
        }
    }
}

#[derive(Default)]
struct Location {
    page: usize,
    query: String,
    offset: Origin,
}

// Each top-level destination on a phone resumes independently. Folder
// ancestors stay in Navigation so Back still goes up the same path.
#[derive(Default)]
struct PhoneTabs {
    recent: Location,
    frames: Location,
    files: Location,
    folder: Option<Uuid>,
}

impl PhoneTabs {
    fn location(&mut self, section: Section) -> &mut Location {
        match section {
            Section::Recent => &mut self.recent,
            Section::Frames => &mut self.frames,
            Section::Files(_) => &mut self.files,
        }
    }
}

#[derive(Default)]
struct Navigation {
    parents: BTreeMap<Option<Uuid>, Location>,
    tabs: PhoneTabs,
    scroll: ScrollHandle,
}

impl Navigation {
    fn visit(
        &mut self,
        from: Section,
        to: Section,
        current: Location,
        ancestors: &BTreeSet<Uuid>,
        device: Device,
    ) -> Location {
        let (Section::Files(from), Section::Files(to)) = (from, to) else {
            if device == Device::Phone {
                if let Section::Files(id) = from {
                    self.tabs.folder = id;
                }
                *self.tabs.location(from) = current;
                if let Section::Files(id) = to
                    && id != self.tabs.folder
                {
                    self.parents.clear();
                    self.tabs.files = Location::default();
                }
                return std::mem::take(self.tabs.location(to));
            }
            self.parents.clear();
            return Location::default();
        };
        let restore = self.parents.remove(&to);
        let offset = current.offset;
        if from != to {
            self.parents.insert(from, current);
        }
        self.parents
            .retain(|id, _| to.is_some() && id.is_none_or(|id| ancestors.contains(&id)));
        // Only the desktop scrolls the workspace header along with the cards.
        restore.unwrap_or_else(|| Location {
            offset: if device == Device::Desktop {
                offset
            } else {
                Origin::default()
            },
            ..Location::default()
        })
    }
}

#[derive(Clone, Copy)]
pub struct Files {
    device: Device,
    pub(super) cards: SignalVec<Card>,
    pub(super) trail: SignalVec<Crumb>,
    pub(super) page: Signal<usize>,
    pub(super) entry_y: Signal<solor::Pixels>,
    pub(super) list_height: Signal<f32>,
    pub(super) total: Signal<usize>,
    pub(super) probe: Signal<Option<Probe>>,
    pub(crate) launch: Signal<Option<crate::present::Launch>>,
    navigation: Signal<Navigation>,
    pub(crate) searching: Signal<bool>,
    pub(crate) sort: Signal<FileSort>,
    pub(crate) section: Signal<Section>,
    // Some while the phone Settings tab is active. The live scroll handle
    // loses its metrics when a language or theme change remounts the UI.
    #[cfg(any(target_os = "android", target_family = "wasm"))]
    pub(crate) settings_origin: Signal<Option<Origin>>,
    pub(crate) query: Signal<TextInputState>,
    #[cfg(target_os = "android")]
    applied_query: Signal<String>,
    pub(crate) prompts: Prompts,
}

impl Files {
    pub fn new(cx: &mut Context<'_>) -> Self {
        let device = Device::current();
        let (scroll, list_height) = if device == Device::Desktop {
            (ScrollHandle::new(), cx.signal(0.))
        } else {
            let (scroll, metrics) = ScrollHandle::with_metrics_signal(cx);
            let height = metrics
                .derived(cx, |m| m.map_or(0., |m| m.viewport.height.get()))
                .expect("file list height");
            (scroll, height)
        };
        Self {
            device,
            cards: cx.signal_vec([]),
            trail: cx.signal_vec([]),
            page: cx.signal(0),
            entry_y: cx.signal(solor::px(0.)),
            list_height,
            total: cx.signal(0),
            probe: cx.signal(None),
            launch: cx.signal(None),
            navigation: cx.signal(Navigation {
                scroll,
                ..Default::default()
            }),
            searching: cx.signal(false),
            sort: cx.signal(Default::default()),
            section: cx.signal(device.initial()),
            #[cfg(any(target_os = "android", target_family = "wasm"))]
            settings_origin: cx.signal(None),
            query: cx.signal(TextInputState::new("")),
            #[cfg(target_os = "android")]
            applied_query: cx.signal(String::new()),
            prompts: Prompts::new(cx),
        }
    }

    pub fn is_phone(self) -> bool {
        self.device == Device::Phone
    }

    pub(crate) fn mobile(self) -> bool {
        self.device != Device::Desktop
    }

    pub(super) fn root_label(self) -> &'static str {
        if self.mobile() {
            "my-files"
        } else {
            "all-files"
        }
    }

    pub(crate) fn initial(self) -> Section {
        self.device.initial()
    }

    pub(crate) fn destination(self, app: App, cx: &Context<'_>) -> Result<Option<Uuid>> {
        Ok(if cx.read(app.state)?.tab().is_none() {
            cx.read(self.section)?.folder()
        } else {
            None
        })
    }

    pub fn sort(self, app: App, cx: &mut Context<'_>, sort: FileSort) -> Result<()> {
        if *cx.read(self.sort)? == sort {
            return Ok(());
        }
        cx.set(self.sort, sort)?;
        self.refresh(app, cx, 0)
    }

    pub fn refresh_current(self, app: App, cx: &mut Context<'_>) -> Result<()> {
        self.refresh(app, cx, *cx.read(self.page)?)
    }

    // Android's InputConnection writes directly to the text state, including
    // composing text. It doesn't go through the widget's key-change callback.
    #[cfg(target_os = "android")]
    pub(super) fn observe_search(self, cx: &mut Context<'_>, state: Signal<Studio>) -> Result<()> {
        // Consecutive IME edits can arrive before the last refresh has been
        // observed. Wake on edits, not just the first transition to dirty.
        let (send, receive) = async_channel::bounded(1);
        cx.subscribe(self.query, move |_| {
            let _ = send.try_send(());
        })?;
        cx.spawn(move |cx| async move {
            while receive.recv().await.is_ok() {
                // Navigation can already have restored a query, page and offset.
                let query = cx.read(self.query, |q| search_text(q).into_owned())?;
                if cx.read(self.applied_query, |applied| query != *applied)? {
                    cx.read(self.navigation, |n| n.scroll.scroll_to_percent(0.))??;
                    cx.set(self.entry_y, solor::px(0.))?;
                    cx.set(self.page, 0)?;
                    self.refresh_catalog(state, &cx)?;
                }
            }
            Ok(())
        });
        Ok(())
    }

    pub(super) fn scroll(self, cx: &Context<'_>) -> ScrollHandle {
        cx.read(self.navigation)
            .expect("file navigation")
            .scroll
            .clone()
    }

    #[cfg(any(target_os = "android", target_family = "wasm"))]
    pub(crate) fn show_settings(self, cx: &mut Context<'_>) -> Result<()> {
        if cx.read(self.settings_origin)?.is_none() {
            let offset = self
                .scroll(cx)
                .metrics()
                .map(|m| m.offset)
                .unwrap_or_default();
            cx.set(self.settings_origin, Some(offset))?;
        }
        Ok(())
    }

    #[cfg(any(target_os = "android", target_family = "wasm"))]
    pub(super) fn resume_library(self, cx: &mut Context<'_>) -> Result<()> {
        if let Some(offset) = *cx.read(self.settings_origin)? {
            self.scroll(cx).scroll_to_offset(offset)?;
            cx.set(self.settings_origin, None)?;
        }
        Ok(())
    }

    pub(super) fn navigate(self, app: App, cx: &mut Context<'_>, section: Section) -> Result<()> {
        let target = if self.is_phone()
            && section == Section::ROOT
            && !matches!(cx.read(self.section)?, Section::Files(_))
        {
            Section::Files(cx.read(self.navigation)?.tabs.folder)
        } else {
            section
        };
        self.navigate_to(app, cx, target, None)
    }

    pub(super) fn navigate_to(
        self,
        app: App,
        cx: &mut Context<'_>,
        section: Section,
        reveal: Option<&Target>,
    ) -> Result<()> {
        cx.focus(app.focus)?;
        cx.set(app.menu, None)?;
        let from = *cx.read(self.section)?;
        let scroll = self.scroll(cx);
        let offset = scroll.metrics().map(|m| m.offset).unwrap_or_default();
        #[cfg(any(target_os = "android", target_family = "wasm"))]
        let offset = if let Some(saved) = *cx.read(self.settings_origin)? {
            cx.set(self.settings_origin, None)?;
            saved
        } else {
            offset
        };
        let current = Location {
            page: *cx.read(self.page)?,
            query: search_text(cx.read(self.query)?).into_owned(),
            offset,
        };
        let ancestors = {
            let s = cx.read(app.state)?;
            let session = s.library.session.borrow();
            session
                .folders
                .trail(s.source_id(), section.folder())
                .into_iter()
                .map(|folder| folder.id)
                .collect()
        };
        let mut next = cx.update_in_place(self.navigation, |nav| {
            nav.visit(from, section, current, &ancestors, self.device)
        })?;
        if reveal.is_some() {
            next = Location::default();
        }
        scroll.scroll_to_offset(next.offset)?;
        cx.set(self.entry_y, next.offset.y)?;
        cx.set(self.searching, self.is_phone() && !next.query.is_empty())?;
        cx.update_in_place(self.query, |v| *v = TextInputState::new(next.query))?;
        cx.set(self.section, section)?;
        self.refresh_at(app, cx, next.page, reveal)
    }

    pub(crate) fn back(self, app: App, cx: &mut Context<'_>) -> Result<bool> {
        #[cfg(any(target_os = "android", target_family = "wasm"))]
        if cx.read(self.settings_origin)?.is_some() {
            self.resume_library(cx)?;
            cx.focus(app.focus)?;
            return Ok(true);
        }
        if *cx.read(self.searching)? || !search_text(cx.read(self.query)?).is_empty() {
            cx.focus(app.focus)?;
            cx.set(self.searching, false)?;
            cx.update_in_place(self.query, |q| *q = TextInputState::new(""))?;
            self.refresh(app, cx, 0)?;
        } else if let Some(id) = cx.read(self.section)?.folder() {
            let studio = cx.read(app.state)?;
            let parent = studio
                .library
                .session
                .borrow()
                .folders
                .get(studio.source_id(), id)
                .and_then(|f| f.parent);
            self.navigate(app, cx, Section::Files(parent))?;
        } else if self.mobile() && *cx.read(self.section)? != self.initial() {
            self.navigate(app, cx, self.initial())?;
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    fn reset(self, cx: &AsyncContext) -> Result<()> {
        #[cfg(any(target_os = "android", target_family = "wasm"))]
        cx.set(self.settings_origin, None)?;
        cx.set(self.page, 0)?;
        cx.set(self.entry_y, solor::px(0.))?;
        cx.set(self.section, self.initial())?;
        cx.set(self.probe, None)?;
        cx.set(self.launch, None)?;
        cx.set(self.prompts.open, false)?;
        cx.set(self.searching, false)?;
        cx.update_in_place(self.navigation, |nav| {
            nav.parents.clear();
            nav.tabs = PhoneTabs::default();
            nav.scroll.scroll_to_percent(0.)
        })??;
        cx.update_in_place(self.query, |q| *q = TextInputState::new(""))
    }

    #[cfg(target_family = "wasm")]
    pub fn signed_out(self, cx: &AsyncContext) -> Result<()> {
        self.reset(cx)?;
        cx.set(self.total, 0)?;
        cx.splice(self.trail, 0..cx.items(self.trail, |rows| rows.len())?, [])?;
        cx.splice(self.cards, 0..cx.items(self.cards, |rows| rows.len())?, [])
    }

    pub fn switch_workspace(self, state: Signal<Studio>, cx: &AsyncContext) -> Result<()> {
        self.reset(cx)?;
        self.refresh_catalog(state, cx)
    }

    pub fn refresh_catalog(self, state: Signal<Studio>, cx: &AsyncContext) -> Result<()> {
        if cx.read(state, |s| s.active.is_some())? {
            return Ok(());
        }
        let query = cx.read(self.query, |q| search_text(q).into_owned())?;
        let section = cx.read(self.section, |v| *v)?;
        let sort = cx.read(self.sort, |v| *v)?;
        let page = cx.read(self.page, |v| *v)?;
        let listing = cx.read(state, |s| {
            Listing::load(s, section, &query, sort, page, self.device, None)
        })?;
        #[cfg(target_os = "android")]
        cx.set(self.applied_query, query)?;
        cx.set(self.section, listing.section)?;
        cx.set(self.total, listing.total)?;
        cx.set(self.page, listing.page)?;
        cx.set(self.probe, listing.probe)?;
        replace_changed(cx, self.trail, listing.trail, PartialEq::eq)?;
        replace_changed(cx, self.cards, listing.cards, Card::same)
    }

    pub(super) fn refresh(self, app: App, cx: &mut Context<'_>, page: usize) -> Result<()> {
        if page != *cx.read(self.page)? {
            cx.read(self.navigation)?.scroll.scroll_to_percent(0.)?;
            cx.set(self.entry_y, solor::px(0.))?;
        }
        self.refresh_at(app, cx, page, None)
    }

    fn refresh_at(
        self,
        app: App,
        cx: &mut Context<'_>,
        page: usize,
        reveal: Option<&Target>,
    ) -> Result<()> {
        let query = search_text(cx.read(self.query)?);
        let listing = Listing::load(
            cx.read(app.state)?,
            *cx.read(self.section)?,
            &query,
            *cx.read(self.sort)?,
            page,
            self.device,
            reveal,
        );
        #[cfg(target_os = "android")]
        cx.set(self.applied_query, query.into_owned())?;
        cx.set(self.section, listing.section)?;
        cx.set(self.total, listing.total)?;
        cx.set(self.page, listing.page)?;
        cx.set(self.probe, listing.probe)?;
        let current = self.trail.items(cx)?;
        if current.len() != listing.trail.len()
            || current
                .iter()
                .zip(&listing.trail)
                .any(|(&item, crumb)| cx.read(item).ok() != Some(crumb))
        {
            self.trail.splice(0..current.len(), listing.trail, cx)?;
        }
        let len = listing.cards.len();
        for (i, card) in listing.cards.into_iter().enumerate() {
            let existing = self.cards.items(cx)?[i..]
                .iter()
                .position(|&key| cx.read(key).is_ok_and(|old| old.same(&card)));
            match existing {
                Some(0) => {}
                Some(offset) => self.cards.move_item(i + offset, i, cx)?,
                None => {
                    self.cards.insert(i, card, cx)?;
                }
            }
        }
        let previous = self.cards.items(cx)?.len();
        if previous > len {
            self.cards.splice(len..previous, [], cx)?;
        }
        Ok(())
    }
}

pub(super) fn search_text(input: &TextInputState) -> Cow<'_, str> {
    if cfg!(target_os = "android") && input.preedit().is_some() {
        Cow::Owned(input.display_segments().concat())
    } else {
        Cow::Borrowed(input.text())
    }
}

fn replace_changed<T: 'static>(
    cx: &AsyncContext,
    rows: SignalVec<T>,
    next: Vec<T>,
    equal: impl Fn(&T, &T) -> bool,
) -> Result<()> {
    let keys = cx.items(rows, |items| items.to_vec())?;
    let mut prefix = 0;
    for (&key, value) in keys.iter().zip(&next) {
        if !cx.read(key, |old| equal(old, value))? {
            break;
        }
        prefix += 1;
    }
    if prefix == keys.len() && prefix == next.len() {
        return Ok(());
    }
    let mut suffix = 0;
    for (&key, value) in keys[prefix..].iter().rev().zip(next[prefix..].iter().rev()) {
        if !cx.read(key, |old| equal(old, value))? {
            break;
        }
        suffix += 1;
    }
    let keep = next.len() - prefix - suffix;
    cx.splice(
        rows,
        prefix..keys.len() - suffix,
        next.into_iter().skip(prefix).take(keep),
    )
}

#[cfg(test)]
mod tests {
    use super::{Device, Location, Navigation, Section};
    use solor::{layout::Origin, px};
    use uuid::Uuid;

    #[test]
    fn folders_restore_the_parent_page_search_and_scroll_together() {
        let id = Uuid::from_u128(1);
        let folder = Section::Files(Some(id));
        for device in [Device::Desktop, Device::Phone, Device::Tablet] {
            let mut nav = Navigation::default();
            let root = Location {
                page: 1,
                query: "trail".into(),
                offset: Origin {
                    x: px(0.),
                    y: px(262.),
                },
            };
            let mut inside = nav.visit(Section::ROOT, folder, root, &[id].into(), device);
            assert_eq!(inside.page, 0);
            assert!(inside.query.is_empty());
            assert_eq!(
                inside.offset.y,
                px(if device == Device::Desktop { 262. } else { 0. })
            );
            inside.offset.y = px(40.);
            let restored = nav.visit(folder, Section::ROOT, inside, &Default::default(), device);
            assert_eq!(restored.page, 1);
            assert_eq!(restored.query, "trail");
            assert_eq!(restored.offset.y, px(262.));
            assert!(nav.parents.is_empty());
        }
    }

    #[test]
    fn phone_tabs_keep_their_page_and_folder_history() {
        let id = Uuid::from_u128(7);
        let folder = Section::Files(Some(id));
        let mut nav = Navigation::default();
        let at = |page| Location {
            page,
            ..Location::default()
        };
        let mut visit =
            |from, to, location| nav.visit(from, to, location, &[id].into(), Device::Phone);
        assert_eq!(visit(Section::Recent, Section::ROOT, at(2)).page, 0);
        assert_eq!(visit(Section::ROOT, folder, at(1)).page, 0);
        let mut inside = at(3);
        inside.offset.y = px(65.);
        assert_eq!(visit(folder, Section::Frames, inside).page, 0);
        assert_eq!(visit(Section::Frames, Section::Recent, at(5)).page, 2);
        assert_eq!(visit(Section::Recent, Section::Frames, at(0)).page, 5);
        let resumed = visit(Section::Frames, folder, at(0));
        assert_eq!(resumed.page, 3);
        assert_eq!(resumed.offset.y, px(65.));
        assert_eq!(visit(folder, Section::ROOT, resumed).page, 1);
    }

    #[test]
    fn browser_layout_follows_the_device_not_the_window_width() {
        for (agent, touches, device) in [
            ("X11; Linux x86_64", 0, Device::Desktop),
            ("Windows NT 10.0; Win64; x64", 10, Device::Desktop),
            ("Macintosh; Intel Mac OS X", 0, Device::Desktop),
            ("Macintosh; Intel Mac OS X", 5, Device::Tablet),
            ("iPad; CPU OS", 5, Device::Tablet),
            ("iPhone; CPU iPhone OS", 5, Device::Phone),
            ("Linux; Android 14; Tablet Chrome", 10, Device::Tablet),
            ("Linux; Android 14; Chrome Mobile", 10, Device::Phone),
        ] {
            assert_eq!(Device::browser(agent, touches), device);
        }
        assert_eq!(Device::Desktop.initial(), Section::Recent);
        assert_eq!(Device::Phone.initial(), Section::Recent);
        assert_eq!(Device::Tablet.initial(), Section::ROOT);
    }
}
