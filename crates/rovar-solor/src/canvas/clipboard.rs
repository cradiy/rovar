use crate::{
    app::App,
    document::{Asset, Canvas},
};
use anyhow::Result;
use rovar_core::{editor::LayerClipboard, text::TextBuffer};
use solor::{Context, clipboard::ClipboardData};
use std::path::PathBuf;

const LAYERS: &str = "application/x-rovar-objects";
// Solor's text-only providers publish just the plain representation.
const CUSTOM_FORMAT: bool = cfg!(any(target_os = "linux", target_os = "macos"));
pub type Clipboard = LayerClipboard<Asset, PathBuf>;

fn summary(clipboard: &Clipboard) -> String {
    rovar_i18n::count("clipboard-summary", clipboard.root_count())
}

fn copy_name(name: String) -> String {
    rovar_i18n::message("copy-name", &[("name", name)])
}

pub(super) fn copy(app: App, cx: &mut Context<'_>, cut: bool) -> Result<()> {
    let Some((source, clipboard, ids, revision)) = cx.update_in_place(app.state, |studio| {
        let source = studio.editing_page()?;
        let editor = studio.editor_mut()?;
        let ids = editor.selection_ids();
        if ids.is_empty() {
            return None;
        }
        editor.seal_text_edits();
        let revision = editor.history.borrow().revision();
        let clipboard = Clipboard::new(
            source.0.clone(),
            editor.selection_fragment(TextBuffer::snapshot),
        );
        Some((source, clipboard, ids, revision))
    })?
    else {
        return Ok(());
    };
    let write = cx.clipboard().write_data([
        ClipboardData::text(summary(&clipboard)),
        ClipboardData::new(LAYERS, clipboard.marker.clone()),
    ]);
    cx.spawn(move |cx| async move {
        if let Err(error) = write.await {
            log::warn!("Copying layers failed: {error}");
            return Ok(());
        }
        cx.update_in_place(app.state, |studio| {
            studio.clipboard = Some(clipboard);
            // A delayed clipboard write must not cut a different selection.
            if cut
                && studio.editing_page().as_ref() == Some(&source)
                && let Some(e) = studio.editor_mut()
                && e.history.borrow().revision() == revision
                && e.selection_ids() == ids
            {
                e.delete_selection(TextBuffer::snapshot);
                studio.changed();
            }
        })
    })
    .detach();
    Ok(())
}

pub(super) fn refresh(app: App, cx: &mut Context<'_>) -> Result<()> {
    if !CUSTOM_FORMAT {
        return Ok(());
    }
    read_clipboard(app, cx, None)
}

pub(super) fn paste(app: App, cx: &mut Context<'_>, in_place: bool) -> Result<()> {
    read_clipboard(app, cx, Some(in_place))
}

fn read_clipboard(app: App, cx: &mut Context<'_>, paste_in_place: Option<bool>) -> Result<()> {
    let studio = cx.read(app.state)?;
    let Some(clipboard) = &studio.clipboard else {
        return Ok(());
    };
    let marker = clipboard.marker.clone();
    let destination = studio.editing_page();
    let (format, expected) = if CUSTOM_FORMAT {
        (LAYERS, marker.clone())
    } else {
        ("text/plain", summary(clipboard))
    };
    let read = cx.clipboard().read_data(&[format]);
    cx.spawn(move |cx| async move {
        let matches = match read.await {
            Ok(data) => data.is_some_and(|item| item.bytes.as_ref() == expected.as_bytes()),
            Err(error) => {
                log::warn!("Reading copied layers failed: {error}");
                return Ok(());
            }
        };
        if matches && paste_in_place.is_none() {
            return Ok(());
        }
        cx.update_in_place(app.state, |studio| {
            if studio.clipboard.as_ref().is_none_or(|c| c.marker != marker) {
                return;
            }
            if !matches {
                studio.clipboard = None;
                return;
            }
            if let (Some(in_place), Some(destination)) = (paste_in_place, destination)
                && studio.editing_page().as_ref() == Some(&destination)
                && let Some(clipboard) = &mut studio.clipboard
                && let Some(index) = studio.active
                && let Some(e) = studio.tabs[index].editor_mut()
            {
                let (fragment, paste) = clipboard.paste(&destination.0, in_place, copy_name);
                if e.paste_fragment(fragment, paste) {
                    studio.changed();
                }
            }
        })
    })
    .detach();
    Ok(())
}

pub(super) fn duplicate(editor: &mut Canvas) {
    editor.seal_text_edits();
    let Some((origin, paste)) = editor.duplicate_placement(copy_name) else {
        return;
    };
    if editor.paste_fragment(editor.selection_fragment(TextBuffer::snapshot), paste) {
        editor.remember_duplicate(origin);
    }
}
