pub(crate) type Options = resvg::usvg::Options<'static>;

pub(crate) fn render(
    svg: &str,
    size: [u32; 2],
    scale: f32,
    preview: bool,
    vector: bool,
    options: &Options,
) -> anyhow::Result<Vec<u8>> {
    rovar_svg::render(svg, size, scale, preview, vector, options).map_err(anyhow::Error::msg)
}
