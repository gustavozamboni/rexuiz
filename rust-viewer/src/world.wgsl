// Map surfaces: base texture times lightmap (or vertex color), in gamma
// space like the Quake 3 renderers, then scaled by the overbright factor.

struct Camera {
    view_proj: mat4x4<f32>,
    // x: overbright multiplier, y: 1 to show the lighting alone,
    // z: time in seconds.
    params: vec4<f32>,
};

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
};

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) texcoord: vec2<f32>,
    @location(1) lightmap_coord: vec2<f32>,
    @location(2) color: vec4<f32>,
};

@vertex
fn vs_main(v: VertexIn) -> VertexOut {
    var out: VertexOut;
    var position = v.position;
    if (v.pivot.w != 0.0) {
        let angle = camera.params.z * v.pivot.w;
        let c = cos(angle);
        let s = sin(angle);
        let d = position - v.pivot.xyz;
        position = v.pivot.xyz + vec3<f32>(d.x * c - d.y * s, d.x * s + d.y * c, d.z);
    }
    out.clip = camera.view_proj * vec4<f32>(position, 1.0);
    let st = vec3<f32>(v.texcoord, 1.0);
    out.texcoord = vec2<f32>(dot(tex_transform.s.xyz, st), dot(tex_transform.t.xyz, st));
    out.lightmap_coord = v.lightmap_coord;
    out.color = v.color;
    return out;
}

fn shade(v: VertexOut) -> vec4<f32> {
    let base = textureSample(diffuse, diffuse_sampler, v.texcoord);
    // Vertex-lit surfaces bind a white lightmap; lightmapped ones carry a
    // white vertex color, so one formula covers both.
    let light = textureSample(lightmap, lightmap_sampler, v.lightmap_coord).rgb * v.color.rgb * camera.params.x;
    let albedo = select(base.rgb, vec3<f32>(1.0), camera.params.y > 0.5);
    return vec4<f32>(min(albedo * light, vec3<f32>(1.0)), base.a * v.color.a);
}

@fragment
fn fs_opaque(v: VertexOut) -> @location(0) vec4<f32> {
    return vec4<f32>(shade(v).rgb, 1.0);
}

@fragment
fn fs_alpha_test(v: VertexOut) -> @location(0) vec4<f32> {
    let c = shade(v);
    if (c.a < 0.5) {
        discard;
    }
    return vec4<f32>(c.rgb, 1.0);
}

@fragment
fn fs_blend(v: VertexOut) -> @location(0) vec4<f32> {
    return shade(v);
}

// Multiply blending uses the texture as a filter without lighting.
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
