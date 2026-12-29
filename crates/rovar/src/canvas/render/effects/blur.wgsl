// Separable Gaussian in premultiplied sRGB. Combine each pair of neighboring taps.
fn compose(uv: vec2f, p: vec4f, size: vec2f) -> vec4f {
    let spacing = max(dot(p.xy, previous_texel_size() * size), p.z / 32.);
    let sigma = p.z / spacing;
    let support = ceil(3. * sigma);
    let exponent = -0.5 / max(sigma * sigma, 0.000001);
    var total = sample_previous_linear(uv);
    var weights = 1.;
    for (var i = 1.; i <= support; i += 2.) {
        let a = exp(i * i * exponent);
        let b = select(0., exp((i + 1.) * (i + 1.) * exponent), i + 1. <= support);
        let weight = a + b;
        if weight <= 0. { break; }
        let offset = p.xy * (i + b / weight) * spacing / size;
        total += (sample_previous_linear(uv - offset) + sample_previous_linear(uv + offset)) * weight;
        weights += 2. * weight;
    }
    return total / weights;
}
