// Map surfaces: base texture times lightmap (or vertex color), in gamma
// space like the Quake 3 renderers, then scaled by the overbright factor.

// A dynamic light: xyz centre and w radius, then colour.
struct Light {
    origin: vec4<f32>,
    color: vec4<f32>,
};

struct Camera {
    view_proj: mat4x4<f32>,
    // x: overbright multiplier, y: 1 to show the lighting alone,
    // z: time in seconds, w: number of lights.
    params: vec4<f32>,
    // The colour controls' ramp (see `grade`).
    ramp: vec4<f32>,
    // x: saturation, y: ambient light (`r_ambient` / 64).
    extra: vec4<f32>,
    // xyz: the eye's position (for the armour aura), w unused.
    eye: vec4<f32>,
    lights: array<Light, 32>,
};

// `grade`, the colour controls' curve, is appended from render.rs
// (`GRADE_WGSL`).


// Texture coordinate transform of the material (tcMod), one row per axis.
struct TexTransform {
    s: vec4<f32>,
    t: vec4<f32>,
};

@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var diffuse: texture_2d<f32>;
@group(1) @binding(1) var diffuse_sampler: sampler;
@group(1) @binding(2) var<uniform> tex_transform: TexTransform;
@group(2) @binding(0) var lightmap: texture_2d<f32>;
@group(2) @binding(1) var lightmap_sampler: sampler;

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) texcoord: vec2<f32>,
    @location(2) lightmap_coord: vec2<f32>,
    @location(3) color: vec4<f32>,
    // Spinning models: xyz is the turning point, w the speed in radians
    // per second (0 for everything else).
    @location(4) pivot: vec4<f32>,
    @location(5) normal: vec3<f32>,
};

struct VertexOut {
    @builtin(position) @invariant clip: vec4<f32>,
    @location(0) texcoord: vec2<f32>,
    @location(1) lightmap_coord: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) world: vec3<f32>,
    @location(4) normal: vec3<f32>,
};

@vertex
fn vs_main(v: VertexIn) -> VertexOut {
    var out: VertexOut;
    var position = v.position;
    var normal = v.normal;
    if (v.pivot.w != 0.0) {
        let angle = camera.params.z * v.pivot.w;
        let c = cos(angle);
        let s = sin(angle);
        let d = position - v.pivot.xyz;
        position = v.pivot.xyz + vec3<f32>(d.x * c - d.y * s, d.x * s + d.y * c, d.z);
        normal = vec3<f32>(normal.x * c - normal.y * s, normal.x * s + normal.y * c, normal.z);
    }
    out.world = position;
    out.normal = normal;
    out.clip = camera.view_proj * vec4<f32>(position, 1.0);
    let st = vec3<f32>(v.texcoord, 1.0);
    out.texcoord = vec2<f32>(dot(tex_transform.s.xyz, st), dot(tex_transform.t.xyz, st));
    out.lightmap_coord = v.lightmap_coord;
    out.color = v.color;
    return out;
}

// Dynamic lights as DarkPlacesRM's light pass without shadows: the
// light's colour times the surface's facing (Lambert) times the
// attenuation of `R_Shadow_MakeTextures` (`r_shadow_lightattenuation-
// linearscale 2`, `dividebias 1`), whose gradient texture reaches 0 at
// 0.9375 of the radius.
fn dynamic_light(v: VertexOut) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    let count = u32(camera.params.w);
    let has_normal = dot(v.normal, v.normal) > 0.01;
    for (var i = 0u; i < count; i = i + 1u) {
        let l = camera.lights[i];
        let to_light = l.origin.xyz - v.world;
        // Out of reach, before the square root: most of the screen.
        let reach = l.origin.w * 0.9375;
        let squared = dot(to_light, to_light);
        if (squared >= reach * reach) {
            continue;
        }
        let dist = sqrt(squared) / reach;
        let atten = min((1.0 - dist) * 2.0 / (1.0 + dist * dist), 255.0 / 256.0);
        var facing = 1.0;
        if (has_normal) {
            facing = max(dot(normalize(v.normal), to_light / max(length(to_light), 0.001)), 0.0);
        }
        sum = sum + l.color.rgb * (atten * facing);
    }
    return sum;
}

