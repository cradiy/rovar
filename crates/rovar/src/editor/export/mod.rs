use super::*;
use crate::ui::theme::Color;
use crate::{
    document::export::Format,
    i18n::t,
    render::export::{self as exporter, Job},
};
use anyhow::{Context as _, Result};
#[cfg(test)]
use std::collections::BTreeMap;
use std::{collections::BTreeSet, sync::Arc};
use uic::components::dropdown::{Dropdown, DropdownPlacement, DropdownState, dropdown};
mod controls;

pub(super) struct ExportState {
    pub busy: bool,
    pub status: Option<String>,
    failure: Option<String>,
    controls: controls::Controls,
    status_dismiss: Option<gpui::Task<()>>,
}
impl ExportState {
    pub fn new() -> Self {
        Self {
            busy: false,
            status: None,
            failure: None,
            controls: Default::default(),
            status_dismiss: None,
        }
    }
}

impl Workspace {
    pub(crate) fn is_exporting(&self) -> bool {
        self.export.busy
    }

    pub(crate) fn take_export_failure(&mut self) -> Option<String> {
        self.export.failure.take()
    }

    pub(super) fn component_export_jobs(
        &self,
        window: &Window,
        cx: &gpui::App,
    ) -> Result<Vec<Job>> {
        self.export_jobs(self.selection_ids(), window, cx)
    }

    pub(super) fn export_jobs(
        &self,
        roots: BTreeSet<usize>,
        window: &Window,
        cx: &gpui::App,
    ) -> Result<Vec<Job>> {
        jobs(self.snapshot_page(cx), roots, window)
    }
}

pub(super) fn jobs(
    page: crate::document::Page,
    roots: BTreeSet<usize>,
    window: &Window,
) -> Result<Vec<Job>> {
    rovar_export::Snapshot::<crate::render::svg::Host>::new(page).jobs(roots, fragments(window))
}

fn fragments(
    window: &Window,
) -> impl Fn(&crate::document::Text) -> Result<Vec<rovar_core::text::layout::TextFragment>> {
    move |t| {
        Ok(crate::scene::text::export_fragments(
            &t.content,
            &t.styles,
            t.rect,
            window.text_system(),
        ))
    }
}

