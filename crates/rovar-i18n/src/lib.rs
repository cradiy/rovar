use fluent_bundle::{FluentArgs, FluentResource, concurrent::FluentBundle};
use fluent_syntax::ast::Entry;
use std::{cell::Cell, collections::HashMap, path::PathBuf, sync::OnceLock};
mod catalog;
use catalog::Catalogs;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    System,
    English,
    Chinese,
    External(&'static str),
}

impl Language {
    pub fn available() -> Vec<Self> {
        [Self::System, Self::English, Self::Chinese]
            .into_iter()
            .chain(
                catalogs()
                    .languages
                    .keys()
                    .filter(|id| id.as_str() != "en-US" && id.as_str() != "zh-CN")
                    .map(|id| Self::External(id.as_str())),
            )
            .collect()
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::English => "en-US",
            Self::Chinese => "zh-CN",
            Self::External(id) => id,
        }
    }

    pub fn label(self) -> &'static str {
        if let Self::External(id) = self {
            return catalogs().languages[id]
                .labels
                .get("language-name")
                .map_or(id, String::as_str);
        }
        t(match self {
            Self::System => "language-system",
            Self::English => "language-en",
            Self::Chinese => "language-zh",
            Self::External(_) => unreachable!(),
        })
    }

    fn parse(value: &str) -> Self {
        match value.trim() {
            "en-US" => Self::English,
            "zh-CN" => Self::Chinese,
            "system" | "auto" | "" => Self::System,
            value => catalogs()
                .languages
                .get_key_value(value)
                .map_or(Self::English, |(id, _)| Self::External(id)),
        }
    }

    fn resolve(self, system: &[&str]) -> &'static str {
        let explicit = [self.id()];
        catalogs().resolve(if self == Self::System {
            system
        } else {
            &explicit
        })
    }
}

struct Catalog {
    bundle: FluentBundle<FluentResource>,
    labels: HashMap<String, String>,
}

impl Catalog {
    fn new(locale: &str, source: &str) -> Self {
        let resource =
            FluentResource::try_new(source.to_owned()).expect("Invalid bundled Fluent resource");
        Self::from_resources(locale, vec![resource])
    }

    fn from_resources(locale: &str, resources: Vec<FluentResource>) -> Self {
        let keys: Vec<_> = resources
            .iter()
            .flat_map(|resource| resource.entries())
            .filter_map(|entry| match entry {
                Entry::Message(message) => Some(message.id.name.to_owned()),
                _ => None,
            })
            .collect();
        let mut bundle =
            FluentBundle::new_concurrent(vec![locale.parse().expect("Invalid locale")]);
        bundle.set_use_isolating(false);
        for resource in resources {
            bundle.add_resource_overriding(resource);
        }
        // Resolve platform keys before caching labels, including fallback catalogs.
        bundle.add_resource_overriding(
            FluentResource::try_new(format!(
                "-primary-modifier = {}\n",
                MODIFIER.get().copied().unwrap_or("Ctrl")
            ))
            .expect("Invalid shortcut modifier term"),
        );
        let mut catalog = Self {
            bundle,
            labels: HashMap::new(),
        };
        for key in keys {
            if let Some(value) = catalog.format(&key, None) {
                catalog.labels.insert(key, value);
            }
        }
        catalog
    }

    fn format(&self, key: &str, args: Option<&FluentArgs<'_>>) -> Option<String> {
        let pattern = self.bundle.get_message(key)?.value()?;
        let mut errors = Vec::new();
        let value = self.bundle.format_pattern(pattern, args, &mut errors);
        errors.is_empty().then(|| value.into_owned())
    }
}

static CATALOGS: OnceLock<Catalogs> = OnceLock::new();
fn catalogs() -> &'static Catalogs {
    CATALOGS.get_or_init(|| Catalogs::load([]))
}

static MODIFIER: OnceLock<&'static str> = OnceLock::new();

// Clippy can flag Android's generated thread_local! initializer even with a const block.
thread_local! {
    #[cfg_attr(target_os = "android", allow(clippy::missing_const_for_thread_local))]
    static PREFERENCE: Cell<Language> = const { Cell::new(Language::System) };
    #[cfg_attr(target_os = "android", allow(clippy::missing_const_for_thread_local))]
    static RESOLVED: Cell<&'static str> = const { Cell::new("en-US") };
}

/// Files are applied in search order, with later definitions taking precedence.
pub fn init(
    language: &str,
    modifier: &'static str,
    files: impl IntoIterator<Item = (PathBuf, String)>,
) {
    MODIFIER.get_or_init(|| modifier);
    CATALOGS.get_or_init(|| Catalogs::load(files));
    set_language(Language::parse(language));
}

pub fn preference() -> Language {
    PREFERENCE.get()
}

