use crate::{
    app::App,
    document::{Asset, Canvas},
};
use anyhow::Result;
use rovar_core::{editor::LayerClipboard, text::TextBuffer};
use solor::{Context, clipboard::ClipboardData};
use std::{cell::RefCell, path::PathBuf, rc::Rc};

const LAYERS: &str = "application/x-rovar-objects";
// Solor's text-only providers publish just the plain representation.
const CUSTOM_FORMAT: bool = cfg!(any(target_os = "linux", target_os = "macos", windows));

pub struct Clipboard {
    layers: RefCell<LayerClipboard<Asset, PathBuf>>,
    expected: String,
    #[cfg(target_os = "linux")]
    source: std::sync::Weak<[u8]>,
}

impl Clipboard {
    fn offer(layers: LayerClipboard<Asset, PathBuf>) -> (Self, [ClipboardData; 2]) {
        let text = rovar_i18n::count("clipboard-summary", layers.root_count());
        #[cfg(target_os = "linux")]
        let (marker, source) = {
            let data = std::sync::Arc::<[u8]>::from(layers.marker.as_bytes());
            let source = std::sync::Arc::downgrade(&data);
            (bytes::Bytes::from_owner(data), source)
        };
        #[cfg(not(target_os = "linux"))]
        let marker = layers.marker.clone();
        let formats = [
            ClipboardData::text(text.clone()),
            ClipboardData::new(LAYERS, marker),
        ];
        (
            Self {
                expected: if CUSTOM_FORMAT {
                    layers.marker.clone()
                } else {
                    text
                },
                layers: RefCell::new(layers),
                #[cfg(target_os = "linux")]
                source,
            },
            formats,
        )
    }

    fn matches(&self, item: Option<&ClipboardData>) -> bool {
        // A Wayland compositor may keep the selection across two surfaces of
        // one client without sending another offer. Only trust our live source.
        #[cfg(target_os = "linux")]
        if item.is_none() {
            return self.source.upgrade().is_some();
        }
        item.is_some_and(|v| v.bytes.as_ref() == self.expected.as_bytes())
    }
}

fn copy_name(name: String) -> String {
    rovar_i18n::message("copy-name", &[("name", name)])
}

pub(crate) fn copy(app: App, cx: &mut Context<'_>, cut: bool) -> Result<()> {
    let Some((source, layers, ids, revision)) = cx.update_in_place(app.state, |studio| {
        let (source, editor) = if !cut && let Some(path) = studio.review_source() {
            let editor = studio.review_editor_mut()?;
            ((path, editor.pages.active.clone()), editor)
        } else {
            (studio.editing_page()?, studio.editor_mut()?)
        };
        let ids = editor.selection_ids();
        if ids.is_empty() {
            return None;
        }
        editor.seal_text_edits();
        let revision = editor.history.borrow().revision();
        let layers = LayerClipboard::new(
            source.0.clone(),
            editor.selection_fragment(TextBuffer::snapshot),
        );
        Some((source, layers, ids, revision))
    })?
    else {
        return Ok(());
    };
    let (clipboard, formats) = Clipboard::offer(layers);
    let write = cx.clipboard().write_data(formats);
    cx.spawn(move |cx| async move {
        if let Err(error) = write.await {
            log::warn!("Copying layers failed: {error}");
            return Ok(());
        }
        cx.update_in_place(app.state, |studio| {
            studio.window.set_clipboard(Some(clipboard));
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
    let destination = studio.editing_page();
    let Some(clipboard) = studio.window.clipboard() else {
        return Ok(());
    };
    let format = if CUSTOM_FORMAT { LAYERS } else { "text/plain" };
    let read = cx.clipboard().read_data(&[format]);
    cx.spawn(move |cx| async move {
        let item = match read.await {
            Ok(data) => data,
            Err(error) => {
                log::warn!("Reading copied layers failed: {error}");
                return Ok(());
            }
        };
        let current = cx.read(app.state, |s| s.window.clipboard())?;
        if current.is_none_or(|c| !Rc::ptr_eq(&c, &clipboard)) {
            return Ok(());
        }
        if !clipboard.matches(item.as_ref()) {
            return cx.update_in_place(app.state, |s| s.window.set_clipboard(None));
        }
        let (Some(in_place), Some(destination)) = (paste_in_place, destination) else {
            return Ok(());
        };
        cx.update_in_place(app.state, |studio| {
            if studio.editing_page().as_ref() == Some(&destination)
                && let Some(e) = studio.editor_mut()
            {
                let (fragment, paste) =
                    clipboard
                        .layers
                        .borrow_mut()
                        .paste(&destination.0, in_place, copy_name);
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
