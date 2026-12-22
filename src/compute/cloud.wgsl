struct Cloud {
    start: u32, end: u32, seed: u32, mode: u32,
    center_scale: vec4f, color_phase: vec4f,
    right_focal: vec4f, up_pixels: vec4f, forward: vec4f, half_size: vec4f,
    morph: vec4f,
}
// Scalar fields keep the scene's 28-byte stride (vec3f would add padding).
struct Vertex {
    x: f32, y: f32, z: f32, r: f32, g: f32, b: f32, a: f32,
}
@group(0) @binding(0) var<storage, read> clouds: array<Cloud>;
@group(0) @binding(1) var<storage, read_write> vertices: array<Vertex>;
const NEAR = 0.001; // scene::Frame::project

fn random(n: u32) -> f32 {
    let state = n * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return f32(((word >> 22u) ^ word) >> 8u) / 16777216.0;
}

fn orbit(c: Cloud, i: u32, mode: u32) -> vec3f {
    let t = c.color_phase.w;
    let u = random(i);
    let v = random(i + 1u) - 0.5;
    let w = random(i + 2u) - 0.5;
    if mode == 4u {
        let q = round(vec3f(u - 0.5, v, w) * 12.) / 8.;
        return vec3f(q.x*cos(t)-q.z*sin(t), q.y, q.x*sin(t)+q.z*cos(t));
    }
    if mode == 3u {
        let a = t + 12.56637*u + select(0., 3.14159, (i & 4u) != 0u);
        let r = 0.54 + v*0.08;
        return vec3f(r*cos(a), 2.1*(u-0.5)+w*0.04, r*sin(a));
    }
    if mode == 2u {
        let a = 6.2831853*u + t;
        let y = 2.*v;
        let r = sqrt(max(0., 1. - y*y));
        return vec3f(r*cos(a), y, r*sin(a)) * (1.+0.025*w);
    }
    if mode == 1u {
        let a = 6.2831853 * u + t;
        let tube = 0.09 + 0.18 * abs(sin(2.0 * a + t));
        return vec3f(sin(a), 0.52 * sin(2.0 * a) + tube * v, 0.44 * cos(a) + tube * w);
    }
    // Three spiral arms with a warped disk and a dense, faster core.
    let r = 0.06 + 0.94 * u;
    let a = 2.0943951 * f32(i % 3u) + 7.5 * r + t + v * (0.25 + r)
          + 0.55 * (1.0 - r) * sin(t + 4.0 * r);
    let h = 0.12 * r * sin(2.0 * a - t) + w * (0.21 - 0.14 * r);
    return vec3f(r * cos(a), h, r * sin(a));
}

@compute @workgroup_size(64)
fn simulate(@builtin(global_invocation_id) id: vec3u) {
    let n = id.x;
    var lo = 0u;
    var hi = arrayLength(&clouds);
    if n >= clouds[hi - 1u].end { return; }
    while lo < hi {
        let mid = (lo + hi) / 2u;
        if n < clouds[mid].end { hi = mid; } else { lo = mid + 1u; }
    }
    let c = clouds[lo];
    let i = (n - c.start) * 4u + c.seed;
    var sample = orbit(c, i, c.mode);
    if c.morph.y > 0. {
        sample = mix(sample, orbit(c, i, u32(c.morph.x)), c.morph.y);
    }
    let p = c.center_scale.xyz + sample * c.center_scale.w;
    let z = dot(p, c.forward.xyz);
    let xy = vec2f(dot(p, c.right_focal.xyz), dot(p, c.up_pixels.xyz))
           * (c.right_focal.w / max(z, NEAR));
    let intensity = random(i + 3u);
    let radius = c.up_pixels.w * (0.65 + 0.7 * intensity);
    let corners = array(vec2f(-0.866,-0.5), vec2f(0.866,-0.5), vec2f(0.0,1.0));
    let rgb = c.color_phase.xyz;
    for (var j = 0u; j < 3u; j++) {
        let ndc = (xy + radius * corners[j]) / c.half_size.xy;
        var vertex = Vertex(ndc.x, ndc.y, 1. - NEAR / max(z, NEAR),
                            rgb.r, rgb.g, rgb.b, 0.18 + 0.7 * intensity);
        // Overwrite stale triangles when the camera crosses the near plane.
        if z < NEAR { vertex = Vertex(); }
        vertices[3u * n + j] = vertex;
    }
}
