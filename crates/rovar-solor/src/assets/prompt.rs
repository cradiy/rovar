use super::{App, Scope, Studio, Task, canvas};
use crate::ui;
use anyhow::{Context as _, Result};
use rovar_i18n::t;
use solor::{Context, SharedString, Styled, component, div, px, text, text::TextInputState};
use solor_widgets::Dialog;

#[derive(Clone, PartialEq)]
pub(super) enum Prompt {
    Save(Option<String>),
    Rename(Scope, String),
    Delete(Scope, String),
}

pub(super) fn begin(app: App, cx: &mut Context<'_>, prompt: Prompt, name: String) -> Result<()> {
    let p = app.assets;
    cx.update_in_place(app.state, Studio::cancel_gesture)?;
    cx.set(p.prompt, prompt)?;
    cx.update_in_place(p.name, |field| {
        *field = TextInputState::new(name);
        field.select_all();
    })?;
    cx.set(p.open, true)
}

fn submit(app: App, cx: &mut Context<'_>) -> Result<()> {
    let p = app.assets;
    let name = cx.read(p.name)?.text().trim().to_owned();
    let prompt = cx.read(p.prompt)?.clone();
    if !matches!(prompt, Prompt::Delete(..)) && (name.is_empty() || name.chars().count() > 200) {
        return Ok(());
    }
    let shaper = cx.text_shaper();
    let result = cx.update_in_place(app.state, |s| -> Result<()> {
        let Some(e) = s.editor_mut() else {
            return Ok(());
        };
        match prompt {
            Prompt::Save(id) => {
                let selection = if let Some(id) = id {
                    e.pages
                        .components
                        .get(&id)
                        .context("Missing component")?
                        .library_selection()?
                } else {
                    e.library_selection(
                        &e.resolved_page(canvas::measure(&shaper))?,
                        t("asset-default-name").into(),
                    )?
                };
                s.update_assets(Task::Save(name, Box::new(selection)));
            }
            Prompt::Delete(Scope::Document, id) => {
                e.delete_component(&id, e.capture_page(|t| t));
                s.changed();
            }
            Prompt::Rename(Scope::Document, id) => {
                e.rename_component(&id, &name);
                s.changed();
            }
            Prompt::Delete(Scope::Library, id) => s.update_assets(Task::Delete(id)),
            Prompt::Rename(Scope::Library, id) => s.update_assets(Task::Rename(id, name)),
        }
        Ok(())
    })?;
    cx.set(p.open, false)?;
    cx.focus(app.focus)?;
    if let Err(error) = result {
        cx.set(app.error, format!("{error:#}"))?;
    }
    Ok(())
}

pub fn dialog(app: App) -> Dialog {
    let p = app.assets;
    ui::dialog(app, p.open, 340.)
        .title(p.prompt.map(|prompt| {
            SharedString::from(t(match prompt {
                Prompt::Save(_) => "assets-save-title",
                Prompt::Delete(..) => "assets-delete-title",
                Prompt::Rename(..) => "rename",
            }))
        }))
        .auto_focus_surface(false)
        .body(move || {
            component(move |cx| {
                if let Prompt::Delete(scope, _) = cx.read(p.prompt).expect("asset target") {
                    let hint = match scope {
                        Scope::Document => "component-delete-hint",
                        Scope::Library => "assets-delete-hint",
                    };
                    return div()
                        .gap(px(10.))
                        .items_stretch()
                        .child(
                            text(
                                p.name
                                    .map(|draft| SharedString::from(draft.text().to_owned())),
                            )
                            .text_size(px(13.))
                            .truncate(),
                        )
                        .child(
                            text(t(hint))
                                .text_size(px(12.))
                                .text_color(app.colors.muted),
                        );
                }
                ui::input_frame(app, cx)
                    .h(px(36.))
                    .px(px(10.))
                    .bg(app.colors.workspace)
                    .child(
                        ui::text_input(app, p.name)
                            .auto_focus(true)
                            .on_submit(move |_, cx| submit(app, cx)),
                    )
            })
        })
        .footer(move || {
            component(move |cx| {
                let label = match cx.read(p.prompt).expect("asset action") {
                    Prompt::Delete(..) => "delete",
                    Prompt::Save(_) => "save-document",
                    Prompt::Rename(..) => "rename",
                };
                ui::dialog_actions(app, cx, p.open, label, label == "delete", move |cx| {
                    submit(app, cx)
                })
            })
        })
}
