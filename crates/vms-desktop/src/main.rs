//! Native Windows workbench. All motion and data come from the same local
//! runner used by the CLI. Capture mode uses the application's own viewport.
#![forbid(unsafe_code)]
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod charts;
mod cockpit;
mod compare;
mod controls;
mod exit;
#[cfg(test)]
mod form_perf;
#[cfg(feature = "frame-timing")]
mod frame_timing;
mod garage;
#[cfg(test)]
mod interaction;
mod lab_panel;
mod lab_results;
mod map_editor;
mod movie;
mod preparation;
mod scene;
mod studio;
#[cfg(test)]
mod testkit;
mod theme;
mod vehicle_art;
mod wheel;
mod work;
use app::Workbench;
use clap::Parser;
use eframe::egui::{self, ColorImage, ViewportBuilder};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Parser, Debug)]
#[command(name = "VMS-Desktop", version)]
struct Args {
    /// Full-car case JSON to preview on startup.
    #[arg(conflicts_with = "run_id")]
    case: Option<PathBuf>,
    /// Named alternative to the positional case path.
    #[arg(long = "case", conflicts_with_all = ["case", "run_id"])]
    case_path: Option<PathBuf>,
    /// Replay an integrity-checked CLI run.
    #[arg(long)]
    run_id: Option<String>,
    /// Start a built-in test by id. Explicit launches never use the private workspace.
    #[arg(long, conflicts_with_all = ["case", "case_path", "run_id"])]
    scenario: Option<String>,
    /// Use a synthetic vehicle from the shared catalog.
    #[arg(long, conflicts_with_all = ["case", "case_path", "run_id"])]
    vehicle: Option<String>,
    /// Ignore saved settings without deleting them.
    #[arg(long)]
    fresh: bool,
    /// Opt in to calculating an unsaved preview whenever the inputs change.
    #[arg(long, conflicts_with = "staged")]
    preview: bool,
    /// Capture or open the initial pose without calculating a trace.
    #[arg(long, conflicts_with_all = ["exercise", "run_id"])]
    staged: bool,
    /// Open the vehicle or scenario selector, or the detailed settings.
    #[arg(long, value_parser=["vehicles","scenarios","details","vehicle","controls","solver","tire","world","computer","wheel","garage","aero","sensors","map","map-editor","sensor-editor"])]
    panel: Option<String>,
    #[arg(long, default_value = "runs")]
    runs_dir: PathBuf,
    /// Open at this simulation time in seconds.
    #[arg(long, default_value_t = 0.48)]
    time: f64,
    /// Save a PNG from this native viewport only and exit.
    #[arg(long)]
    capture: Option<PathBuf>,
    #[arg(long, default_value_t = 1500)]
    width: u32,
    #[arg(long, default_value_t = 900)]
    height: u32,
    #[arg(long,default_value="auto",value_parser=["auto","signals","wheels","compare","batch","log","lab","map"])]
    tab: String,
    /// Camera for 3D replay, or wheel heights for two-track profiles.
    #[arg(long,default_value="auto",value_parser=["auto","orbit","side","top","chase","road"])]
    view: String,
    /// Open a larger native playback view.
    #[arg(long)]
    movie: bool,
    /// Exercise a real UI job before capturing the finished view.
    #[arg(long,requires="capture",value_parser=["run","cpu","gpu","compare"])]
    exercise: Option<String>,
    /// Profile the actual details button in an isolated capture window.
    #[cfg(feature = "frame-timing")]
    #[arg(long, requires="capture", conflicts_with_all=["movie", "exercise"])]
    timings: Option<PathBuf>,
    /// Bound GPU completion at the start of the following frame.
    #[cfg(feature = "frame-timing")]
    #[arg(long, requires = "timings")]
    wait_for_gpu: bool,
    /// Stands for the user's folder in tests.
    #[cfg(test)]
    #[arg(skip)]
    data: Option<PathBuf>,
}

impl Args {
    /// Folder of the settings, the garage and the wheel files. Tests never get the real one.
    fn user_folder(&self) -> Option<PathBuf> {
        #[cfg(test)]
        return self.data.clone();
        #[cfg(not(test))]
        std::env::var_os("LOCALAPPDATA").map(|v| PathBuf::from(v).join("VehicleMotionSim"))
    }
}

fn main() {
    let args = Args::parse();
    if let Err(error) = native(args) {
        eprintln!("{error}");
        #[cfg(windows)]
        if !std::env::args_os().any(|s| s == "--capture") {
            rfd::MessageDialog::new()
                .set_title("Vehicle Motion Simulator")
                .set_description(&error)
                .set_level(rfd::MessageLevel::Error)
                .show();
        }
        std::process::exit(1);
    }
}

