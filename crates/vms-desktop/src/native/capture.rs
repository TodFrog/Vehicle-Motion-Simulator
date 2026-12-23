//! One picture of the own viewport for `--capture`, after the calculation and a few quiet frames.
use crate::{app::Workbench, args::Args, results::Tab};
use eframe::egui::{ColorImage, Context, Event, ViewportCommand};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

const PATIENCE: Duration = Duration::from_secs(90);
/// Frames that a finished screen still needs to find out its sizes.
const QUIET_FRAMES: usize = 5;

pub struct Capture {
    path: PathBuf,
    /// The initial pose has no time range. A run that is started for the picture gets the scripted
    /// time, and the result if one is named, only after it has arrived.
    seek: Option<(f64, Option<Tab>)>,
    start: Instant,
    ready: usize,
    requested: bool,
}

impl Capture {
    pub fn new(args: &Args) -> Option<Self> {
        let run = args.exercise.as_deref() == Some("run");
        let tab = (args.tab == "signals").then_some(Tab::Signals);
        Some(Self {
            path: args.capture.clone()?,
            seek: run.then_some((args.time, tab)),
            start: Instant::now(),
            ready: 0,
            requested: false,
        })
    }

    /// After every frame. The application ends with the result.
    pub fn poll(&mut self, ctx: &Context, workbench: &mut Workbench) -> Option<Result<(), String>> {
        if let Some(message) = &workbench.error {
            return Some(Err(message.clone()));
        }
        if self.start.elapsed() > PATIENCE {
            return Some(Err("Viewport capture timed out".into()));
        }
        if !workbench.busy() && !self.requested {
            if let Some((time, tab)) = self.seek.take() {
                if time.is_finite() {
                    workbench.time = time.clamp(0., workbench.duration());
                }
                if let Some(tab) = tab {
                    workbench.tab = tab;
                }
            }
            self.ready += 1;
            if self.ready >= QUIET_FRAMES {
                ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
                self.requested = true;
            }
        }
        ctx.request_repaint_after(Duration::from_millis(25));
        if !self.requested {
            return None;
        }
        let image = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        })?;
        Some(encode_png(&self.path, &image).map_err(|e| e.to_string()))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::App;
    use clap::Parser;
    use eframe::egui::{Color32, ViewportId};
    use std::sync::Arc;

    #[test]
    fn a_run_is_shown_at_the_scripted_time_and_saved_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.png");
        let argv = [
            "vms",
            "--capture",
            path.to_str().unwrap(),
            "--exercise",
            "run",
            "--time",
            "0.25",
            "--tab",
            "signals",
        ];
        let mut app = App::open(&argv);
        let mut capture = Capture::new(&Args::parse_from(argv)).unwrap();
        app.finish();
        app.work.tab = Tab::Wheels;
        let mut asked = 0;
        for _ in 0..QUIET_FRAMES + 3 {
            let out = app.window.frame(vec![], |ctx| {
                app.work.show(ctx);
                assert!(capture.poll(ctx, &mut app.work).is_none());
            });
            asked += out.viewport_output[&ViewportId::ROOT]
                .commands
                .iter()
                .filter(|c| matches!(c, ViewportCommand::Screenshot(_)))
                .count();
        }
        assert_eq!(asked, 1);
        assert_eq!((app.work.time, app.work.tab), (0.25, Tab::Signals));
        assert!(!path.exists());

        let image = Arc::new(ColorImage::new([3, 2], Color32::from_rgb(9, 8, 7)));
        let mut results = Vec::new();
        for _ in 0..2 {
            let arrived = Event::Screenshot {
                viewport_id: ViewportId::ROOT,
                user_data: Default::default(),
                image: Arc::clone(&image),
            };
            app.window.frame(vec![arrived], |ctx| {
                results.extend(capture.poll(ctx, &mut app.work));
            });
        }
        assert!(results[0].is_ok());
        let bytes = std::fs::read(&path).unwrap();
        let mut saved = png::Decoder::new(bytes.as_slice()).read_info().unwrap();
        let mut pixels = vec![0; saved.output_buffer_size()];
        saved.next_frame(&mut pixels).unwrap();
        assert_eq!((saved.info().width, saved.info().height), (3, 2));
        assert_eq!(pixels, [9, 8, 7, 255].repeat(6));
        assert!(results[1].is_err(), "an existing picture was replaced");
    }

    #[test]
    fn an_error_ends_the_application_without_a_picture() {
        let mut app = App::open(&["vms", "--fresh"]);
        let args = Args::parse_from(["vms", "--capture", "never.png"]);
        let mut capture = Capture::new(&args).unwrap();
        app.work.fail("no");
        app.window.frame(vec![], |ctx| {
            assert_eq!(capture.poll(ctx, &mut app.work), Some(Err("no".into())));
        });
        assert!(Capture::new(&Args::parse_from(["vms"])).is_none());
    }
}
