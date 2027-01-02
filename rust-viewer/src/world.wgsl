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
    // The plane reflected in: normal, distance; zero for none.
    mirror: vec4<f32>,
    lights: array<Light, 32>,
};

// `grade`, the colour controls' curve, is appended from render.rs
// (`GRADE_WGSL`).


// Texture coordinate transform of the material (tcMod), one row per axis.
// `s.w` is 1 when the surface gives off light (`glow`).
struct TexTransform {
    s: vec4<f32>,
    t: vec4<f32>,
};

@group(0) @binding(0) var<uniform> camera: Camera;
@group(1) @binding(0) var diffuse: texture_2d<f32>;
@group(1) @binding(1) var diffuse_sampler: sampler;
@group(1) @binding(2) var<uniform> tex_transform: TexTransform;
@group(1) @binding(3) var glow: texture_2d<f32>;
@group(2) @binding(0) var lightmap: texture_2d<f32>;
@group(2) @binding(1) var lightmap_sampler: sampler;
// Where the lightmap's light comes from, in model space; alpha 0 unknown.
@group(2) @binding(2) var directions: texture_2d<f32>;
// For the `_detail` entry points only. Normals (128 is 0), height in alpha.
@group(3) @binding(0) var normal_map: texture_2d<f32>;
@group(3) @binding(1) var gloss_map: texture_2d<f32>;
// Gloss brightness and exponent, relief depth and bias of the material.
@group(3) @binding(2) var<uniform> detail: vec4<f32>;

// The options (`Quality::gloss`, `Quality::relief`).
override GLOSS: bool = false;
override RELIEF: bool = false;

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

fn placed(v: VertexIn) -> VertexOut {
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

@vertex
fn vs_main(v: VertexIn) -> VertexOut {
    return placed(v);
}

// The sky box: as far as can be, so that it only shows behind the rest.
@vertex
fn vs_sky(v: VertexIn) -> VertexOut {
    var out = placed(v);
    out.clip.z = out.clip.w;
    return out;
}

// Black behind everything, where no sky is drawn: one triangle over the
// whole view, at the farthest depth.
@vertex
fn vs_background(@builtin(vertex_index) n: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(n & 1u) * 4.0 - 1.0, f32(n >> 1u) * 4.0 - 1.0, 1.0, 1.0);
}

@fragment
fn fs_background() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, 1.0);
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
    var lit = albedo * light;
    // The light it gives off, over what it reflects (`USEGLOW`).
    if (tex_transform.s.w > 0.5 && camera.params.y <= 0.5) {
        lit = lit + textureSample(glow, diffuse_sampler, v.texcoord).rgb;
    }
    return vec4<f32>(min(lit, vec3<f32>(1.0)), base.a * v.color.a);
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

