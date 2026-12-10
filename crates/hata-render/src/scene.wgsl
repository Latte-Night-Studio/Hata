// Hata's view: a ground with a module grid, and instanced parallelepipeds (beams, fills, roof
// planes, blocks) lit by one sun and a sky. A side of a part shows its colour, or a layer of the
// block atlas (Minecraft's textures, read from the user's jar).

struct Globals {
    view_proj: mat4x4<f32>,
    eye: vec4<f32>,
    // xyz: unit vector towards the sun.
    sun: vec4<f32>,
    // x, y: centre of the ground on X and Z; z: half its size; w: module width in blocks.
    ground: vec4<f32>,
    // rgb: the sky, which distant things fade into.
    sky: vec4<f32>,
    // x: 1 when the target stores what it is given (not an sRGB format), so the shader applies
    // the sRGB curve itself; 0 when the target encodes on write.
    output: vec4<f32>,
};

fn srgb_encode(linear: vec3<f32>) -> vec3<f32> {
    let low = linear * 12.92;
    let high = 1.055 * pow(linear, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(high, low, linear <= vec3<f32>(0.0031308));
}

// The colour as the target wants it.
fn finish(color: vec4<f32>) -> vec4<f32> {
    if g.output.x > 0.5 {
        return vec4<f32>(srgb_encode(color.rgb), color.a);
    }
    return color;
}

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var atlas: texture_2d_array<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;

const NO_LAYER: u32 = 0xffffu;
const SWAP: u32 = 1u;
const FLIP_U: u32 = 2u;
const FLIP_V: u32 = 4u;
const TINT: u32 = 8u;
const PART_UV: u32 = 0x1000000u;
const TRANSLUCENT: u32 = 0x2000000u;
// The fragment's copy of TRANSLUCENT, next to the side's four bits.
const BLEND: u32 = 16u;

// The directions u and v grow along on each side (the game's defaults: hata_mc::frame).
var<private> FACE_U: array<vec3<f32>, 6> = array<vec3<f32>, 6>(
    vec3<f32>(0.0, 0.0, -1.0), vec3<f32>(0.0, 0.0, 1.0),
    vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(1.0, 0.0, 0.0),
    vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(-1.0, 0.0, 0.0),
);
var<private> FACE_V: array<vec3<f32>, 6> = array<vec3<f32>, 6>(
    vec3<f32>(0.0, -1.0, 0.0), vec3<f32>(0.0, -1.0, 0.0),
    vec3<f32>(0.0, 0.0, 1.0), vec3<f32>(0.0, 0.0, -1.0),
    vec3<f32>(0.0, -1.0, 0.0), vec3<f32>(0.0, -1.0, 0.0),
);

// How far along `axis` (a unit axis, either sign) a point of the unit cell lies, from 0 to 1.
fn along(axis: vec3<f32>, p: vec3<f32>) -> f32 {
    return dot(axis, p) + select(0.0, 1.0, axis.x + axis.y + axis.z < 0.0);
}

var<private> FACE_NORMAL: array<vec3<f32>, 6> = array<vec3<f32>, 6>(
    vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(-1.0, 0.0, 0.0),
    vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(0.0, -1.0, 0.0),
    vec3<f32>(0.0, 0.0, 1.0), vec3<f32>(0.0, 0.0, -1.0),
);

// The corners of each face of the unit cube, counter-clockwise as seen from outside.
var<private> FACE_CORNER: array<vec3<f32>, 24> = array<vec3<f32>, 24>(
    vec3<f32>(1.0, 0.0, 1.0), vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(1.0, 1.0, 0.0), vec3<f32>(1.0, 1.0, 1.0),
    vec3<f32>(0.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0), vec3<f32>(0.0, 1.0, 1.0), vec3<f32>(0.0, 1.0, 0.0),
    vec3<f32>(0.0, 1.0, 1.0), vec3<f32>(1.0, 1.0, 1.0), vec3<f32>(1.0, 1.0, 0.0), vec3<f32>(0.0, 1.0, 0.0),
    vec3<f32>(0.0, 0.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(1.0, 0.0, 1.0), vec3<f32>(0.0, 0.0, 1.0),
    vec3<f32>(0.0, 0.0, 1.0), vec3<f32>(1.0, 0.0, 1.0), vec3<f32>(1.0, 1.0, 1.0), vec3<f32>(0.0, 1.0, 1.0),
    vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 1.0, 0.0),
);

var<private> TRIANGLES: array<u32, 6> = array<u32, 6>(0u, 1u, 2u, 0u, 2u, 3u);

struct Part {
    @location(0) origin: vec3<f32>,
    @location(1) ax: vec3<f32>,
    @location(2) ay: vec3<f32>,
    @location(3) az: vec3<f32>,
    @location(4) color: vec4<f32>,
    // Two atlas layers in each of x, y, z (sides in FACE_NORMAL order); w: four bits a side.
    @location(5) skin: vec4<u32>,
};

struct PartOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) world: vec3<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) @interpolate(flat) layer: u32,
    @location(5) @interpolate(flat) bits: u32,
};

