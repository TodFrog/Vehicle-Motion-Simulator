//! The windows above the workbench, except for the pickers and the question at the end.
use super::*;

impl Workbench {
    pub(crate) fn open_garage(&mut self) {
        if !self.busy() {
            self.playing = false;
            self.garage
                .open(&self.draft.params, self.setup.vehicle_label.as_deref());
        }
    }

    pub(super) fn garage_window(&mut self, ctx: &Context) {
        if let Some((params, name)) = self.garage.show(ctx) {
            self.use_vehicle(params, name);
        }
    }

    pub(super) fn error_window(&mut self, ctx: &Context) {
        if let Some(message) = self.error.clone() {
            let mut open = true;
            Window::new("처리할 수 없는 요청")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .default_width(480.)
                .show(ctx, |ui| {
                    ui.label(RichText::new(message).color(BAD));
                    ui.label("이미 저장한 시험 기록은 그대로 유지됩니다.");
                });
            if !open || ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.error = None;
            }
        }
    }

    pub(super) fn help_window(&mut self, ctx: &Context) {
        if self.show_help {
            Window::new("사용 안내").open(&mut self.show_help).collapsible(false).resizable(false)
                .default_width(470.).show(ctx,|ui|{
                    for s in ["① 전체 시나리오에서 궁금한 시험을 검색하세요. 속도와 시간은 유지됩니다.",
                    "② 차량 그림에서 차종과 승차감을 고르세요. 내 차량 보관함은 Ctrl+G로 엽니다.",
                    "③ 시험 조건에서 F5로 계산하고 기록한 뒤 Space로 재생하세요.",
                    "④ 비교 탭에서 기준을 저장하고 조건을 바꾼 뒤 단일 시험을 다시 실행하세요.",
                    "미리 계산을 켜면 조건을 바꿀 때 자동으로 계산합니다. 미리 계산 결과와 비교 기준은 임시입니다.",
                    "여러 조건 비교 화면에서 F5는 배치 실행입니다. 단일 시험은 시험 조건 화면에서 실행하세요.",
                    "세부 설정에서 수치를 클릭하거나 좌우로 끌어 바꿀 수 있습니다.","장면을 끌어 회전하고 마우스 휠로 거리를 바꿉니다.","영상 확대(F11)에서 시야각, 강수와 센서 표시를 바꿉니다. Esc로 돌아옵니다.","주행 환경에서 주변 차량과 센서를 고른 뒤 실험 탭에서 결과를 확인하세요.","차량 컴퓨터는 제어 주기와 지연을 모사합니다. 핸들과 페달은 보정 후 기록을 적용하세요.","그래프나 시간 막대를 끌면 같은 시각으로 이동합니다.",
                    "Space 재생/정지    ← → 한 단계    Home / End 처음과 끝","Ctrl+O 입력 열기    Ctrl+S 입력 저장    F5 현재 화면의 시험 실행","Ctrl+K 설정 찾기    ↑ ↓ 항목 선택    Enter 이동    Esc 닫기",
                    "단일 시험은 CPU f64로 기록합니다. 배치에서는 GPU 후보를 CPU로 재검산합니다.",
                    "합성 차량과 미리 정한 운전 입력을 사용합니다. 실차 정확도는 검증하지 않았습니다."]{ui.label(s);}
                });
        }
    }
}
