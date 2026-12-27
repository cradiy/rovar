use solor::AssetSource;
use std::borrow::Cow;

pub struct Icons;
impl AssetSource for Icons {
    fn svg(&self, name: &str) -> anyhow::Result<Option<Cow<'_, [u8]>>> {
        macro_rules! icons {
            ($($icon:literal),* $(,)?) => {
                match name {
                    "rovar-mark" => include_bytes!("../../../../assets/rovar-mark.svg").as_slice(),
                    $($icon => include_bytes!(concat!("../../assets/", $icon, ".svg")).as_slice(),)*
                    _=>return Ok(None),
                }
            };
        }
        Ok(Some(Cow::Borrowed(icons!(
            "align-center-horizontal",
            "align-center-vertical",
            "align-end-horizontal",
            "align-end-vertical",
            "align-start-horizontal",
            "align-start-vertical",
            "arrow-down",
            "arrow-up",
            "blend",
            "box",
            "check",
            "chevron-down",
            "chevron-right",
            "chevrons-left",
            "chevrons-right",
            "circle",
            "component",
            "download",
            "eye",
            "eye-off",
            "file-plus",
            "files",
            "folder-open",
            "frame",
            "group",
            "hand",
            "hexagon",
            "house",
            "languages",
            "laptop",
            "layers",
            "link",
            "list-collapse",
            "lock",
            "lock-open",
            "minus",
            "mouse-pointer-2",
            "move-horizontal",
            "move-vertical",
            "palette",
            "pen-tool",
            "pencil",
            "play",
            "plus",
            "redo-2",
            "rotate-cw",
            "save",
            "search",
            "server",
            "settings",
            "sliders-horizontal",
            "square",
            "star",
            "triangle",
            "type",
            "undo-2",
            "ungroup",
            "unlink",
            "x"
        ))))
    }
}
