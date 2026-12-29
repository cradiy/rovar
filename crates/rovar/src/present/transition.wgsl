fn over(base: vec4f, top: vec4f) -> vec4f {
    return top + base * (1. - top.a);
}

fn spin(uv: vec2f, size: vec2f, angle: f32, scale: f32) -> vec2f {
    let p = (uv - .5) * size / scale;
    let c = cos(angle);
    let s = sin(angle);
    return vec2f(c * p.x - s * p.y, s * p.x + c * p.y) / size + .5;
}

fn grain(p: vec2u) -> f32 {
    var h = p.x * 0x9e3779b9u + p.y * 0x85ebca6bu;
    h = (h ^ (h >> 16u)) * 0x7feb352du;
    return f32(h ^ (h >> 15u)) / 4294967295.;
}

fn compose(uv: vec2f, params: vec4f, size: vec2f) -> vec4f {
    let t = clamp(params.x, 0., 1.);
    if t <= 0. { return sample_first(uv); }
    if t >= 1. { return sample_second(uv); }
    let axis = params.zw;
    switch u32(params.y) {
        case 0u: {
            return over(sample_first(uv), sample_second_linear(uv + axis * (1. - t)));
        }
        case 1u: {
            return over(sample_first_linear(uv - axis * t), sample_second_linear(uv + axis * (1. - t)));
        }
        case 2u: {
            let p = (uv - .5) / mix(.65, 1., t) + .5;
            return over(sample_first(uv), sample_second_linear(p) * t);
        }
        case 3u: {
            let p = (uv - .5) / mix(1., .65, t) + .5;
            return over(sample_second(uv), sample_first_linear(p) * (1. - t));
        }
        case 4u: {
            let a = spin(uv, size, -t * .25, 1. + t * .15);
            let b = spin(uv, size, (1. - t) * .25, .85 + t * .15);
            return mix(sample_first_linear(a), sample_second_linear(b), t);
        }
        case 5u: {
            let w = max(abs(cos(t * 3.14159265)), .001);
            let p = uv - .5;
            let along = dot(p, axis);
            let d = max(w - sin(t * 6.2831853) * along * .55, .001);
            let q = (p * w + axis * along * (1. - w)) / d + .5;
            let pixel = select(sample_first_linear(q), sample_second_linear(q), t >= .5);
            return vec4f(pixel.rgb * (.7 + w * .3), pixel.a);
        }
        case 6u: {
            let grid = max(size / (1. + sin(t * 3.14159265) * 40.), vec2f(1.));
            let p = (floor(uv * grid) + .5) / grid;
            return mix(sample_first(p), sample_second(p), t);
        }
        case 7u: {
            let value = grain(vec2u(uv * size));
            return mix(sample_first(uv), sample_second(uv), smoothstep(value - .03, value + .03, t * 1.06 - .03));
        }
        default: {
            let radius = sin(t * 3.14159265) * 5. / size;
            var sum = vec4f(0.);
            for (var y = -1; y <= 1; y++) {
                for (var x = -1; x <= 1; x++) {
                    let p = uv + vec2f(f32(x), f32(y)) * radius;
                    sum += mix(sample_first_clamped(p), sample_second_clamped(p), t);
                }
            }
            return sum / 9.;
        }
    }
}