impl Workspace {
    pub(super) fn export_selection(
        &mut self,
        quick_format: Option<Format>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.export.busy {
            return;
        }
        self.export.status_dismiss = None;
        self.suspend(window, cx);
        let jobs = match if let Some(format) = quick_format {
            self.component_export_jobs(window, cx).map(|mut jobs| {
                for job in &mut jobs {
                    job.preset.format = format;
                }
                jobs
            })
        } else {
            self.configured_export_jobs(window, cx)
        } {
            Ok(jobs) => jobs,
            Err(error) => {
                self.export.status = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let format = jobs[0].preset.format;
        let filename = match jobs[0].output_name(format) {
            Ok(name) => name,
            Err(error) => {
                self.export.status = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let extension = jobs[0].extension(format).unwrap();
        let batch = jobs.len() > 1;
        self.export.busy = true;
        self.export.status = None;
        self.export.failure = None;
        self.close_export_menus(window, cx);
        let directory = crate::platform::export_directory();
        let file_dialog =
            (!batch).then(|| crate::platform::prompt_for_new_path(cx, &directory, Some(&filename)));
        let folder_dialog = batch.then(|| {
            crate::platform::prompt_for_paths(
                cx,
                gpui::PathPromptOptions {
                    files: false,
                    directories: true,
                    multiple: false,
                    prompt: Some(t("export-folder").into()),
                },
            )
        });
        cx.spawn_in(window, async move |this, cx| {
            let result: Result<Option<std::path::PathBuf>> = if let Some(dialog) = file_dialog {
                dialog.await.and_then(std::convert::identity)
            } else {
                folder_dialog.unwrap().await.and_then(|result| {
                    result.map(|paths| paths.and_then(|paths| paths.into_iter().next()))
                })
            };
            let result = match result {
                Ok(Some(mut path)) => {
                    if !batch && path.extension().is_none() {
                        path.set_extension(&extension);
                    }
                    cx.background_executor()
                        .spawn(async move {
                            crate::render::raster::prepare().await?;
                            let paths = exporter::write(jobs, path, batch)?;
                            for path in &paths {
                                crate::platform::download(path)?;
                            }
                            Ok::<_, anyhow::Error>(paths)
                        })
                        .await
                        .map(Some)
                }
                Ok(None) => Ok(None),
                Err(error) => Err(error),
            };
            let _ = this.update(cx, |this, cx| {
                this.export.busy = false;
                let complete = matches!(&result, Ok(Some(_)));
                this.export.status = match result {
                    Ok(Some(paths)) => Some(crate::i18n::count("export-complete", paths.len())),
                    Ok(None) => None,
                    Err(error) => {
                        let message =
                            crate::i18n::message("export-failed", &[("error", error.to_string())]);
                        this.export.failure = Some(message.clone());
                        Some(message)
                    }
                };
                if complete {
                    this.dismiss_export_status_later(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn export_video_count(&self) -> usize {
        let ids = self.selection_ids();
        self.shapes
            .iter()
            .filter(|s| ids.contains(&s.id) && s.kind.is_playable())
            .count()
    }

    fn video_export_label(&self) -> String {
        let ids = self.selection_ids();
        let formats: BTreeSet<_> = self
            .shapes
            .iter()
            .filter(|s| ids.contains(&s.id) && s.kind.is_playable())
            .filter_map(|s| s.asset.as_ref())
            .filter_map(|asset| asset.path.extension())
            .map(|ext| ext.to_string_lossy().to_uppercase())
            .collect();
        if formats.len() == 1 {
            formats.into_iter().next().unwrap()
        } else {
            t("export-original").into()
        }
    }

    fn dismiss_export_status_later(&mut self, cx: &mut Context<Self>) {
        self.export.status_dismiss = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(4))
                .await;
            let _ = this.update(cx, |this, cx| {
                this.export.status = None;
                cx.notify();
            });
        }));
    }

    pub(super) fn export_feedback(&self, cx: &mut Context<Self>) -> Div {
        let busy = self.export.busy;
        div()
            .debug_selector(|| "export-footer".into())
            .flex()
            .flex_col()
            .flex_shrink_0()
            .gap(px(10.))
            .p(px(14.))
            .border_t_1()
            .border_color(BORDER.color())
            .text_size(px(12.))
            .text_color(TEXT.color())
            .when(busy, |el| {
                el.child(
                    div()
                        .text_size(px(11.))
                        .text_color(MUTED.color())
                        .child(t("export-progress")),
                )
            })
            .when_some(self.export.status.clone(), |el, status| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(11.))
                                .text_color(MUTED.color())
                                .child(status),
                        )
                        .child(
                            div()
                                .id("export-dismiss")
                                .debug_selector(|| "export-dismiss".into())
                                .size(px(24.))
                                .flex_shrink_0()
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(5.))
                                .cursor_pointer()
                                .hover(|el| el.bg(BORDER.color()))
                                .child(icon(GpuiIcons::LucideX, 13.))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.export.status = None;
                                    this.export.status_dismiss = None;
                                    cx.notify();
                                })),
                        ),
                )
            })
    }
}

fn export_menu(state: &Entity<DropdownState>) -> Dropdown {
    dropdown(state)
        .placement(DropdownPlacement::TopStart)
        .priority(1100)
        .w(px(120.))
        .min_w(px(120.))
        .p(px(4.))
        .rounded(px(8.))
        .shadow_lg()
        .bg(Color::Input.color())
        .border_color(BORDER.color())
        .text_size(px(12.))
        .text_color(TEXT.color())
}

fn export_trigger(id: String, label: impl Into<gpui::SharedString>) -> gpui::Stateful<Div> {
    div()
        .id(gpui::SharedString::from(id.clone()))
        .debug_selector(move || id.clone())
        .h(px(30.))
        .px(px(10.))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .rounded(px(5.))
        .cursor_pointer()
        .hover(|s| s.bg(Color::Text.color().opacity(0.0314)))
        .child(label.into())
        .child(icon(GpuiIcons::LucideChevronDown, 11.).text_color(MUTED.color()))
}

fn export_choice(
    id: impl Into<gpui::ElementId>,
    label: impl Into<gpui::SharedString>,
    selected: bool,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .h(px(28.))
        .px(px(8.))
        .flex()
        .items_center()
        .justify_between()
        .rounded(px(4.))
        .cursor_pointer()
        .hover(|s| s.bg(Color::Accent.color().opacity(0.0941)))
        .child(label.into())
        .child(
            icon(GpuiIcons::LucideCheck, 12.)
                .text_color(ACCENT.color())
                .opacity(if selected { 1. } else { 0. }),
        )
}

#[cfg(test)]
mod tests;
