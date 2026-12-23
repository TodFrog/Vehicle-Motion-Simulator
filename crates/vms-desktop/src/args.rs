//! The options of the command line. The values of `--panel`, `--tab` and `--view` come from the
//! tables of the pages, the results and the camera views.
use crate::{app, pages, results};
use clap::{Parser, builder::PossibleValuesParser};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(name = "VMS-Desktop", version)]
pub struct Args {
    /// Full-car case JSON to preview on startup.
    #[arg(conflicts_with = "run_id")]
    pub case: Option<PathBuf>,
    /// Named alternative to the positional case path.
    #[arg(long = "case", conflicts_with_all = ["case", "run_id"])]
    pub case_path: Option<PathBuf>,
    /// Replay an integrity-checked CLI run.
    #[arg(long)]
    pub run_id: Option<String>,
    /// Start a built-in test by id. Explicit launches never use the private workspace.
    #[arg(long, conflicts_with_all = ["case", "case_path", "run_id"])]
    pub scenario: Option<String>,
    /// Use a synthetic vehicle from the shared catalog.
    #[arg(long, conflicts_with_all = ["case", "case_path", "run_id"])]
    pub vehicle: Option<String>,
    /// Ignore saved settings without deleting them.
    #[arg(long)]
    pub fresh: bool,
    /// Opt in to calculating an unsaved preview whenever the inputs change.
    #[arg(long, conflicts_with = "staged")]
    pub preview: bool,
    /// Capture or open the initial pose without calculating a trace.
    #[arg(long, conflicts_with_all = ["exercise", "run_id"])]
    pub staged: bool,
    /// Open the vehicle or scenario selector, or the detailed settings.
    #[arg(long, value_parser = PossibleValuesParser::new(pages::panels()))]
    pub panel: Option<String>,
    #[arg(long, default_value = "runs")]
    pub runs_dir: PathBuf,
    /// Open at this simulation time in seconds.
    #[arg(long, default_value_t = 0.48)]
    pub time: f64,
    /// Save a PNG from this native viewport only and exit.
    #[arg(long)]
    pub capture: Option<PathBuf>,
    #[arg(long, default_value_t = 1500)]
    pub width: u32,
    #[arg(long, default_value_t = 900)]
    pub height: u32,
    #[arg(long,default_value="auto",value_parser=PossibleValuesParser::new(results::tabs()))]
    pub tab: String,
    /// Camera for 3D replay, or wheel heights for two-track profiles.
    #[arg(long,default_value="auto",value_parser=PossibleValuesParser::new(app::views()))]
    pub view: String,
    /// Open a larger native playback view.
    #[arg(long)]
    pub movie: bool,
    /// Exercise a real UI job before capturing the finished view.
    #[arg(long,requires="capture",value_parser=["run","cpu","gpu","compare"])]
    pub exercise: Option<String>,
    /// Profile the actual details button in an isolated capture window.
    #[cfg(feature = "frame-timing")]
    #[arg(long, requires="capture", conflicts_with_all=["movie", "exercise"])]
    pub timings: Option<PathBuf>,
    /// Bound GPU completion at the start of the following frame.
    #[cfg(feature = "frame-timing")]
    #[arg(long, requires = "timings")]
    pub wait_for_gpu: bool,
}
