struct Screen {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex fn screen(@builtin(vertex_index) i: u32) -> Screen {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return Screen(vec4f(uv * vec2f(2., -2.) + vec2f(-1., 1.), 0., 1.), uv);
}

struct Camera {
    eye: vec3f, land: f32,
    forward: vec3f, focal: f32,
    right: vec3f, paper: f32,
    half_size: vec2f,
}

@group(0) @binding(0) var atlas: texture_2d<f32>;
@group(0) @binding(1) var trilinear: sampler;
@group(0) @binding(2) var<uniform> camera: Camera;

// Bilinear filtering between sRGB views averages in linear light.
@fragment fn reduce(v: Screen) -> @location(0) vec4f {
    return textureSampleLevel(atlas, trilinear, v.uv, 0.);
}

fn wrapped(d: vec2f) -> vec2f {
    return vec2f(d.x - round(d.x), d.y);
}

@fragment fn earth(v: Screen) -> @location(0) vec4f {
    let up = cross(camera.right, camera.forward);
    let p = (v.position.xy - camera.half_size) * vec2f(1., -1.);
    let ray = normalize(camera.forward * camera.focal + camera.right * p.x + up * p.y);

    // Closest point on the ray to the center. Working perpendicular to the
    // ray avoids subtracting two squared orbital distances at the limb.
    let closest = cross(ray, cross(camera.eye, ray));
    let h2 = 1. - dot(closest, closest);
    let coverage = saturate(.5 + h2 / max(fwidth(h2), 1e-7));
    let h = sqrt(max(0., h2));
    let n = normalize(closest - h * ray);

    // East is +X, Greenwich +Z, north +Y. Wrap derivatives independently
    // of the coordinate so the date line does not select the coarsest mip.
    let lon = atan2(n.x, select(n.z, 1., dot(n.xz, n.xz) == 0.));
    let lat = atan2(n.y, length(n.xz));
    let uv = vec2f(.5, .5) + vec2f(lon, -lat) * vec2f(.15915494309, .31830988618);
    let dx = wrapped(dpdx(uv));
    let dy = wrapped(dpdy(uv));
    if coverage <= 0. || dot(camera.eye, ray) >= 0. {
        return vec4f(0.);
    }

    var surface = vec3f(.024, .065, .108);
    if camera.land > 0. {
        let rgb = textureSampleGrad(atlas, trilinear, uv, dx, dy).rgb;
        let gray = dot(rgb, vec3f(.2126, .7152, .0722));
        surface = mix(vec3f(gray), rgb, .72) + vec3f(.009, .023, .038);
    }
    // A view-relative soft key leaves coastlines legible on the shadow side.
    let key = normalize(-camera.forward - .52 * camera.right + .42 * up);
    let diffuse = .34 + .84 * smoothstep(-.32, 1., dot(n, key));
    let shade = diffuse * (.65 + .35 * sqrt(h));
    let color = surface * shade + camera.paper * vec3f(.055, .064, .066);
    return vec4f(saturate(color) * coverage, coverage);
}
