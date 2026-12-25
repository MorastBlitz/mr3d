//! Phase 0 viewport spike.
//!
//! Two modes:
//!
//! - `--headless [--frames N] [--segments S] [--rings R] [--width W] [--height H]`
//!   creates a GPU device without a window, renders the scene offscreen and
//!   reports frame timings. This is the mode that produces numbers.
//! - default: an `eframe` window showing the same scene plus egui UI on top, to
//!   confirm that egui and a custom 3D pass coexist.

mod camera;
mod mesh;
mod renderer;

use std::time::Instant;

use camera::OrbitCamera;
use eframe::egui;
use eframe::wgpu;
use mesh::MeshData;
use renderer::SceneRenderer;

/// Frames rendered before measuring, so shader compilation and buffer
/// migration do not pollute the first samples.
const WARMUP_FRAMES: usize = 20;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let segments = flag(&args, "--segments").unwrap_or(1024) as u32;
    let rings = flag(&args, "--rings").unwrap_or(512) as u32;

    if args.iter().any(|argument| argument == "--headless") {
        let frames = flag(&args, "--frames").unwrap_or(120) as usize;
        let width = flag(&args, "--width").unwrap_or(1600) as u32;
        let height = flag(&args, "--height").unwrap_or(900) as u32;
        run_headless(segments, rings, width, height, frames);
    } else {
        run_window(segments, rings);
    }
}

fn flag(args: &[String], name: &str) -> Option<u64> {
    let position = args.iter().position(|argument| argument == name)?;
    args.get(position + 1)?.parse().ok()
}

fn wait_for_gpu(device: &wgpu::Device) {
    let _ = device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: None,
    });
}

/// Renders offscreen for `frames` frames and prints a timing distribution.
///
/// Every frame is synchronised with `poll(Wait)`, so the measured time includes
/// GPU execution. That is deliberately the pessimistic, honest number: a
/// submit-only measurement would flatter the result.
fn run_headless(segments: u32, rings: u32, width: u32, height: u32, frames: usize) {
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .expect("no suitable GPU adapter found");

    let info = adapter.get_info();
    println!(
        "adapter     : {} ({:?} backend, {:?})",
        info.name, info.backend, info.device_type
    );

    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("spike device"),
        ..Default::default()
    }))
    .expect("could not create a GPU device");

    let build_started = Instant::now();
    let mesh = MeshData::uv_sphere(segments, rings, 1.0);
    let mut scene = SceneRenderer::new(&device, &mesh);
    println!(
        "geometry    : {} triangles, {} vertices (generated in {:.1} ms)",
        mesh.triangle_count(),
        mesh.vertex_count(),
        build_started.elapsed().as_secs_f64() * 1000.0
    );
    println!(
        "viewport    : {width} x {height}, {frames} frames after {WARMUP_FRAMES} warmup frames"
    );

    for _ in 0..WARMUP_FRAMES {
        scene.render(&device, &queue, width, height, &OrbitCamera::default());
    }
    wait_for_gpu(&device);

    let mut samples_ms = Vec::with_capacity(frames);
    for frame in 0..frames {
        let camera = OrbitCamera {
            yaw: 0.6 + frame as f32 * 0.01,
            ..Default::default()
        };
        let started = Instant::now();
        scene.render(&device, &queue, width, height, &camera);
        wait_for_gpu(&device);
        samples_ms.push(started.elapsed().as_secs_f64() * 1000.0);
    }

    report(&mut samples_ms, mesh.triangle_count(), width, height);
}

fn report(samples_ms: &mut [f64], triangles: usize, width: u32, height: u32) {
    if samples_ms.is_empty() {
        println!("no frames measured");
        return;
    }
    samples_ms.sort_by(|a, b| a.partial_cmp(b).expect("timings are finite"));

    let count = samples_ms.len();
    let mean = samples_ms.iter().sum::<f64>() / count as f64;
    let median = samples_ms[count / 2];
    let p95 = samples_ms[((count as f64 * 0.95) as usize).min(count - 1)];
    let max = samples_ms[count - 1];
    let fps_from_median = 1000.0 / median;

    println!("\n--- frame timings (ms, includes GPU sync) ---");
    println!("mean        : {mean:8.3}");
    println!("median      : {median:8.3}   -> {fps_from_median:7.1} fps");
    println!("p95         : {p95:8.3}");
    println!("max         : {max:8.3}");
    println!(
        "throughput  : {:7.1} M triangles/s at median frame time",
        triangles as f64 / (median / 1000.0) / 1e6
    );
    println!(
        "fill load   : {width} x {height} px = {:.2} MPx",
        (width as f64 * height as f64) / 1e6
    );

    let verdict = if fps_from_median >= 60.0 {
        "PASS: the 60 fps floor holds at this load"
    } else if fps_from_median >= 30.0 {
        "MARGINAL: usable, but 60 fps needs LOD or culling"
    } else {
        "FAIL: this composition is not viable at this load"
    };
    println!("\n{verdict} ({triangles} triangles)");
}

