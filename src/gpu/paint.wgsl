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
@group(0) @binding(6) var<uniform> style: vec4f; // linear background RGB, bloom strength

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

fn compose(uv: vec2f) -> vec3f {
    let base = textureSample(source, linear_sampler, uv);
    let light = base.rgb + (1. - base.a) * style.rgb;
    if style.w == 0. {
        return saturate(light);
    }
    let glow = .14 * textureSample(fine, linear_sampler, uv).rgb
             + .17 * textureSample(mid, linear_sampler, uv).rgb
             + .23 * textureSample(wide, linear_sampler, uv).rgb
             + .32 * textureSample(veil, linear_sampler, uv).rgb;
    // At unit strength use the legacy bloom weights and highlight roll-off.
    let mapped = 1. - exp(-1.42 * max(light + glow, vec3f(0.)));
    return mix(saturate(light), mapped, min(style.w, 1.));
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
