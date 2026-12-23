//! The native window: start, frames and end of the application. With `--capture` it saves one
//! picture of its own viewport and closes.
use crate::{
    app::Workbench,
    args::Args,
    results, ui,
    workspace::paths::{self, Paths},
};
use eframe::egui::{self, ColorImage, ViewportBuilder};
use std::time::{Duration, Instant};

#[cfg(feature = "frame-timing")]
mod frame_timing;

pub fn run(args: Args) -> Result<(), String> {
    let mut viewport = ViewportBuilder::default()
        .with_icon(ui::icons::app_icon())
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
            ui::theme::install(&cc.egui_ctx);
            let paths = Paths::new(paths::user_folder(), &args);
            let workbench = Workbench::new(cc, &args, paths)?;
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
                        self.workbench.tab = results::Tab::Signals;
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
