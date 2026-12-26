//! The selected channels of one run, shared by the popup and its background jobs.
use crate::results::signals::Signal;
use eframe::egui::{ColorImage, Context};
use std::{
    path::PathBuf,
    sync::{Arc, OnceLock, mpsc},
};
use vms_runner::full::Sample;

mod render;
#[cfg(test)]
mod tests;

pub(crate) struct Trace {
    pub case_id: String,
    pub run_id: Option<String>,
    pub samples: Arc<Vec<Sample>>,
    pub signals: [Signal; 2],
}

impl Trace {
    pub fn new(run: &super::Run, signals: [Signal; 2]) -> Self {
        Self {
            case_id: run.case.case_id.clone(),
            run_id: run.run_id.clone(),
            samples: Arc::clone(&run.samples),
            signals,
        }
    }

    fn json(&self) -> Result<Vec<u8>, String> {
        #[derive(serde::Serialize)]
        struct Channel {
            id: Signal,
            name: &'static str,
            unit: &'static str,
            values: Vec<f64>,
        }
        #[derive(serde::Serialize)]
        struct Input<'a> {
            case_id: &'a str,
            run_id: Option<&'a str>,
            time_s: Vec<f64>,
            signals: [Channel; 2],
        }
        let time_s: Vec<_> = self.samples.iter().map(|s| s.time_s).collect();
        let signals = self.signals.map(|id| {
            let row = id.row();
            Channel {
                id,
                name: row.name,
                unit: row.unit,
                values: self.samples.iter().map(row.at).collect(),
            }
        });
        if time_s.len() < 2
            || time_s.windows(2).any(|w| w[0] >= w[1])
            || time_s
                .iter()
                .chain(signals.iter().flat_map(|s| &s.values))
                .any(|v| !v.is_finite())
        {
            return Err("시간 또는 신호에 유효하지 않은 값이 있습니다.".into());
        }
        serde_json::to_vec(&Input {
            case_id: &self.case_id,
            run_id: self.run_id.as_deref(),
            time_s,
            signals,
        })
        .map_err(|e| e.to_string())
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Engine {
    Matplotlib,
    Matlab,
}

pub(crate) enum Task {
    Preview(Engine),
    Excel(PathBuf),
    Script(PathBuf),
    SavePng(PathBuf, Arc<Vec<u8>>),
}

pub(crate) enum Output {
    Preview(Engine, Arc<Vec<u8>>, ColorImage),
    Saved(PathBuf),
}

/// Cancellation and the final exclusive write compete for the same slot.
/// Once writing begins, the UI waits for the actual result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Decision {
    Cancel,
    Save,
}

type Control = OnceLock<Decision>;

pub(crate) struct Job {
    rx: mpsc::Receiver<Result<Output, String>>,
    cancel: Arc<Control>,
}

impl Job {
    pub fn start(ctx: &Context, trace: Arc<Trace>, task: Task) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(Control::new());
        let stop = Arc::clone(&cancel);
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("vms-figure".into())
            .spawn(move || {
                let _ = tx.send(render::run(&trace, task, &stop));
                ctx.request_repaint();
            })
            .map_err(|e| e.to_string())?;
        Ok(Self { rx, cancel })
    }
    pub fn poll(&self) -> Option<Result<Output, String>> {
        match self.rx.try_recv() {
            Ok(_) if self.decision() == Some(Decision::Cancel) => {
                Some(Err("그래프 작업을 취소했습니다.".into()))
            }
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Some(Err("그래프 작업이 중단되었습니다.".into()))
            }
        }
    }
    pub fn stop(&self) {
        let _ = self.cancel.set(Decision::Cancel);
    }
    pub fn decision(&self) -> Option<Decision> {
        self.cancel.get().copied()
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop();
    }
}