@vertex
fn part_vs(@builtin(vertex_index) index: u32, part: Part) -> PartOut {
    let face = index / 6u;
    let corner = FACE_CORNER[face * 4u + TRIANGLES[index % 6u]];
    let world = part.origin + corner.x * part.ax + corner.y * part.ay + corner.z * part.az;
    // The cofactor matrix carries normals through the part's linear map.
    let n = FACE_NORMAL[face];
    let normal = n.x * cross(part.ay, part.az) + n.y * cross(part.az, part.ax) + n.z * cross(part.ax, part.ay);
    var out: PartOut;
    out.clip = g.view_proj * vec4<f32>(world, 1.0);
    out.color = part.color;
    out.normal = normalize(normal);
    out.world = world;
    let packed = part.skin[face / 2u];
    out.layer = (packed >> (16u * (face % 2u))) & 0xffffu;
    out.bits = (part.skin.w >> (4u * face)) & 0xfu;
    if (part.skin.w & TRANSLUCENT) != 0u {
        out.bits |= BLEND;
    }
    // Where on the side this corner is: over the block the part stands in, so a half slab
    // shows half a texture; or over the part itself, for planes that lie across their block.
    var p = world - floor(part.origin + vec3<f32>(0.001));
    if (part.skin.w & PART_UV) != 0u {
        p = corner;
    }
    let s = along(FACE_U[face], p);
    let t = along(FACE_V[face], p);
    var uv = select(vec2<f32>(s, t), vec2<f32>(t, s), (out.bits & SWAP) != 0u);
    if (out.bits & FLIP_U) != 0u {
        uv.x = 1.0 - uv.x;
    }
    if (out.bits & FLIP_V) != 0u {
        uv.y = 1.0 - uv.y;
    }
    out.uv = uv;
    return out;
}

fn lit(color: vec3<f32>, normal: vec3<f32>) -> vec3<f32> {
    let sun = max(dot(normal, g.sun.xyz), 0.0);
    let sky = 0.5 + 0.5 * normal.y;
    return color * (0.22 + 0.28 * sky + 0.62 * sun);
}

fn fog(color: vec3<f32>, world: vec3<f32>) -> vec3<f32> {
    let far = g.ground.z;
    let d = distance(world.xz, g.eye.xz);
    let f = smoothstep(far * 0.45, far, d);
    return mix(color, g.sky.rgb, f);
}

@fragment
fn part_fs(in: PartOut) -> @location(0) vec4<f32> {
    // Sampled on every fragment (texture sampling needs uniform control flow), used where the
    // side has a layer.
    let last = textureNumLayers(atlas) - 1u;
    let texel = textureSample(atlas, atlas_sampler, in.uv, min(in.layer, last));
    var base = in.color;
    if in.layer != NO_LAYER {
        // Clear pixels are holes; a see-through texture blends the rest by its alpha.
        let blend = (in.bits & BLEND) != 0u;
        if texel.a < select(0.5, 0.004, blend) {
            discard;
        }
        let tint = select(vec3<f32>(1.0), in.color.rgb, (in.bits & TINT) != 0u);
        base = vec4<f32>(texel.rgb * tint, select(1.0, texel.a, blend));
    }
    return finish(vec4<f32>(fog(lit(base.rgb, in.normal), in.world), base.a));
}

struct GroundOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
};

var<private> QUAD: array<vec2<f32>, 6> = array<vec2<f32>, 6>(
    vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
    vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0),
);

@vertex
fn ground_vs(@builtin(vertex_index) index: u32) -> GroundOut {
    let q = QUAD[index] * g.ground.z;
    let world = vec3<f32>(g.ground.x + q.x, 0.0, g.ground.y + q.y);
    var out: GroundOut;
    out.clip = g.view_proj * vec4<f32>(world, 1.0);
    out.world = world;
    return out;
}

// 1 on a grid line `spacing` apart, 0 between, antialiased by the pixel footprint.
fn grid_line(coord: vec2<f32>, spacing: f32) -> f32 {
    let p = coord / spacing;
    let w = max(fwidth(p), vec2<f32>(1e-4));
    let d = abs(fract(p - 0.5) - 0.5) / w;
    let line = 1.0 - clamp(min(d.x, d.y), 0.0, 1.0);
    // Lines thinner than a pixel fade out instead of turning into noise.
    return line * (1.0 - smoothstep(0.25, 0.6, max(w.x, w.y)));
}

@fragment
fn ground_fs(in: GroundOut) -> @location(0) vec4<f32> {
    let grass = vec3<f32>(0.085, 0.13, 0.065);
    let block = grid_line(in.world.xz, 1.0);
    let modules = grid_line(in.world.xz, g.ground.w);
    var c = mix(grass, grass * 0.72, block * 0.6);
    c = mix(c, vec3<f32>(0.30, 0.36, 0.26), modules * 0.8);
    return finish(vec4<f32>(fog(c * (0.5 + 0.62 * max(g.sun.y, 0.0)), in.world), 1.0));
}