fn run_window(segments: u32, rings: u32) {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_title("Solid Builder - viewport spike"),
        ..Default::default()
    };

    eframe::run_native(
        "spike-viewport",
        options,
        Box::new(move |creation_context| {
            Ok(Box::new(SpikeApp::new(creation_context, segments, rings)))
        }),
    )
    .expect("could not start the eframe window");
}

struct SpikeApp {
    mesh: MeshData,
    scene: Option<SceneRenderer>,
    texture_id: Option<egui::TextureId>,
    camera: OrbitCamera,
    last_draw_ms: f64,
}

impl SpikeApp {
    fn new(creation_context: &eframe::CreationContext<'_>, segments: u32, rings: u32) -> Self {
        assert!(
            creation_context.wgpu_render_state.is_some(),
            "the spike requires the wgpu backend"
        );
        Self {
            mesh: MeshData::uv_sphere(segments, rings, 1.0),
            scene: None,
            texture_id: None,
            camera: OrbitCamera::default(),
            last_draw_ms: 0.0,
        }
    }
}

impl eframe::App for SpikeApp {
    // eframe 0.37 hands over a root `Ui` instead of an `&Context`, and
    // `SidePanel` was replaced by the unified `Panel` type. The spike keeps its
    // layout to plain `Ui` primitives so it stays independent of that churn.
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let Some(render_state) = frame.wgpu_render_state() else {
            return;
        };
        let device = render_state.device.clone();
        let queue = render_state.queue.clone();
        let context = ui.ctx().clone();

        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(210.0);
                ui.heading("Viewport spike");
                ui.label(format!(
                    "{} triangles\n{} vertices",
                    self.mesh.triangle_count(),
                    self.mesh.vertex_count()
                ));
                ui.separator();
                ui.label(format!("draw: {:.2} ms", self.last_draw_ms));
                ui.label(format!(
                    "frame: {:.2} ms ({:.0} fps)",
                    context.input(|input| input.stable_dt) * 1000.0,
                    context.input(|input| input.stable_dt).recip()
                ));
                ui.separator();
                ui.label("drag: orbit");
                ui.label("scroll: zoom");
            });

            ui.separator();

            let available = ui.available_size();
            let pixels_per_point = context.pixels_per_point();
            let width = ((available.x * pixels_per_point) as u32).max(1);
            let height = ((available.y * pixels_per_point) as u32).max(1);

            let (rect, response) = ui.allocate_exact_size(available, egui::Sense::click_and_drag());

            if response.dragged() {
                let delta = response.drag_delta();
                self.camera.orbit(delta.x, delta.y);
            }
            if response.hovered() {
                let scroll = context.input(|input| input.smooth_scroll_delta.y);
                if scroll != 0.0 {
                    self.camera.zoom(scroll);
                }
            }

            let mesh = &self.mesh;
            let scene = self
                .scene
                .get_or_insert_with(|| SceneRenderer::new(&device, mesh));

            let started = Instant::now();
            scene.render(&device, &queue, width, height, &self.camera);
            self.last_draw_ms = started.elapsed().as_secs_f64() * 1000.0;

            // Hand the offscreen image to egui as a native texture. This is the
            // seam the real gb-view will use.
            if let Some(view) = scene.color_view() {
                let mut egui_renderer = render_state.renderer.write();
                match self.texture_id {
                    None => {
                        self.texture_id = Some(egui_renderer.register_native_texture(
                            &device,
                            view,
                            wgpu::FilterMode::Linear,
                        ));
                    }
                    Some(id) => {
                        egui_renderer.update_egui_texture_from_wgpu_texture(
                            &device,
                            view,
                            wgpu::FilterMode::Linear,
                            id,
                        );
                    }
                }
            }

            if let Some(id) = self.texture_id {
                ui.painter().image(
                    id,
                    rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    egui::Color32::WHITE,
                );
            }

            // Keep animating so the measured frame rate is meaningful.
            context.request_repaint();
        });
    }
}
