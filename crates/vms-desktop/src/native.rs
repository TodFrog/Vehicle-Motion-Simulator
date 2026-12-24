//! The native window: start, frames and end of the application. With `--capture` it saves one
//! picture of its own viewport and closes.
use crate::{
    app::Workbench,
    args::Args,
    ui,
    workspace::paths::{self, Paths},
};
use capture::Capture;
use eframe::egui::{self, ViewportBuilder};
use std::sync::OnceLock;

mod capture;
#[cfg(feature = "frame-timing")]
mod frame_timing;
#[cfg(test)]
mod tests;

/// Keeps the wgpu instance of the window until the process ends, for the reason given in
/// `adapter.rs` of `vms-gpu`: without a GPU batch it is the last one, and the NVIDIA driver can crash
/// when that goes away soon after the start.
fn keep_instance(adapter: &wgpu::Adapter) {
    // An adapter holds its instance, but no device and no memory of the graphics card.
    static ADAPTER: OnceLock<wgpu::Adapter> = OnceLock::new();
    ADAPTER.get_or_init(|| adapter.clone());
}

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
            if let Some(state) = &cc.wgpu_render_state {
                keep_instance(&state.adapter);
            }
            ui::theme::install(&cc.egui_ctx, &paths::font_folder());
            let paths = Paths::new(paths::user_folder(), &args);
            let workbench = Workbench::new(cc, &args, paths)?;
            Ok(Box::new(Native {
                workbench,
                #[cfg(feature = "frame-timing")]
                timing: args
                    .timings
                    .as_ref()
                    .map(|p| frame_timing::Timing::new(p, args.wait_for_gpu)),
                capture: Capture::new(&args),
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
    capture: Option<Capture>,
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
        if self.capture.is_some() {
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
        if let Some(capture) = &mut self.capture
            && let Some(result) = capture.poll(ctx, &mut self.workbench)
        {
            self.finish(ctx, result);
        }
    }
}
