//! Scene objects, geometry, layout, text editing, and undo state shared by editor features.

pub(crate) mod artboard;
pub(crate) mod auto_layout;
pub(crate) mod bezier;
pub(crate) use rovar_core::blend;
pub(crate) mod boolean;
pub(crate) use rovar_core::paint::styles as color_styles;
pub(crate) mod components;
pub(crate) mod effects;
pub(crate) mod history;
pub(crate) mod image_fill;
pub(crate) mod layer;
pub(crate) mod mask;
pub(crate) mod paint;
pub(crate) mod paint_layers;
pub(crate) mod point_gradient;
pub(crate) mod presentation;
pub(crate) use rovar_core::property;
pub(crate) mod rotation;
pub(crate) mod shape;
pub(crate) mod text;