fn shade(v: VertexOut) -> vec4<f32> {
    let base = textureSample(diffuse, diffuse_sampler, v.texcoord);
    // Vertex-lit surfaces bind a white lightmap; lightmapped ones carry a
    // white vertex color, so one formula covers both. Dynamic lights add
    // to it.
    let light = textureSample(lightmap, lightmap_sampler, v.lightmap_coord).rgb * v.color.rgb * camera.params.x + dynamic_light(v) + camera.extra.y;
    let albedo = select(base.rgb, vec3<f32>(1.0), camera.params.y > 0.5);
    return vec4<f32>(min(albedo * light, vec3<f32>(1.0)), base.a * v.color.a);
}

// DarkPlaces applies the ramp to the whole screen (the display's gamma);
// here each surface's colour as it is drawn: the same for opaque ones,
// close for the blended ones over them.
fn graded(c: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(grade(c.rgb, camera.ramp, camera.extra.x), c.a);
}

// The opaque surfaces' depth alone: its colour is not written.
@fragment
fn fs_depth() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0);
}

@fragment
fn fs_opaque(v: VertexOut) -> @location(0) vec4<f32> {
    return graded(vec4<f32>(shade(v).rgb, 1.0));
}

@fragment
fn fs_alpha_test(v: VertexOut) -> @location(0) vec4<f32> {
    let c = shade(v);
    if (c.a < 0.5) {
        discard;
    }
    return graded(vec4<f32>(c.rgb, 1.0));
}

@fragment
fn fs_blend(v: VertexOut) -> @location(0) vec4<f32> {
    return graded(shade(v));
}

// The sky box: its texture, unlit.
@fragment
fn fs_sky(v: VertexOut) -> @location(0) vec4<f32> {
    return graded(textureSample(diffuse, diffuse_sampler, v.texcoord));
}

// The aura (added light) of armour, megahealth and powerups: the vertex
// colour, brightest where the surface turns away from the eye (a soft
// outline around the player, per pixel). The vertex alpha sets the pace:
// 1 breathes slowly (armour, megahealth), 0 pulses fast and deeper
// (powerups).
@fragment
fn fs_aura(v: VertexOut) -> @location(0) vec4<f32> {
    let n = normalize(v.normal);
    let to_eye = normalize(camera.eye.xyz - v.world);
    let rim = pow(1.0 - abs(dot(n, to_eye)), 2.5);
    let fast = 1.0 - v.color.a;
    let depth = 0.2 + 0.15 * fast;
    let pulse = 1.0 - depth + depth * sin(camera.params.z * (5.0 + 7.0 * fast));
    return vec4<f32>(v.color.rgb * rim * pulse, 1.0);
}

// Multiply blending uses the texture as a filter without lighting.
// A `dp_camera` surface: its camera's square view, drawn into the
// material's texture, laid on the face by its own texture coordinates
// (without the shader's tcMods), as DarkPlacesRM draws camera surfaces.
@fragment
fn fs_camera(v: VertexOut) -> @location(0) vec4<f32> {
    return vec4<f32>(textureSample(diffuse, diffuse_sampler, v.texcoord).rgb, 1.0);
}

@fragment
fn fs_filter(v: VertexOut) -> @location(0) vec4<f32> {
    return textureSample(diffuse, diffuse_sampler, v.texcoord);
}

// Decals darken what is behind them by the texture times the vertex
// colour (`GL_ZERO, GL_ONE_MINUS_SRC_COLOR`), without lighting.
@fragment
fn fs_decal(v: VertexOut) -> @location(0) vec4<f32> {
    return vec4<f32>(textureSample(diffuse, diffuse_sampler, v.texcoord).rgb * v.color.rgb, 1.0);
}
