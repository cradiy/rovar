mod library;
mod panel;
mod prompt;

pub use library::{Catalog, Origin, Task};
pub use panel::{drag_preview, view};
use prompt::Prompt;
pub use prompt::dialog;

use crate::{
    app::{App, Studio},
    canvas,
    document::{self, Canvas},
    layers,
};
use anyhow::{Context as _, Result};
use rovar_core::{
    components::{self, Definition},
    editor::Placement,
    geometry::{Point, point},
    paint::Palette,
    tools::Tool,
};
use rovar_i18n::{message, t};
use solor::{Context, Signal, text::TextInputState};
use solor_widgets::MenuItem;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Document,
    Library,
}

impl Scope {
    pub fn key(self) -> &'static str {
        match self {
            Self::Document => "assets-document",
            Self::Library => "assets-local",
        }
    }
    pub fn palette(self, s: &Studio) -> Option<&Palette> {
        match self {
            Self::Document => Some(&s.editor()?.pages.colors),
            Self::Library => s.catalog.colors.as_ref(),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Panel {
    pub sidebar: Signal<bool>,
    pub visible: Signal<bool>,
    pub scope: Signal<Scope>,
    pub query: Signal<TextInputState>,
    pub styles: crate::inspector::StyleEditor,
    pub can_create: Signal<bool>,
    pub can_save: Signal<bool>,
    pub inspector: Signal<bool>,
    prompt: Signal<Prompt>,
    open: Signal<bool>,
    name: Signal<TextInputState>,
    drag: Signal<Option<panel::Drag>>,
}

impl Panel {
    #[cfg(any(unix, windows))]
    pub(crate) fn busy(self, cx: &solor::ReadContext<'_>) -> Result<bool> {
        Ok(*cx.read(self.open)? || *cx.read(self.styles.open)? || cx.read(self.drag)?.is_some())
    }

    pub fn new(cx: &mut Context<'_>, state: Signal<Studio>) -> Self {
        Self {
            sidebar: cx.signal(true),
            visible: cx.signal(false),
            scope: cx.signal(Scope::Document),
            query: cx.signal(TextInputState::new("")),
            styles: crate::inspector::StyleEditor::new(cx),
            inspector: cx.signal(true),
            can_create: state
                .derived(cx, |s| {
                    s.gesture.idle() && s.editor().is_some_and(Canvas::can_create_component)
                })
                .expect("create component"),
            can_save: state
                .derived(cx, |s| {
                    s.catalog.origin.is_some()
                        && !s.catalog.busy
                        && s.gesture.idle()
                        && s.editor().is_some_and(|e| {
                            let ids = e.selection_ids();
                            !ids.is_empty() && ids.iter().all(|&id| e.layer_editable(id))
                        })
                })
                .expect("save component"),
            prompt: cx.signal(Prompt::Save(None)),
            open: cx.signal(false),
            name: cx.signal(TextInputState::new("")),
            drag: cx.signal(None),
        }
    }

    pub fn prompt_active(self, cx: &Context<'_>) -> Result<bool> {
        Ok(*cx.read(self.open)? || *cx.read(self.styles.open)?)
    }

    pub fn show(self, cx: &mut Context<'_>, scope: Scope) -> Result<()> {
        cx.set(self.sidebar, true)?;
        cx.set(self.scope, scope)?;
        cx.set(self.visible, true)
    }
}

pub fn create(app: App, cx: &mut Context<'_>) -> Result<()> {
    if !*cx.read(app.assets.can_create)? {
        return Ok(());
    }
    layers::edit(app, cx, |e, shaper| {
        let ids = e.selection_ids();
        let name = if ids.len() > 1 {
            message("group-name", &[("id", e.next_id.to_string())])
        } else {
            layers::label(e, *ids.first().context("Missing selection")?)
        };
        let name = if name.trim().is_empty() {
            t("asset-default-name").into()
        } else {
            name
        };
        e.create_component(
            e.resolved_page(canvas::measure(shaper))?,
            name.chars().take(200).collect(),
        )?;
        e.reveal_selected_layer();
        Ok(true)
    })?;
    app.assets.show(cx, Scope::Document)
}

fn center(app: App, cx: &Context<'_>) -> Result<Option<Point>> {
    let s = cx.read(app.state)?;
    let size = s.gesture.size.get();
    let (left, right) = canvas::insets(app, cx)?;
    Ok(s.editor().map(|e| {
        e.view.unproject(point(
            (size.width.get() + left - right) * 0.5,
            size.height.get() * 0.5,
        ))
    }))
}

fn offset(e: &Canvas, id: &str, center: Point) -> Result<Point> {
    let d = e.pages.components.get(id).context("Unknown component")?;
    let rect = components::bounds(&d.page, d.root).context("Missing component root")?;
    Ok(center - point(rect.width * 0.5, rect.height * 0.5))
}

pub fn edit_main(app: App, cx: &mut Context<'_>, id: &str) -> Result<()> {
    let Some(center) = center(app, cx)? else {
        return Ok(());
    };
    cx.set(app.assets.visible, false)?;
    layers::edit(app, cx, |e, shaper| {
        if let Some((page, root)) = e.component_master(id) {
            e.switch_page(&page, canvas::measure(shaper))?;
            e.select_layer(Some(root));
            e.reveal_selected_layer();
        } else {
            e.insert_component(Placement::Main(id), offset(e, id, center)?)?;
        }
        Ok(true)
    })
}

fn insert(app: App, cx: &mut Context<'_>, scope: Scope, id: &str, at: Option<Point>) -> Result<()> {
    let Some(center) = at.or(center(app, cx)?) else {
        return Ok(());
    };
    let s = cx.read(app.state)?;
    let Some(e) = s.editor() else { return Ok(()) };
    let known = match scope {
        Scope::Document => Some(id),
        Scope::Library => e.pages.library_component(id),
    };
    if let Some(id) = known.map(str::to_owned) {
        return layers::edit(app, cx, |e, _| {
            e.tools.choose(Tool::Move);
            e.insert_component(Placement::Instance(&id), offset(e, &id, center)?)?;
            Ok(true)
        });
    }
    let Some(entry) = s
        .catalog
        .entry(id)
        .filter(|e| e.error.is_none() && !s.catalog.busy)
        .cloned()
    else {
        return Ok(());
    };
    let owner = s.editing_page();
    let source = s.catalog.origin.clone();
    let path = entry.path;
    let origin = center - point(entry.size[0] * 0.5, entry.size[1] * 0.5);
    cx.focus(app.focus)?;
    cx.update_in_place(app.state, |s| {
        s.cancel_gesture();
        s.catalog.busy = true;
    })?;
    cx.spawn(move |cx| async move {
        let loaded = document::load_component(path).await.and_then(|doc| {
            Definition::from_library(entry.id.clone(), entry.name, doc.first_page().clone())
        });
        let result = cx.update_in_place(app.state, |s| -> Result<()> {
            if s.catalog.origin != source {
                return Ok(());
            }
            s.catalog.busy = false;
            let definition = loaded.inspect_err(|error| {
                if let Some(item) = s
                    .catalog
                    .entries
                    .iter_mut()
                    .find(|item| item.id == entry.id)
                {
                    item.error = Some(format!("{error:#}"));
                }
            })?;
            if s.editing_page() == owner
                && s.gesture.idle()
                && s.scrub.is_none()
                && let Some(e) = s.editor_mut()
            {
                e.tools.choose(Tool::Move);
                e.insert_component(Placement::Library(&definition), origin)?;
                s.changed();
            }
            Ok(())
        })?;
        if let Err(error) = result {
            log::warn!("Could not insert component: {error:#}");
            cx.update_in_place(app.state, |s| s.catalog.error = format!("{error:#}"))?;
        }
        Ok(())
    })
    .detach();
    Ok(())
}

pub fn save_selection(app: App, cx: &mut Context<'_>) -> Result<()> {
    if !*cx.read(app.assets.can_save)? {
        return Ok(());
    }
    let name = cx
        .read(app.state)?
        .editor()
        .and_then(|e| {
            let ids = e.selection_ids();
            (ids.len() == 1).then(|| layers::label(e, *ids.first().unwrap()))
        })
        .unwrap_or_else(|| t("asset-default-name").to_owned());
    app.assets.show(cx, Scope::Library)?;
    prompt::begin(app, cx, Prompt::Save(None), name)
}

fn selected(s: &Studio) -> Option<(usize, &rovar_core::components::Binding)> {
    let e = s.editor()?;
    let (root, binding) = e.selected_component()?;
    (s.gesture.idle() && e.layer_editable(root)).then_some((root, binding))
}

pub fn menu(app: App) -> MenuItem {
    MenuItem::submenu(
        t("assets-components"),
        vec![
            MenuItem::action(t("component-create"), move |cx| create(app, cx))
                .icon("component")
                .disabled(app.assets.can_create.map(|enabled| !enabled)),
            MenuItem::action(t("component-save-local"), move |cx| save_selection(app, cx))
                .icon("save")
                .disabled(app.assets.can_save.map(|enabled| !enabled)),
            MenuItem::separator(),
            MenuItem::action(t("component-edit-main"), move |cx| {
                if let Some((_, binding)) = selected(cx.read(app.state)?) {
                    let id = binding.component.clone();
                    edit_main(app, cx, &id)?;
                }
                Ok(())
            })
            .icon("pencil")
            .disabled(app.state.map(|s| selected(s).is_none_or(|(_, b)| b.master))),
            MenuItem::action(t("component-reset"), move |cx| {
                layers::edit(app, cx, |e, _| {
                    let Some((root, binding)) = e.selected_component() else {
                        return Ok(false);
                    };
                    if binding.master {
                        return Ok(false);
                    }
                    e.reset_instance(root)?;
                    Ok(true)
                })
            })
            .icon("rotate-cw")
            .disabled(app.state.map(|s| {
                selected(s).is_none_or(|(root, b)| {
                    b.master
                        || s.editor().is_none_or(|e| {
                            e.descendants(&[root].into())
                                .iter()
                                .any(|&id| !e.layer_editable(id))
                        })
                })
            })),
            MenuItem::action(t("component-detach"), move |cx| {
                layers::edit(app, cx, |e, _| {
                    let Some((root, _)) = e.selected_component() else {
                        return Ok(false);
                    };
                    Ok(e.detach_component(root))
                })
            })
            .icon("unlink")
            .disabled(app.state.map(|s| selected(s).is_none())),
        ],
    )
    .icon("component")
}
