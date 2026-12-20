struct Ink {
    @builtin(position) position: vec4f,
    @location(0) color: vec4f,
}

@vertex fn geometry(@location(0) pos: vec3f, @location(1) color: vec4f) -> Ink {
    return Ink(vec4f(pos, 1.), color);
}

@fragment fn ink(v: Ink) -> @location(0) vec4f {
    return v.color;
}

struct Screen {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex fn screen(@builtin(vertex_index) i: u32) -> Screen {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return Screen(vec4f(uv * vec2f(2., -2.) + vec2f(-1., 1.), 0., 1.), uv);
}

@group(0) @binding(0) var linear_sampler: sampler;
@group(0) @binding(1) var source: texture_2d<f32>;
@group(0) @binding(2) var fine: texture_2d<f32>;
@group(0) @binding(3) var mid: texture_2d<f32>;
@group(0) @binding(4) var wide: texture_2d<f32>;
@group(0) @binding(5) var veil: texture_2d<f32>;

// A normalized tent with bilinear taps. Keep dim edges in the pyramid so
// moving hairlines don't flicker across a hard bloom threshold.
@fragment fn reduce(v: Screen) -> @location(0) vec4f {
    let d = 1.0 / vec2f(textureDimensions(source));
    let e = d * vec2f(1., -1.);
    let c = textureSample(source, linear_sampler, v.uv).rgb;
    let corners = textureSample(source, linear_sampler, v.uv + d).rgb
                + textureSample(source, linear_sampler, v.uv - d).rgb
                + textureSample(source, linear_sampler, v.uv + e).rgb
                + textureSample(source, linear_sampler, v.uv - e).rgb;
    return vec4f(c * .5 + corners * .125, 1.);
}

fn noise(p: vec2f) -> f32 {
    return fract(52.9829189 * fract(dot(p, vec2f(.06711056, .00583715))));
}

fn atmosphere(uv: vec2f, size: vec2f) -> vec3f {
    let p = (uv - .5) * size / size.y;
    let sky = vec3f(.0011, .0022, .006);
    let haze = vec3f(.001, .009, .018) * exp(-4. * dot(p, p));
    let q = p - vec2f(.48, -.27);
    let violet = vec3f(.003, .001, .009) * exp(-6. * dot(q, q));
    // Sparse pinpricks fixed to the canvas, independent of window origin.
    let pixel = floor(uv * size);
    let star = smoothstep(.9988, 1., noise(pixel)) * noise(pixel.yx + 3.);
    return sky + haze + violet + vec3f(.055, .095, .15) * star;
}

fn compose(uv: vec2f) -> vec3f {
    let size = vec2f(textureDimensions(source));
    let base = textureSample(source, linear_sampler, uv);
    let glow = .14 * textureSample(fine, linear_sampler, uv).rgb
             + .17 * textureSample(mid, linear_sampler, uv).rgb
             + .23 * textureSample(wide, linear_sampler, uv).rgb
             + .32 * textureSample(veil, linear_sampler, uv).rgb;
    let light = base.rgb + glow + (1. - base.a) * atmosphere(uv, size);
    // Smooth highlight roll-off, with a linear toe for the night sky.
    let mapped = 1. - exp(-1.42 * max(light, vec3f(0.)));
    let grain = noise(floor(uv * size) + 17.) - .5;
    return saturate(mapped + grain * (.00038 + .006 * sqrt(mapped)));
}

@fragment fn linear_output(v: Screen) -> @location(0) vec4f {
    return vec4f(compose(v.uv), 1.);
}

// Rune's non-sRGB swapchains expect display-encoded values.
@fragment fn encoded_output(v: Screen) -> @location(0) vec4f {
    let c = compose(v.uv);
    let encoded = select(1.055 * pow(c, vec3f(1. / 2.4)) - .055, 12.92 * c, c <= vec3f(.0031308));
    return vec4f(encoded, 1.);
}
