//! Everything the user opens, saves or copies out of the workbench.
use super::*;
use crate::{map_editor::Action, results::Export, workspace::preferences::EQUIPMENT_PAGES};
use std::path::Path;
use vms_lab::map::{MAX_OSM_BYTES, Map, import_osm};

impl Workbench {
    pub fn open(&mut self, ctx: &Context) {
        if self.busy() || !self.load_files {
            return;
        }
        if let Some(p) = dialogs::open_json() {
            match work::read_input(&p) {
                Ok((c, setup)) => {
                    self.apply_input(ctx, c, None, setup);
                }
                Err(e) => self.fail(e),
            }
        }
    }

    pub fn save(&mut self) {
        if !self.ready_to_run() {
            return;
        }
        if let Some(p) = dialogs::save_as(&format!("{}.vms.json", self.draft.case_id), "json") {
            match work::save_input(&self.draft, &self.setup, &p) {
                Ok(()) => self.note(format!("입력 저장 완료  {}", p.display())),
                Err(e) => self.fail(e),
            }
        }
    }

    pub fn export(&mut self) {
        if self.busy() {
            self.note("계산이 끝나면 결과를 내보낼 수 있습니다.");
            return;
        }
        match self.tab.row().export {
            Some(Export::Batch) => self.export_batch(),
            Some(Export::Signals) | None => self.export_signals(),
        }
    }

    fn export_batch(&mut self) {
        let Some(result) = self.current_search() else {
            self.note("현재 조건의 배치 결과가 없습니다. 실행하거나 이전 조건을 복원하세요.");
            return;
        };
        if let Some(p) = dialogs::save_as("sweep.json", "json") {
            let saved = result
                .grid
                .response(&result.report, None)
                .and_then(|v| runner::write_new(&p, v.to_string().as_bytes()));
            match saved {
                Ok(()) => self.note(format!("배치 결과 저장 완료  {}", p.display())),
                Err(e) => self.fail(e),
            }
        }
    }

    fn export_signals(&mut self) {
        if !self.calculated() {
            self.note("입력이 바뀌었습니다. 새 조건으로 시험을 실행한 뒤 CSV를 내보내세요.");
        } else if let Some(id) = self.run.run_id.as_ref() {
            if let Some(p) = dialogs::save_as(&format!("{}.csv", self.run.case.case_id), "csv") {
                match work::export_signals(&self.root, id, &p) {
                    Ok(_) => self.note(format!("원본 신호 저장 완료  {}", p.display())),
                    Err(e) => self.fail(e),
                }
            }
        } else {
            self.fail("미리 계산한 결과입니다. 시험 실행으로 기록을 만든 뒤 CSV를 내보내세요.");
        }
    }

    pub fn copy_cli(&mut self, ctx: &Context) {
        if !self.ready_to_run() {
            return;
        }
        let command = if self.section == Section::Batch {
            if self.setup.active() {
                self.fail("주행 환경을 사용하는 시험에서는 개별 실행 명령을 복사하세요.");
                return;
            }
            if self.draft.method != Method::Ros2w {
                self.fail("여러 조건을 비교하려면 ‘빠른 계산’으로 변경하세요.");
                return;
            }
            self.config.cli(&self.draft)
        } else if self.setup.is_session() {
            "lab -".into()
        } else {
            "run -".into()
        };
        let exe = std::env::current_exe()
            .ok()
            .and_then(|path| path.parent().map(|d| d.join("vms.exe")))
            .unwrap_or_else(|| PathBuf::from("vms.exe"));
        let shell_quote = |s: &str| format!("'{}'", s.replace(char::from(39), "''"));
        let content = if command == "lab -" {
            let session = vms_lab::session::Session {
                case: self.draft.clone(),
                lab: self.setup.lab.clone(),
                vehicle_label: self.setup.vehicle_label.clone(),
            };
            let data = match session.encode() {
                Ok(data) => data,
                Err(e) => {
                    self.fail(e);
                    return;
                }
            };
            String::from_utf8(data).expect("JSON is UTF-8")
        } else {
            self.draft.to_json().to_string()
        };
        // Preserve non-ASCII labels even in Windows PowerShell 5.1.
        let arg = shell_quote(&content);
        let root = shell_quote(&self.root.to_string_lossy());
        let exe = shell_quote(&exe.to_string_lossy());
        ctx.copy_text(format!(
            "& {{ $OutputEncoding = [Text.UTF8Encoding]::new($false); {arg} | & {exe} {command} --runs-dir {root} --json }}"
        ));
        self.note("현재 설정을 포함한 PowerShell 명령을 복사했습니다.");
    }

    pub(crate) fn map_dialog(&mut self, action: Action) -> Result<(), String> {
        match action {
            Action::Save => {
                if let Some(path) = dialogs::save_as("road.vms-map.json", "json") {
                    let map = self.setup.lab.map.as_ref().ok_or("지도가 없습니다.")?;
                    map.validate()?;
                    let data = serde_json::to_vec(map).map_err(|e| e.to_string())?;
                    runner::write_new(&path, &data).map_err(|e| e.to_string())?;
                    self.note("지도와 장애물을 새 파일에 저장했습니다.");
                }
            }
            Action::Load | Action::Import => {
                let path = if action == Action::Load {
                    dialogs::open_json()
                } else {
                    dialogs::open_osm()
                };
                if let Some(path) = path {
                    self.load_map(&path, action == Action::Import)?;
                }
            }
        }
        Ok(())
    }

    fn load_map(&mut self, path: &Path, osm: bool) -> Result<(), String> {
        let bytes = runner::read_file(
            path,
            if osm {
                MAX_OSM_BYTES as u64
            } else {
                32 * 1024 * 1024
            },
        )
        .map_err(|e| e.to_string())?;
        let map = if osm {
            import_osm(&bytes, self.map_editor.import_origin()?)?
        } else {
            let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
            serde_json::from_slice::<Map>(text).map_err(|e| e.to_string())?
        };
        map.validate()?;
        self.change_lab(|lab| {
            lab.map = Some(map);
            lab.follow_route = None;
        });
        self.map_editor.reset();
        Ok(())
    }

    pub fn save_preferences(&mut self) {
        if !self.choices.has_file()
            || self.selected_preset.is_none()
            || self.choices.named_error.is_some()
            || self.draft.validate().is_err()
        {
            return;
        }
        self.remember_scenario();
        if self.setup.active() && self.setup.lab.validate(&self.draft).is_err() {
            return;
        }
        self.choices.stored_equipment = self
            .equipment
            .snapshot(&self.setup, self.choices.open.get(EQUIPMENT_PAGES));
        if let Some(i) = self.selected_preset
            && let Err(e) = self.choices.save(i, &self.draft, &self.config)
        {
            eprintln!("Could not save workbench preferences: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::App;

    #[test]
    fn a_map_file_may_start_with_a_byte_order_mark() {
        let mut app = App::open(&["vms", "--fresh"]);
        app.finish();
        let file = app.dir.path().join("map.json");
        let text = serde_json::to_string(&Map::sample()).unwrap();
        for mark in ["", "\u{feff}"] {
            std::fs::write(&file, format!("{mark}{text}")).unwrap();
            app.work.load_map(&file, false).unwrap();
            assert_eq!(app.work.setup.lab.map, Some(Map::sample()));
        }
    }
}
