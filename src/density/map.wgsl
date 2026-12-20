struct View {
    eye: vec3f, total: f32,
    right: vec3f, half_width: f32,
    up: vec3f, half_height: f32,
    forward: vec3f, focal: f32,
}

@group(0) @binding(0) var<uniform> camera: View;
@group(0) @binding(1) var counts: texture_2d<u32>;
const PI = 3.14159265359;

@vertex fn screen(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(uv * 2. - 1., 0., 1.);
}

// Each texel is a sum. The fraction of the sphere in its latitude band
// is sin(colatitude at center) * sin(half the band's angular height).
fn density(uv: vec2f, level: i32) -> f32 {
    let size = vec2f(textureDimensions(counts, level));
    let cell = min(floor(uv * size), size - 1.);
    let count = f32(textureLoad(counts, vec2i(cell), level).x);
    let step_angle = PI / size.y;
    let band = sin((cell.y + .5) * step_angle) * sin(.5 * step_angle);
    let expected = camera.total * band / size.x;
    return count / max(expected, 1e-10);
}

@fragment fn heat(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
    let dx = pixel.x - camera.half_width;
    let dy = camera.half_height - pixel.y;
    let ray = normalize(camera.forward * camera.focal + camera.right * dx + camera.up * dy);
    let along = -dot(camera.eye, ray);
    let closest = camera.eye + ray * along;
    let chord2 = 1. - dot(closest, closest);
    if chord2 < 0. { discard; }
    let chord = sqrt(chord2);
    // Match Layer::pick: only the near, front-facing intersection is selectable.
    let distance_to_hit = along - chord;
    if distance_to_hit <= 0. { discard; }
    let n = closest - ray * chord;
    let radius = length(n.xz);
    var longitude = 0.;
    if radius > 0. { longitude = atan2(n.x, n.z); }
    let uv = saturate(vec2f(.5 + longitude / (2. * PI), atan2(radius, n.y) / PI));

    // A pixel subtends cos(view angle)^3 / focal^2 steradians. Convert to
    // surface area, then base cells, without derivatives across the dateline.
    let cosine = dot(ray, camera.forward);
    let size = vec2f(textureDimensions(counts));
    let scale = distance_to_hit * cosine * size.y / (camera.focal * PI);
    let footprint = scale * sqrt(cosine / max(chord * radius, .00001));
    let last = i32(textureNumLevels(counts)) - 1;
    let lod = clamp(log2(max(footprint, 1.)), 0., f32(last));
    let level = i32(lod);
    let ratio = mix(density(uv, level), density(uv, min(level + 1, last)), fract(lod));

    let intensity = log2(1. + ratio);
    let hot = smoothstep(3., 7., intensity);
    let tint = mix(vec3f(.015, .69, 1.), vec3f(1.65, .52, .055), hot);
    let opacity = .012 + .85 * (1. - exp(-.62 * intensity));

    // Anchor sparkle to occupied cells so highlights rotate with the map.
    let cells = uv * size;
    let seed = floor(min(cells, size - 1.) / exp2(f32(level)));
    let noise = fract(52.9829189 * fract(dot(seed, vec2f(.06711056, .00583715))));
    let local = abs(fract(cells) - .5);
    let pixel_size = max(footprint, .0001);
    let detail = 1. - smoothstep(.12, .4, footprint);
    let node = 1. - smoothstep(.25, 1.25, length(local) / pixel_size);
    let spark = mix(smoothstep(.965, 1., noise), node, detail);
    let edge = (.5 - max(local.x, local.y)) / pixel_size;
    let grid = detail * (1. - smoothstep(.0, .85, edge));
    let light = tint * (.095 + .066 * min(intensity, 10.)) * (1. - .55 * grid);
    let glitter = (tint + .4) * spark * saturate(intensity) * .95;
    return vec4f(light + glitter, opacity);
}
