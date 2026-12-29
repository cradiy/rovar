// Two 16-bit relative offsets in an RGBA8 intermediate. Zero is an absent seed.
fn encode_delta(delta: vec2f, radius: f32) -> vec4f {
    let v = clamp(round((delta / radius * 0.5 + 0.5) * 65535.), vec2f(1.), vec2f(65535.));
    let high = floor(v / 256.);
    return vec4f(high, v - high * 256.) / 255.;
}

fn decode_delta(v: vec4f, radius: f32) -> vec2f {
    return ((v.xy * 256. + v.zw) * (2. / 257.) - 1.) * radius;
}

fn compose(uv: vec2f, p: vec4f, size: vec2f) -> vec4f {
    let radius = p.y;
    let pixel = layer_texel_size() * size;
    var nearest = radius * radius;
    var best = vec2f(0.);
    if p.x < 0. {
        let seed = sample_previous(uv);
        if all(seed == vec4f(0.)) { return vec4f(0.); }
        let distance = length(decode_delta(seed, radius));
        let core = 1. - smoothstep(0., max(p.z, pixel.x * 0.5), distance);
        let t = distance / radius;
        let halo = exp(-4. * t * t) * (1. - smoothstep(0.7, 1., t));
        return vec4f(1. - exp(-p.w * (core * 1.8 + halo * 0.45)));
    }
    if p.x == 0. {
        let a = sample_backdrop(uv).a;
        let axis = array<vec2f, 4>(vec2f(1.,0.), vec2f(-1.,0.), vec2f(0.,1.), vec2f(0.,-1.));
        for (var i = 0; i < 4; i++) {
            let v = pixel * axis[i];
            let b = sample_backdrop(uv + v / size).a;
            if (a >= p.z) != (b >= p.z) {
                let offset = v * ((p.z - a) / (b - a));
                let d = dot(offset, offset);
                if d < nearest { nearest = d; best = offset; }
            }
        }
    } else {
        let stride = max(round(vec2f(p.x) / pixel), vec2f(1.)) * pixel;
        for (var y = -1; y <= 1; y++) {
            for (var x = -1; x <= 1; x++) {
                let step = vec2f(f32(x), f32(y)) * stride;
                let seed = sample_previous(uv + step / size);
                if all(seed == vec4f(0.)) { continue; }
                let offset = step + decode_delta(seed, radius);
                let d = dot(offset, offset);
                if d < nearest { nearest = d; best = offset; }
            }
        }
    }
    if nearest >= radius * radius { return vec4f(0.); }
    return encode_delta(best, radius);
}