pub fn set_language(language: Language) {
    let system: Vec<_> = sys_locale::get_locales().collect();
    PREFERENCE.set(language);
    RESOLVED.set(language.resolve(&system.iter().map(String::as_str).collect::<Vec<_>>()));
}

pub fn t(key: &'static str) -> &'static str {
    catalogs().text(RESOLVED.get(), key)
}

pub fn message(key: &str, values: &[(&str, String)]) -> String {
    let mut args = FluentArgs::new();
    for (name, value) in values {
        args.set(*name, value.as_str());
    }
    catalogs().format(RESOLVED.get(), key, &args)
}

pub fn count(key: &str, count: usize) -> String {
    let mut args = FluentArgs::new();
    args.set("count", count);
    catalogs().format(RESOLVED.get(), key, &args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_resolution_and_explicit_override() {
        for locale in ["zh", "zh-CN", "zh_SG.UTF-8", "zh-Hans", "zh-Hans-CN"] {
            assert_eq!(Language::System.resolve(&[locale]), "zh-CN");
            assert_eq!(Language::English.resolve(&[locale]), "en-US");
        }
        for locale in ["en-GB", "de-DE", "C"] {
            assert_eq!(Language::System.resolve(&[locale]), "en-US");
            assert_eq!(Language::Chinese.resolve(&[locale]), "zh-CN");
        }
        assert_eq!(Language::System.resolve(&["de-DE", "zh-CN"]), "zh-CN");
    }

    #[test]
    fn catalogs_format_all_messages_and_support_plural_counts() {
        let mut args = FluentArgs::new();
        for name in ["id", "name", "kind", "label", "error", "version"] {
            args.set(name, "Sample");
        }
        args.set("count", 2);
        args.set("start", 1);
        args.set("end", 6);
        args.set("total", 11);
        args.set("revision", 3);
        let keys = |source: &str| {
            FluentResource::try_new(source.into())
                .unwrap()
                .entries()
                .filter_map(|entry| match entry {
                    Entry::Message(message) => Some(message.id.name.to_owned()),
                    _ => None,
                })
                .collect::<std::collections::BTreeSet<_>>()
        };
        let english = keys(include_str!("../locales/en-US.ftl"));
        let chinese = keys(include_str!("../locales/zh-CN.ftl"));
        assert_eq!(english, chinese);
        for key in english {
            assert!(
                catalogs().languages["en-US"]
                    .format(&key, Some(&args))
                    .is_some(),
                "English: {key}"
            );
            assert!(
                catalogs().languages["zh-CN"]
                    .format(&key, Some(&args))
                    .is_some(),
                "Chinese: {key}"
            );
        }
        set_language(Language::English);
        assert_eq!(count("selection-count", 1), "1 object selected");
        assert_eq!(count("selection-count", 3), "3 objects selected");
        set_language(Language::Chinese);
        assert_eq!(count("selection-count", 3), "已选中 3 个对象");
        assert_eq!(
            message("copy-name", &[("name", "My 图层".into())]),
            "My 图层 副本"
        );
        set_language(Language::English);
    }

    #[test]
    fn external_packs_extend_override_and_fall_back_safely() {
        let first = tempfile::tempdir().unwrap();
        let last = tempfile::tempdir().unwrap();
        std::fs::write(first.path().join("zh-CN.ftl"), "fill = 第一份\n").unwrap();
        std::fs::write(
            last.path().join("zh-CN.ftl"),
            "fill = 自定义填充\nundo = { missing }\n",
        )
        .unwrap();
        std::fs::write(last.path().join("en-US.ftl"), "undo = { also-missing }\n").unwrap();
        std::fs::write(last.path().join("ja-JP.ftl"), "language-name = {\n").unwrap();
        std::fs::write(
            last.path().join("fr-FR.ftl"),
            "language-name = Français\nfill = Remplissage\nselection-count = { $count } objets\n",
        )
        .unwrap();
        let packs = Catalogs::load([first.path(), last.path()].into_iter().flat_map(|dir| {
            std::fs::read_dir(dir).unwrap().map(|entry| {
                let path = entry.unwrap().path();
                let source = std::fs::read_to_string(&path).unwrap();
                (path, source)
            })
        }));
        assert_eq!(packs.text("zh-CN", "fill"), "自定义填充");
        assert_eq!(packs.text("zh-CN", "undo"), "Undo");
        assert_eq!(packs.text("fr-FR", "fill"), "Remplissage");
        assert_eq!(packs.text("fr-FR", "redo"), "Redo");
        assert_eq!(packs.text("fr-FR", "language-name"), "Français");
        assert_eq!(packs.resolve(&["fr-CA"]), "fr-FR");
        assert!(!packs.languages.contains_key("ja-JP"));
        let mut args = FluentArgs::new();
        args.set("count", 3);
        assert_eq!(packs.format("fr-FR", "selection-count", &args), "3 objets");
    }
}