// The aura (added light) of a powerup: the vertex colour, brightest where
// the surface turns away from the eye (a soft outline around the player,
// per pixel), pulsing about twice a second.
@fragment
fn fs_aura(v: VertexOut) -> @location(0) vec4<f32> {
    let n = normalize(v.normal);
    let to_eye = normalize(camera.eye.xyz - v.world);
    let rim = pow(1.0 - abs(dot(n, to_eye)), 2.5);
    let pulse = 0.65 + 0.35 * sin(camera.params.z * 12.0);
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

// Where the look from `eye` (in texture space) through `at` meets the relief:
// DarkPlacesRM's `OffsetMapping` with relief mapping, 10 steps then 5
// halvings, 0.04 deep.
fn relief(at: vec2<f32>, eye: vec3<f32>, dx: vec2<f32>, dy: vec2<f32>) -> vec2<f32> {
    var step_by = vec3<f32>(eye.xy * 0.04 * detail.z * vec2<f32>(-1.0, 1.0), -1.0);
    var p = vec3<f32>(at - step_by.xy * detail.w, 1.0);
    step_by = step_by / 10.0;
    for (var i = 1; i < 10; i = i + 1) {
        p = p + step_by * step(textureSampleGrad(normal_map, diffuse_sampler, p.xy, dx, dy).a, p.z);
    }
    var f = 1.0;
    for (var i = 0; i < 5; i = i + 1) {
        p = p + step_by * (step(textureSampleGrad(normal_map, diffuse_sampler, p.xy, dx, dy).a, p.z) * f - 0.5 * f);
        f = f * 0.5;
    }
    return p.xy;
}

// `shade` with the material's relief and gloss, as DarkPlacesRM lights a
// surface whose light has a direction (`MODE_LIGHTDIRECTIONMAP_MODELSPACE`).
fn shade_detail(v: VertexOut) -> vec4<f32> {
    let n = normalize(v.normal + vec3<f32>(0.0, 0.0, 1e-9));
    // Which way the texture runs on the surface, from the pixels beside:
    // s, then against t (`Mod_BuildTextureVectorsFromNormals`).
    let px = dpdx(v.world);
    let py = dpdy(v.world);
    let dx = dpdx(v.texcoord);
    let dy = dpdy(v.texcoord);
    let ax = cross(py, n);
    let ay = cross(n, px);
    let side = select(-1.0, 1.0, dot(px, ax) >= 0.0);
    let s = normalize((ax * dx.x + ay * dy.x) * side + vec3<f32>(1e-9, 0.0, 0.0));
    let t = normalize((ax * dx.y + ay * dy.y) * -side + vec3<f32>(0.0, 1e-9, 0.0));
    let eye = normalize(camera.eye.xyz - v.world);
    var at = v.texcoord;
    if (RELIEF && detail.z > 0.0) {
        at = relief(at, vec3<f32>(dot(eye, s), dot(eye, t), dot(eye, n)), dx, dy);
    }
    let base = textureSampleGrad(diffuse, diffuse_sampler, at, dx, dy);
    let bump = textureSampleGrad(normal_map, diffuse_sampler, at, dx, dy).xyz * 2.0 - 1.0;
    let facing = normalize(bump.x * s + bump.y * t + bump.z * n);
    var light = textureSample(lightmap, lightmap_sampler, v.lightmap_coord).rgb * v.color.rgb * camera.params.x;
    let direction = textureSample(directions, lightmap_sampler, v.lightmap_coord);
    var source = vec3<f32>(0.0);
    if (v.lightmap_coord.x > 1.5) {
        // A model: its vertices carry the direction (`light_coord`), and
        // their light already counts how they face it.
        let f = v.lightmap_coord - 3.0;
        source = vec3<f32>(f, 1.0 - abs(f.x) - abs(f.y));
        let under = max(-source.z, 0.0);
        source = normalize(vec3<f32>(f - select(vec2<f32>(-under), vec2<f32>(under), f >= vec2<f32>(0.0)), source.z));
    } else if (direction.a > 0.5) {
        source = normalize(direction.xyz * 2.0 - 1.0 + vec3<f32>(0.0, 0.0, 1e-9));
        light = light / max(0.25, dot(source, n));
    }
    var lit = light;
    if (v.lightmap_coord.x <= 1.5 && direction.a > 0.5) {
        lit = light * max(dot(facing, source), 0.0);
    }
    var shine = vec3<f32>(0.0);
    if (GLOSS && dot(source, source) > 0.5) {
        let gloss = textureSampleGrad(gloss_map, diffuse_sampler, at, dx, dy);
        let half_way = normalize(source + eye);
        // `r_shadow_glossexponent` 32.
        let power = 1.0 + (32.0 * detail.y - 1.0) * gloss.a;
        shine = gloss.rgb * detail.x * light * pow(max(dot(facing, half_way), 0.0), max(power, 0.01));
    }
    if (tex_transform.s.w > 0.5 && camera.params.y <= 0.5) {
        shine = shine + textureSampleGrad(glow, diffuse_sampler, at, dx, dy).rgb;
    }
    let albedo = select(base.rgb, vec3<f32>(1.0), camera.params.y > 0.5);
    return vec4<f32>(min(albedo * (lit + dynamic_light(v) + camera.extra.y) + shine, vec3<f32>(1.0)), base.a * v.color.a);
}

@fragment
fn fs_opaque_detail(v: VertexOut) -> @location(0) vec4<f32> {
    return graded(vec4<f32>(shade_detail(v).rgb, 1.0));
}

@fragment
fn fs_alpha_test_detail(v: VertexOut) -> @location(0) vec4<f32> {
    let c = shade_detail(v);
    if (c.a < 0.5) {
        discard;
    }
    return graded(vec4<f32>(c.rgb, 1.0));
}

// A reflecting surface (`MirrorUniform`): the share reflected looking
// straight at it, how much more along it, the distortion, and the surface's
// own alpha; then the reflection's colour, and 1 for `dp_water`, 0 for
// `dp_reflect`.
struct Mirror {
    share: vec4<f32>,
    color: vec4<f32>,
};
@group(3) @binding(1) var reflected: texture_2d<f32>;
@group(3) @binding(2) var<uniform> surface: Mirror;

// DarkPlacesRM's `MODE_WATER` without its refraction, then the surface's
// picture over it; or its `USEREFLECTION`. Alpha premultiplied.
fn reflecting(v: VertexOut, opaque: bool) -> vec4<f32> {
    let bump = normalize(textureSample(normal_map, diffuse_sampler, v.texcoord).xyz - 0.5 + vec3<f32>(0.0, 0.0, 1e-9)).xy;
    let own = graded(shade(v));
    let kept = select(own.a, 1.0, opaque);
    // Faces on another plane than the one reflected in stay plain.
    if (dot(camera.mirror.xyz, camera.mirror.xyz) < 0.5 || abs(dot(v.world, camera.mirror.xyz) - camera.mirror.w) > 1.0) {
        return vec4<f32>(own.rgb * kept, kept);
    }
    // The reflection is half the size of the frame, both the same view.
    let at = v.clip.xy / (2.0 * vec2<f32>(textureDimensions(reflected))) + bump * surface.share.z;
    let mirrored = textureSampleLevel(reflected, lightmap_sampler, at, 0.0).rgb * surface.color.rgb;
    let along = 1.0 - abs(dot(normalize(camera.eye.xyz - v.world), camera.mirror.xyz));
    let share = surface.share.x + surface.share.y * along * along;
    let over = select(1.0, surface.share.w, surface.color.w > 0.5) * kept;
    if (surface.color.w > 0.5) {
        return vec4<f32>(own.rgb * over + (1.0 - over) * share * mirrored, 1.0 - (1.0 - over) * (1.0 - share));
    }
    return vec4<f32>(mix(own.rgb * kept, mirrored, share), mix(kept, 1.0, share));
}

@fragment
fn fs_mirror_detail(v: VertexOut) -> @location(0) vec4<f32> {
    return reflecting(v, false);
}

@fragment
fn fs_mirror_opaque_detail(v: VertexOut) -> @location(0) vec4<f32> {
    return vec4<f32>(reflecting(v, true).rgb, 1.0);
}
