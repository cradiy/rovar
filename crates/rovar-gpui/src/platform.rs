use gpui::{App, ImageSource, PathPromptOptions, Task};
use std::path::{Path, PathBuf};

pub(crate) fn now() -> u64 {
    web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

type Dialog<T> = Task<anyhow::Result<anyhow::Result<Option<T>>>>;

pub fn font_family(family: &gpui::SharedString) -> gpui::FontFamily {
    if family.as_ref() == crate::ui::font::SYSTEM {
        gpui::GenericFontFamily::SystemUi.into()
    } else {
        family.clone().into()
    }
}

pub fn export_directory() -> PathBuf {
    dirs::document_dir().unwrap_or_else(std::env::temp_dir)
}

pub fn workspace_directory() -> PathBuf {
    std::env::var_os("ROVAR_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            dirs::data_local_dir()
                .unwrap_or_else(std::env::temp_dir)
                .join("rovar")
        })
}

pub fn prompt_for_paths(cx: &App, options: PathPromptOptions) -> Dialog<Vec<PathBuf>> {
    let receiver = cx.prompt_for_paths(options);
    cx.foreground_executor()
        .spawn(async move { receiver.await.map_err(Into::into) })
}

pub fn prompt_for_files(cx: &App, multiple: bool, mime_types: &[&str]) -> Dialog<Vec<PathBuf>> {
    let options = gpui::FilePromptOptions {
        multiple,
        mime_types: mime_types.iter().map(|mime| (*mime).to_owned()).collect(),
        ..Default::default()
    };
    #[cfg(test)]
    let options = {
        // TestPlatform only simulates unfiltered path prompts.
        let filters = options.normalized_mime_types().unwrap();
        gpui::FilePromptOptions::filter_extensions(&filters).unwrap();
        gpui::FilePromptOptions {
            mime_types: Vec::new(),
            ..options
        }
    };
    let receiver = cx.prompt_for_files(options);
    cx.foreground_executor().spawn(async move {
        let result = async {
            let Some(files) = receiver.await?? else {
                return Ok(None);
            };
            files
                .into_iter()
                .map(|file| {
                    file.path()
                        .map(Path::to_owned)
                        .ok_or_else(|| anyhow::anyhow!("Selected file has no local path"))
                })
                .collect::<anyhow::Result<Vec<_>>>()
                .map(Some)
        }
        .await;
        Ok(result)
    })
}

pub fn prompt_for_new_path(cx: &App, directory: &Path, name: Option<&str>) -> Dialog<PathBuf> {
    let receiver = cx.prompt_for_new_path(directory, name);
    cx.foreground_executor()
        .spawn(async move { receiver.await.map_err(Into::into) })
}

pub fn preview_image(path: PathBuf) -> ImageSource {
    path.into()
}
