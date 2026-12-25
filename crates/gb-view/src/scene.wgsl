struct Globals {
    view_proj: mat4x4<f32>,
    camera_position: vec4<f32>,
    light_direction: vec4<f32>,
};

@group(0) @binding(0) var<uniform> globals: Globals;

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    // Per-instance model matrix, one column per attribute.
    @location(2) model_0: vec4<f32>,
    @location(3) model_1: vec4<f32>,
    @location(4) model_2: vec4<f32>,
    @location(5) model_3: vec4<f32>,
    @location(6) color: vec4<f32>,
    // Picking id; `x` carries it, the rest is padding.
    @location(7) object_id: vec4<u32>,
};

struct VertexOut {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) world_position: vec3<f32>,
    @location(2) color: vec4<f32>,
    // Flat: an id must not be interpolated across a triangle.
    @location(3) @interpolate(flat) object_id: u32,
};

@vertex
fn vs_main(in: VertexIn) -> VertexOut {
    let model = mat4x4<f32>(in.model_0, in.model_1, in.model_2, in.model_3);
    let world = model * vec4<f32>(in.position, 1.0);

    var out: VertexOut;
    out.clip_position = globals.view_proj * world;
    out.normal = (model * vec4<f32>(in.normal, 0.0)).xyz;
    out.world_position = world.xyz;
    out.color = in.color;
    out.object_id = in.object_id.x;
    return out;
}

@fragment
fn fs_surface(in: VertexOut) -> @location(0) vec4<f32> {
    let normal = normalize(in.normal);
    let light = normalize(globals.light_direction.xyz);
    let to_eye = normalize(globals.camera_position.xyz - in.world_position);

    let diffuse = max(dot(normal, light), 0.0);
    // A weak second light at the viewer: without it every face turned away
    // from the key light collapses into the same near-black.
    let fill = max(dot(normal, to_eye), 0.0);
    let half_vector = normalize(light + to_eye);
    let specular = pow(max(dot(normal, half_vector), 0.0), 48.0);

    let color = in.color.rgb * (0.16 + 0.55 * diffuse + 0.45 * fill)
        + vec3<f32>(specular) * 0.12;
    return vec4<f32>(color, 1.0);
}

@fragment
fn fs_xray(in: VertexOut) -> @location(0) vec4<f32> {
    let normal = normalize(in.normal);
    let to_eye = normalize(globals.camera_position.xyz - in.world_position);
    // Faces seen edge-on are denser, which keeps the shape readable.
    let facing = abs(dot(normal, to_eye));
    return vec4<f32>(in.color.rgb, 0.12 + 0.35 * (1.0 - facing));
}

@fragment
fn fs_line(in: VertexOut) -> @location(0) vec4<f32> {
    return in.color;
}

@fragment
fn fs_id(in: VertexOut) -> @location(0) u32 {
    return in.object_id;
}