fn native(args: Args) -> Result<(), String> {
    let mut viewport = ViewportBuilder::default()
        .with_icon(theme::app_icon())
        .with_inner_size([
            args.width.clamp(1060, 3840) as f32,
            args.height.clamp(680, 2160) as f32,
        ])
        .with_min_inner_size([1060., 680.]);
    let capture = args.capture.clone();
    if let Some(p) = &capture {
        if p.exists() {
            return Err(format!("Capture file already exists: {}", p.display()));
        }
        viewport = viewport
            .with_active(false)
            .with_taskbar(false)
            .with_decorations(false);
    }
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        vsync: true,
        centered: true,
        ..Default::default()
    };
    let outcome = std::sync::Arc::new(std::sync::Mutex::new(None));
    let result = outcome.clone();
    eframe::run_native(
        "Vehicle Motion Simulator",
        options,
        Box::new(move |cc| {
            theme::install(&cc.egui_ctx);
            let workbench = Workbench::new(cc, &args)?;
            Ok(Box::new(Native {
                workbench,
                #[cfg(feature = "frame-timing")]
                timing: args
                    .timings
                    .as_ref()
                    .map(|p| frame_timing::Timing::new(p, args.wait_for_gpu)),
                options: args,
                start: Instant::now(),
                ready: 0,
                requested: false,
                outcome: result,
            }))
        }),
    )
    .map_err(|e| e.to_string())?;
    if let Some(p) = capture {
        return outcome
            .lock()
            .unwrap()
            .take()
            .unwrap_or_else(|| Err(format!("No native frame captured at {}", p.display())));
    }
    Ok(())
}

struct Native {
    #[cfg(feature = "frame-timing")]
    timing: Option<frame_timing::Timing>,
    workbench: Workbench,
    options: Args,
    start: Instant,
    ready: usize,
    requested: bool,
    outcome: std::sync::Arc<std::sync::Mutex<Option<Result<(), String>>>>,
}
impl Native {
    fn finish(&self, ctx: &egui::Context, result: Result<(), String>) {
        *self.outcome.lock().unwrap() = Some(result);
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}
impl eframe::App for Native {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        if self.options.capture.is_some() {
            // A scripted capture should not depend on desktop cursor position.
            // Keep the actual screenshot event and injected timing inputs.
            raw.events.retain(|event| {
                !matches!(
                    event,
                    egui::Event::PointerMoved(_) | egui::Event::PointerButton { .. }
                )
            });
            raw.events.push(egui::Event::PointerGone);
        }
        #[cfg(feature = "frame-timing")]
        if let Some(timing) = &self.timing {
            timing.input(_ctx, raw);
        }
    }

    fn on_exit(&mut self) {
        self.workbench.finalize_wheel();
        self.workbench.save_preferences();
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(feature = "frame-timing")]
        if let Some(timing) = &mut self.timing {
            match timing.measure(ctx, _frame, &mut self.workbench) {
                Ok(true) => {
                    self.timing = None;
                    ctx.request_repaint();
                }
                Ok(false) => ctx.request_repaint(),
                Err(e) => self.finish(ctx, Err(e)),
            }
            return;
        }
        self.workbench.show(ctx);
        if let Some(out) = &self.options.capture {
            if let Some(msg) = self.workbench.error.as_ref() {
                self.finish(ctx, Err(msg.clone()));
                return;
            }
            if self.start.elapsed() > Duration::from_secs(90) {
                self.finish(ctx, Err("Viewport capture timed out".into()));
                return;
            }
            if !self.workbench.busy() && !self.requested {
                if self.ready == 0 && self.options.exercise.as_deref() == Some("run") {
                    // The initial pose has no time range. Apply scripted seek
                    // and tab choice only after the recorded run has arrived.
                    if self.options.time.is_finite() {
                        self.workbench.time =
                            self.options.time.clamp(0., self.workbench.duration());
                    }
                    if self.options.tab == "signals" {
                        self.workbench.tab = app::Tab::Signals;
                    }
                }
                self.ready += 1;
                if self.ready >= 5 {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
                    self.requested = true;
                }
            }
            if self.requested
                && let Some(image) = ctx.input(|i| {
                    i.events.iter().find_map(|e| match e {
                        egui::Event::Screenshot { image, .. } => Some(image.clone()),
                        _ => None,
                    })
                })
            {
                let result = encode_png(out, &image).map_err(|e| e.to_string());
                self.finish(ctx, result);
            }
            ctx.request_repaint_after(Duration::from_millis(25));
        }
    }
}
fn encode_png(
    path: &std::path::Path,
    image: &ColorImage,
) -> Result<(), Box<dyn std::error::Error>> {
    let file = std::fs::File::create_new(path)?;
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(file),
        image.width() as u32,
        image.height() as u32,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    let rgba: Vec<u8> = image
        .pixels
        .iter()
        .flat_map(|x| x.to_srgba_unmultiplied())
        .collect();
    writer.write_image_data(&rgba)?;
    writer.finish()?;
    Ok(())
}
