// What every part shares: the uniforms, the kinds of material and the records between the stages.

// World space is metres: x along the lane, y to the left, z up. Lighting is linear.
struct Globals {
    view_proj: mat4x4<f32>,
    light: array<mat4x4<f32>, 2>,
    eye: vec4<f32>,
    right: vec4<f32>,   // scaled by the tangent of the horizontal half angle
    up: vec4<f32>,      // scaled by the tangent of the vertical half angle
    forward: vec4<f32>,
    sun: vec4<f32>,
    bump: vec4<f32>,    // start, length, height, 1 on the open proving ground
    bump_y: vec4<f32>,  // right edge, left edge, vehicle track
    car: vec4<f32>,     // x, y, cos yaw, sin yaw
    fit: vec4<f32>,     // front axle, rear axle, track ratio, lift
    model: array<mat4x4<f32>, 14>,
    style: array<vec4<f32>, 12>,  // S_* below, from body.rs
    area: vec4<f32>,    // uneven road: first x, last x, right edge, left edge
    road: vec4<f32>,    // half width between its sides (0 without one), skirt, lip, 1 with a road map
    weather: vec4<f32>, // overcast, rain, snowfall, time
    cover: array<vec4<f32>, 2>,   // left, right: weights of water, snow and ice
    divide: vec4<f32>,  // first x, step, 0 none / 1 line below / 2 beside the car
    middle: array<vec4<f32>, 64>, // y between the left and right wheels
    paint: vec4<f32>,
    lower: vec4<f32>,   // boxes around the car for reflections: rear, front, half width, height
    upper: vec4<f32>,
    other: array<vec4<f32>, 4>,   // other vehicles: x, y, cos yaw, sin yaw
    extent: array<vec4<f32>, 4>,  // half length, half width, height, ground height; 0 when unused
    sensor: vec4<f32>,  // origin, range (0 without one)
    sweep: vec4<f32>,   // yaw, half angle, height of the drawn area; 1 for another, scaled vehicle, 2 for standing ones
}
@group(0) @binding(0) var<uniform> g: Globals;
@group(1) @binding(0) var shadow_map: texture_depth_2d_array;
@group(1) @binding(1) var shadow_sampler: sampler_comparison;
/// Roads of the map as seen by the camera: asphalt, white and yellow paint, and all of them with
/// the gravel beside them.
@group(1) @binding(2) var layer: texture_2d<f32>;

const K_SOLID = 0u; const K_BODY = 1u; const K_GROUND = 2u; const K_LEAF = 3u; const K_BUMP = 4u;
const K_BUILDING = 5u; const K_CABIN = 6u; const K_WHEEL = 7u; const K_PAINT = 8u; const K_FITTING = 9u;
// Only made here, no mesh has them.
const K_ROAD = 10u; const K_TRACK = 11u;
const PI = 3.14159265;
const S_AXLE = 0;    // front, rear, wheel centre height, opening radius
const S_SIDE = 1;    // side window: front x, slope, rear x, slope
const S_SCREEN = 2;  // windscreen start, end, rear window start, end
const S_PILLAR = 3;  // centre pillar x, slope, rear pillar x, slope
const S_DOOR = 4;    // front, middle and rear shut lines, lower edge height
const S_LAMP = 5;    // height, half height, inner edge, bonnet end
const S_TAIL = 6;    // height, half height, 1 when upright, tailgate seam height
const S_GRILLE = 7;  // height, half height, half width, 1 with corner ducts, -1 for lamps without cells
const S_BED = 8;     // cargo bed start, end, half width, cab gap
const S_HANDLE = 9;  // front x, rear x, height, rear pillar half width
const S_ENDS = 10;   // nose, tail, dark roof start, end
const S_TRIM = 11;   // window line height, sill height, arch cladding, plate height

struct VertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) data: vec4<f32>,
    @location(4) instance: u32,  // model slot,
}
struct Varying {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) data: vec4<f32>,   // kind, metalness, surface parameters
    @location(4) local: vec3<f32>,
}
struct Output { @location(0) color: vec4<f32> }
