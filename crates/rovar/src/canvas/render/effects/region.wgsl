fn compose(uv: vec2f, p: vec4f, size: vec2f) -> vec4f {
    let d = (uv - 0.5) * size;
    let c = cos(p.z);
    let s = sin(p.z);
    let local = vec2f(c * d.x + s * d.y, c * d.y - s * d.x);
    if p.x < 0. && any(local > vec2f(0.)) { return sample_previous(uv); }
    let half_size = max(abs(p.xy) * 0.5, vec2f(0.00001));
    var distance: f32;
    if p.w < 0. {
        let a = length(local / half_size);
        let b = length(local / (half_size * half_size));
        distance = select(-min(half_size.x, half_size.y), a * (a - 1.) / max(b, 0.00001), b > 0.00001);
    } else {
        let q = abs(local) - half_size + p.w;
        distance = length(max(q, vec2f(0.))) + min(max(q.x, q.y), 0.) - p.w;
    }
    let edge = 0.5 * layer_texel_size().x * size.x;
    return mix(sample_previous(uv), sample_backdrop(uv), smoothstep(-edge, edge, distance));
}
