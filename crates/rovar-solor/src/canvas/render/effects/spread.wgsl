fn compose(uv: vec2f, p: vec4f, size: vec2f) -> vec4f {
    let radius = abs(p.z);
    let dilate = p.z > 0.;
    let steps = clamp(ceil(radius / dot(p.xy, size * previous_texel_size())), 1., 256.);
    var alpha = sample_previous(uv).a;
    for (var i = 1.; i <= steps; i += 1.) {
        let offset = p.xy * radius * (i / steps) / size;
        let a = sample_previous_linear(uv - offset).a;
        let b = sample_previous_linear(uv + offset).a;
        alpha = select(min(alpha, min(a, b)), max(alpha, max(a, b)), dilate);
    }
    return vec4f(alpha);
}
