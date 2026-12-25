struct Uniforms {
    view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    light_dir: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;

struct VertexIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
};

struct VertexOut {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) world_position: vec3<f32>,
};

@vertex
fn vs_main(in: VertexIn) -> VertexOut {
    var out: VertexOut;
    out.clip_position = u.view_proj * vec4<f32>(in.position, 1.0);
    out.normal = in.normal;
    out.world_position = in.position;
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let normal = normalize(in.normal);
    let light = normalize(u.light_dir.xyz);
    let to_eye = normalize(u.camera_pos.xyz - in.world_position);

    // Lambert plus a Blinn-Phong highlight: enough to judge whether the mesh is
    // lit and depth-sorted correctly, nothing more.
    let diffuse = max(dot(normal, light), 0.0);
    let half_vector = normalize(light + to_eye);
    let specular = pow(max(dot(normal, half_vector), 0.0), 48.0);

    let base = vec3<f32>(0.55, 0.62, 0.72);
    let ambient = vec3<f32>(0.16, 0.18, 0.22);
    let color = ambient + base * diffuse + vec3<f32>(1.0) * specular * 0.35;

    return vec4<f32>(color, 1.0);
}
