//! Export the two displayed channels. A preview keeps its original PNG for saving.
use super::*;
use work::figure::{Decision, Engine, Job as GraphJob, Output as GraphOutput, Task, Trace};

#[cfg(test)]
mod tests;

pub(super) struct GraphExport {
    trace: Arc<Trace>,
    job: Option<GraphJob>,
    preview: Option<(Engine, Arc<Vec<u8>>, TextureHandle)>,
    status: String,
    failure: bool,
}

impl Workbench {
    pub(crate) fn graph_export_hint(&self) -> Result<&'static str, &'static str> {
        if self.busy()
            || self.requested_run.is_some()
            || self.exit != Exit::Open
            || self.graph_export.is_some()
        {
            Err("진행 중인 작업을 마친 뒤 내보내세요.")
        } else if !self.calculated()
            || self.input_issue().is_some()
            || !self.run.matches_setup(&self.setup)
        {
            Err("현재 조건으로 미리 계산하거나 시험을 실행하세요.")
        } else {
            Ok("두 신호를 PNG, Excel 또는 MATLAB 그래프로 내보냅니다.")
        }
    }

    pub(crate) fn open_graph_export(&mut self) {
        if self.graph_export_hint().is_err() {
            return;
        }
        self.playing = false;
        self.graph_export = Some(GraphExport {
            trace: Arc::new(Trace::new(&self.run, self.graph_signals())),
            job: None,
            preview: None,
            status: String::new(),
            failure: false,
        });
    }

    pub(super) fn stop_graph_export(&self) -> bool {
        if let Some(job) = self.graph_export.as_ref().and_then(|g| g.job.as_ref()) {
            job.stop();
            return true;
        }
        false
    }

    pub(super) fn poll_graph_export(&mut self, ctx: &Context) {
        let Some(export) = &mut self.graph_export else {
            return;
        };
        let Some(job) = &export.job else { return };
        let Some(result) = job.poll() else {
            ctx.request_repaint_after(Duration::from_millis(150));
            return;
        };
        export.job = None;
        match result {
            Ok(GraphOutput::Preview(engine, bytes, image)) => {
                export.preview = Some((
                    engine,
                    bytes,
                    ctx.load_texture("graph", image, TextureOptions::LINEAR),
                ));
                export.status.clear();
            }
            Ok(GraphOutput::Saved(path)) => {
                export.status = format!("그래프 저장 완료  {}", path.display());
                let message = export.status.clone();
                self.note(message);
            }
            Err(error) => {
                export.failure = true;
                export.status = error;
            }
        }
    }

    pub(super) fn graph_export_window(&mut self, ctx: &Context) {
        if self.exit == Exit::Asking {
            return;
        }
        let Some(export) = &mut self.graph_export else {
            return;
        };
        let frame = Frame::new()
            .fill(PANEL)
            .corner_radius(12)
            .stroke(Stroke::new(1_f32, BORDER))
            .inner_margin(20);
        let modal = Modal::new(Id::new("graph export"))
            .frame(frame)
            .show(ctx, |ui| export.draw(ui, ctx));
        if (modal.inner || modal.should_close()) && !self.stop_graph_export() {
            self.graph_export = None;
        }
    }
}

impl GraphExport {
    fn start(&mut self, ctx: &Context, task: Task) {
        self.failure = false;
        self.status.clear();
        if matches!(task, Task::Preview(_)) {
            self.preview = None;
        }
        match GraphJob::start(ctx, Arc::clone(&self.trace), task) {
            Ok(job) => self.job = Some(job),
            Err(error) => {
                self.failure = true;
                self.status = error;
            }
        }
    }

    fn draw(&mut self, ui: &mut Ui, ctx: &Context) -> bool {
        let screen = ctx.screen_rect().size();
        let width = (screen.x - 84.).min(1000.);
        ui.set_width(width);
        let mut close = false;
        let decision = self.job.as_ref().and_then(GraphJob::decision);
        ui.horizontal(|ui| {
            ui.heading("그래프 내보내기");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close = ui
                    .add_enabled(
                        decision.is_none(),
                        Button::new(if self.job.is_some() {
                            "작업 취소"
                        } else {
                            "닫기"
                        }),
                    )
                    .clicked();
            });
        });
        let trace = &self.trace;
        let source = trace.run_id.as_deref().unwrap_or("미리 계산 · 저장 전");
        ui.add(
            Label::new(format!(
                "{}   /   {source}   /   {}개 시점",
                trace.case_id,
                trace.samples.len()
            ))
            .truncate(),
        );
        let [a, b] = trace.signals.map(|s| s.row());
        ui.label(format!(
            "시간 (s)     {} ({})     {} ({})",
            a.name, a.unit, b.name, b.unit
        ));
        ui.separator();
        ui.add_enabled_ui(self.job.is_none(), |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Matplotlib 미리보기").clicked() {
                    self.start(ctx, Task::Preview(Engine::Matplotlib));
                }
                if ui.button("MATLAB 미리보기").clicked() {
                    self.start(ctx, Task::Preview(Engine::Matlab));
                }
                if ui.button("Excel 저장 (.xlsx)").clicked()
                    && let Some(path) = dialogs::save_as("figure.xlsx", "xlsx")
                {
                    self.start(ctx, Task::Excel(path));
                }
                if ui.button("MATLAB 저장 (.m)").clicked()
                    && let Some(path) = dialogs::save_as("vms_plot.m", "m")
                {
                    self.start(ctx, Task::Script(path));
                }
                if let Some((_, bytes, _)) = &self.preview
                    && ui.button("PNG 저장").clicked()
                    && let Some(path) = dialogs::save_as("figure.png", "png")
                {
                    self.start(ctx, Task::SavePng(path, Arc::clone(bytes)));
                }
            });
        });
        ui.small("Python 3.10 이상이 필요합니다. 미리보기에는 해당 도구가 추가로 필요합니다. 기존 파일은 덮어쓰지 않습니다.");
        if self.job.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(match decision {
                    Some(Decision::Cancel) => {
                        "결과를 폐기하고 작업을 정리합니다. MATLAB 종료까지 최대 3분이 걸립니다."
                    }
                    Some(Decision::Save) => {
                        "새 파일을 저장하고 있습니다. 저장이 끝날 때까지 기다려 주세요."
                    }
                    None => "그래프를 처리하고 있습니다…",
                });
            });
        } else if !self.status.is_empty() {
            ScrollArea::vertical().max_height(70.).show(ui, |ui| {
                ui.colored_label(if self.failure { BAD } else { MINT }, &self.status);
            });
        }
        if let Some((engine, _, texture)) = &self.preview {
            let title = match engine {
                Engine::Matplotlib => "Matplotlib · PNG",
                Engine::Matlab => "MATLAB · PNG",
            };
            ui.label(title);
            let size = texture.size_vec2();
            let scale = (width / size.x)
                .min((screen.y - 320.).max(80.) / size.y)
                .min(1.);
            ui.vertical_centered(|ui| ui.image((texture.id(), size * scale)));
        }
        close
    }
}
