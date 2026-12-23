//! Native-only release diagnostic. Inject pointer events in the application's
//! own non-active capture window, without moving the Windows system cursor.
use crate::Workbench;
use eframe::egui::{Context, Event, Modifiers, PointerButton, RawInput, pos2};
use std::{
    fs::File,
    path::{Path, PathBuf},
    time::Instant,
};

const WARM: usize = 18;
const CYCLE: usize = 12;
const END: usize = WARM + 20 * CYCLE + 5;

#[derive(serde::Serialize)]
struct Sample {
    frame: usize,
    action: &'static str,
    expanded: bool,
    ui_ms: f64,
    next_update_ms: f64,
    next_gpu_wait_ms: f64,
    eframe_cpu_ms: Option<f32>,
}
pub struct Timing {
    output: PathBuf,
    fence: bool,
    n: usize,
    prior: Instant,
    samples: Vec<Sample>,
}

impl Timing {
    pub fn new(output: &Path, fence: bool) -> Self {
        Self {
            output: output.into(),
            fence,
            n: 0,
            prior: Instant::now(),
            samples: Vec::with_capacity(END),
        }
    }

    pub fn input(&self, ctx: &Context, raw: &mut RawInput) {
        if self.n < WARM || self.n >= END {
            return;
        }
        let phase = (self.n - WARM) % CYCLE;
        let pos = pos2(ctx.screen_rect().right() - 89., 82.);
        raw.events.push(Event::PointerMoved(pos));
        if matches!(phase, 0 | 1 | 6 | 7) {
            raw.events.push(Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: phase == 0 || phase == 6,
                modifiers: Modifiers::NONE,
            });
        }
    }

    pub fn measure(
        &mut self,
        ctx: &Context,
        frame: &eframe::Frame,
        work: &mut Workbench,
    ) -> Result<bool, String> {
        let now = Instant::now();
        if ctx.output(|o| o.num_completed_passes > 0)
            && let Some(current) = self.samples.last_mut()
        {
            // A layout correction is part of the same displayed frame.
            work.show(ctx);
            current.ui_ms += now.elapsed().as_secs_f64() * 1e3;
            return Ok(false);
        }
        let renderer = frame.wgpu_render_state().ok_or("Native wgpu required")?;
        if let Some(previous) = self.samples.last_mut() {
            previous.next_update_ms = (now - self.prior).as_secs_f64() * 1e3;
            previous.eframe_cpu_ms = frame.info().cpu_usage.map(|s| s * 1000.);
            if self.fence {
                let start = Instant::now();
                renderer.device.poll(wgpu::Maintain::Wait);
                previous.next_gpu_wait_ms = start.elapsed().as_secs_f64() * 1e3;
            }
        }
        if self.n >= END {
            let file = File::create_new(&self.output).map_err(|e| e.to_string())?;
            serde_json::to_writer_pretty(
                file,
                &serde_json::json!({
                    "adapter":renderer.adapter.get_info().name,
                    "fence":self.fence,"case":work.draft.case_id,
                    "section":format!("{:?}",work.section),"frames":self.samples,
                    "warmup_frames": WARM, "frames_per_cycle": CYCLE,
                }),
            )
            .map_err(|e| e.to_string())?;
            return Ok(true);
        }
        self.prior = now;
        let start = Instant::now();
        work.show(ctx);
        let ui_ms = start.elapsed().as_secs_f64() * 1e3;
        if work.busy() || work.error.is_some() {
            return Err(format!(
                "Unexpected simulation or error at frame {}",
                self.n
            ));
        }
        let expanded = match work.section as usize {
            i @ 0..=3 => work.studio.detail[i],
            7 => false,
            i => work.rig.details[i - 4],
        };
        let action = if self.n < WARM {
            "warmup"
        } else {
            let phase = (self.n - WARM) % CYCLE;
            if expanded != (1..7).contains(&phase) {
                return Err(format!(
                    "The details button did not toggle at frame {}",
                    self.n
                ));
            }
            match phase {
                1 => "open",
                2 => "after_open",
                7 => "close",
                8 => "after_close",
                0 | 6 => "press",
                _ if expanded => "details",
                _ => "simple",
            }
        };
        self.samples.push(Sample {
            frame: self.n,
            action,
            expanded,
            ui_ms,
            next_update_ms: 0.,
            next_gpu_wait_ms: 0.,
            eframe_cpu_ms: None,
        });
        self.n += 1;
        Ok(false)
    }
}
