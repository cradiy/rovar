use crate::settings::read as read_config;
pub(crate) use rovar_i18n::{Language, count, message, preference, t};
use std::{cell::RefCell, path::PathBuf};

thread_local! {
    static SETTINGS_PATH: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

pub(crate) fn init() {
    load_settings(crate::settings::path());
}

fn load_settings(path: Option<PathBuf>) {
    let config = read_config(path.as_deref()).unwrap_or_else(|error| {
        log::warn!("Could not read Rovar settings: {error}");
        serde_json::json!({})
    });
    let mut directories = Vec::new();
    if let Some(parent) = path.as_deref().and_then(|path| path.parent()) {
        directories.push(parent.join("locales"));
        if let Some(paths) = config
            .get("language_directories")
            .and_then(|paths| paths.as_array())
        {
            directories.extend(
                paths
                    .iter()
                    .filter_map(|path| path.as_str())
                    .map(|path| parent.join(path)),
            );
        }
    }
    let files = directories.into_iter().flat_map(|directory| {
        let mut paths = match rovar_storage::fs::read_dir(&directory) {
            Ok(entries) => entries
                .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                .collect::<Vec<_>>(),
            Err(error) => {
                if error.kind() != std::io::ErrorKind::NotFound {
                    log::warn!(
                        "Could not read language directory {}: {error}",
                        directory.display()
                    );
                }
                Vec::new()
            }
        };
        paths.sort();
        paths
            .into_iter()
            .filter(|path| path.extension().is_some_and(|ext| ext == "ftl"))
            .filter_map(|path| {
                let source = rovar_storage::fs::read_to_string(&path)
                    .inspect_err(|error| {
                        log::warn!("Skipping language file {}: {error}", path.display())
                    })
                    .ok()?;
                Some((path, source))
            })
    });
    rovar_i18n::init(
        config
            .get("language")
            .and_then(|value| value.as_str())
            .unwrap_or("system"),
        crate::ui::shortcuts::primary_modifier(),
        files,
    );
    SETTINGS_PATH.replace(path);
}

pub(crate) fn set_language(language: Language) -> std::io::Result<()> {
    SETTINGS_PATH.with_borrow(|path| {
        if let Some(path) = path {
            let mut config = read_config(Some(path))?;
            config["language"] = language.id().into();
            crate::settings::write(path, &config)?;
        }
        rovar_i18n::set_language(language);
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn language_preference_round_trips_and_bad_settings_fall_back() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("rovar/settings.json");
        load_settings(Some(path.clone()));
        assert_eq!(preference(), Language::System);
        for language in Language::available() {
            set_language(language).unwrap();
            assert_eq!(read_config(Some(&path)).unwrap()["language"], language.id());
            load_settings(Some(path.clone()));
            assert_eq!(preference(), language);
        }
        std::fs::write(&path, "not json").unwrap();
        load_settings(Some(path.clone()));
        assert_eq!(preference(), Language::System);
        assert!(set_language(Language::English).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "not json");
        std::fs::write(
            &path,
            r#"{"language":"system","language_directories":["custom"],"titlebar":"hide","other":42}"#,
        )
        .unwrap();
        set_language(Language::Chinese).unwrap();
        let config = read_config(Some(&path)).unwrap();
        assert_eq!(config["language_directories"][0], "custom");
        assert_eq!(config["other"], 42);
        assert_eq!(config["titlebar"], "hide");
        load_settings(None);
        set_language(Language::English).unwrap();
    }
}
