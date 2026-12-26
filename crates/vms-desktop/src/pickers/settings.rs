//! Finds a settings page, a part of it or a window by name and goes there (Ctrl+K).
//! A new place is a row in `TARGETS`.
use super::Panel;
use crate::{
    app::Workbench,
    pages::Section,
    ui::{form::*, theme::*, widgets::*},
};
use eframe::egui::*;

#[derive(Clone, Copy)]
enum Go {
    /// The page as it is.
    Page,
    /// The page with its details open.
    Details,
    /// A value of `--panel` that opens a part of the page.
    Part(&'static str),
    /// A value of `--panel` that opens the large editor of the page.
    Editor(&'static str),
    /// A value of `--panel` that opens a window. The page behind it stays.
    Window(&'static str),
}

struct Target {
    /// Empty for a page, which has its name in the menu.
    name: &'static str,
    page: Section,
    go: Go,
    /// Other words that find it, separated by commas.
    words: &'static str,
}

const fn to(page: Section, go: Go, name: &'static str, words: &'static str) -> Target {
    Target {
        name,
        page,
        go,
        words,
    }
}

const TARGETS: &[Target] = &[
    to(
        Section::Experiment,
        Go::Page,
        "",
        "진입 속도,시험 시간,노면,도로,방지턱,마찰,접지력,미리보기",
    ),
    to(
        Section::Experiment,
        Go::Details,
        "계산 간격과 난수 시드",
        "스텝,적분,마찰계수,방지턱 높이,방지턱 길이,세부 설정",
    ),
    to(
        Section::Experiment,
        Go::Window("solver"),
        "계산 방법 비교",
        "빠른 계산,정밀 계산,적분,ros2w,rk4,solver",
    ),
    to(
        Section::Experiment,
        Go::Window("scenarios"),
        "전체 시나리오",
        "시험 고르기,시험 목록,scenario",
    ),
    to(
        Section::Vehicle,
        Go::Page,
        "",
        "승차감,동력,구동,서스펜션,전체 질량",
    ),
    to(
        Section::Vehicle,
        Go::Details,
        "차량 세부 제원",
        "질량,무게중심,윤거,축거,휠 반지름,스프링,감쇠,댐퍼,관성,롤,피치,요",
    ),
    to(
        Section::Vehicle,
        Go::Part("tire"),
        "타이어",
        "바퀴,접지 모델,구름 저항,슬립,강성,tire",
    ),
    to(
        Section::Vehicle,
        Go::Part("aero"),
        "공기 저항",
        "공력,항력,cd,전면 면적,공기 밀도,aero",
    ),
    to(
        Section::Vehicle,
        Go::Window("vehicles"),
        "차종 선택",
        "세단,suv,해치백,쿠페,미니밴,픽업,아이오닉,ioniq",
    ),
    to(
        Section::Vehicle,
        Go::Window("garage"),
        "내 차량 보관함",
        "차량 저장,차량 불러오기,garage",
    ),
    to(
        Section::Controls,
        Go::Page,
        "",
        "핸들,가속,제동,브레이크,페달,차로 변경",
    ),
    to(
        Section::Controls,
        Go::Details,
        "조향과 제동 직접 입력",
        "핸들 각도,후륜 조향,토크,가속 시간,제동 시간,좌우 노면 접지력",
    ),
    to(
        Section::Batch,
        Go::Page,
        "",
        "배치,시험 조합,계산 장치,cpu,gpu,batch",
    ),
    to(
        Section::Batch,
        Go::Details,
        "비교 범위와 조건 수",
        "배치,최솟값,최댓값,감쇠 배율,속도 범위",
    ),
    to(
        Section::World,
        Go::Page,
        "",
        "주변 차량,앞차,교통,acc,크루즈,traffic",
    ),
    to(
        Section::World,
        Go::Part("sensors"),
        "센서 세부 설정",
        "레이더,카메라,라이다,초음파,시야각,sensor",
    ),
    to(
        Section::World,
        Go::Editor("sensor-editor"),
        "센서 크게 보고 배치",
        "센서 편집,위치,방향",
    ),
    to(Section::Map, Go::Page, "", "도로,경로,map"),
    to(
        Section::Map,
        Go::Editor("map-editor"),
        "지도 편집",
        "도로 그리기,경로,장애물 배치",
    ),
    to(
        Section::Computer,
        Go::Page,
        "",
        "제어 주기,전달 지연,마감 시간,제어기,ecu",
    ),
    to(
        Section::Wheel,
        Go::Page,
        "",
        "운전 기록,보정,레이싱 휠,csv,wheel",
    ),
];

/// Letters of a search without spaces and case, so that "공기저항" finds "공기 저항".
fn plain(text: &str) -> String {
    text.split_whitespace().collect::<String>().to_lowercase()
}

impl Target {
    fn name(&self) -> &'static str {
        match self.go {
            Go::Page => self.page.row().menu,
            _ => self.name,
        }
    }

    /// `None` if a word of the search is nowhere. A smaller number fits better.
    fn rank(&self, query: &str) -> Option<u8> {
        let row = self.page.row();
        let fields: Vec<_> = [self.name(), row.menu, row.title]
            .into_iter()
            .chain(self.words.split(','))
            .map(plain)
            .collect();
        let whole = plain(query);
        let named = |word: &str| fields.iter().any(|field| field.contains(word));
        if !named(&whole) && !query.split_whitespace().all(|word| named(&plain(word))) {
            return None;
        }
        Some(if fields[0].starts_with(&whole) {
            0
        } else if fields[0].contains(&whole) {
            1
        } else {
            2
        })
    }
}

/// Best first, otherwise in the order of the menu.
fn search(query: &str) -> Vec<&'static Target> {
    let mut found: Vec<_> = TARGETS
        .iter()
        .filter_map(|target| Some((target.rank(query)?, target)))
        .collect();
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, target)| target).collect()
}

/// Lives in the memory of the window. Nothing of it is saved.
#[derive(Clone, Default)]
struct Finder {
    query: String,
    /// Row that Enter opens.
    at: usize,
    /// The search field already got the focus.
    entered: bool,
}

fn state_id() -> Id {
    Id::new("settings-finder")
}
fn field_id() -> Id {
    Id::new("settings-query")
}
fn return_id() -> Id {
    Id::new("settings-return")
}

/// After the finder closed without a choice, the widget that had the focus gets it back.
pub(super) fn return_focus(ctx: &Context) {
    let previous = ctx.data_mut(|d| {
        let id = d.get_temp::<Id>(return_id());
        d.remove::<Id>(return_id());
        id
    });
    if let Some(id) = previous {
        ctx.memory_mut(|m| m.request_focus(id));
    }
}

impl Workbench {
    pub(crate) fn open_finder(&mut self, ctx: &Context) {
        if self.input_taken() || self.error.is_some() {
            return;
        }
        self.choices.panel = Some(Panel::Settings);
        let focused = ctx.memory(|m| m.focused());
        ctx.data_mut(|d| {
            d.insert_temp(state_id(), Finder::default());
            d.remove::<Id>(return_id());
            if let Some(id) = focused {
                d.insert_temp(return_id(), id);
            }
        });
        // A number that is being typed is taken over when its field loses the focus.
        if let Some(id) = focused {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
        ctx.request_repaint();
    }

    /// Why this place cannot be opened now.
    fn blocked(&self, target: &Target) -> Option<&'static str> {
        match target.go {
            Go::Page | Go::Details | Go::Part(_) => None,
            Go::Editor(_) | Go::Window(_) if self.busy() => Some("계산이 끝나면 열 수 있습니다"),
            // The page would not draw its editor, which would still hold back the shortcuts.
            Go::Editor(_) if self.equipment.suspended.is_some() => {
                Some("실험 설정을 다시 켜면 열 수 있습니다")
            }
            Go::Editor(_) if self.draft.step_us == 0 => Some("계산 간격을 먼저 정하세요"),
            Go::Editor(_) | Go::Window(_) => None,
        }
    }

    fn go(&mut self, ctx: &Context, target: &Target) {
        self.choices.panel = None;
        ctx.data_mut(|d| d.remove::<Id>(return_id()));
        ctx.memory_mut(|m| m.surrender_focus(field_id()));
        if !matches!(target.go, Go::Window(_)) {
            self.turn_to(target.page.row());
        }
        match target.go {
            Go::Page => {}
            Go::Details => self.show_details(ctx, target.page),
            Go::Part(name) | Go::Editor(name) | Go::Window(name) => self.open_panel(ctx, name),
        }
        ctx.request_repaint();
    }

    pub(super) fn find_settings(&mut self, ui: &mut Ui, ctx: &Context) {
        let mut state = ctx
            .data_mut(|d| d.get_temp::<Finder>(state_id()))
            .unwrap_or_default();
        // Before the field, which would move its cursor or give up the focus. With the focus on a
        // row the keys are left to egui.
        let typing = ctx.memory(|m| m.has_focus(field_id()));
        let pressed = |key| typing && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let (up, down, enter) = (
            pressed(Key::ArrowUp),
            pressed(Key::ArrowDown),
            pressed(Key::Enter),
        );
        let w = ui.available_width();
        ui.horizontal(|ui| {
            let field = ui.add_sized(
                [w - 70., 33.],
                TextEdit::singleline(&mut state.query)
                    .id(field_id())
                    .hint_text("설정 이름 검색   예) 타이어, 속도, 센서")
                    .margin(vec2(10., 8.)),
            );
            if field.changed() {
                state.at = 0;
            }
            if ui.button("지우기").clicked() {
                state = Finder::default();
            }
            if !state.entered {
                field.request_focus();
                state.entered = true;
            }
        });
        let found = search(&state.query);
        state.at = state.at.min(found.len().saturating_sub(1));
        if !found.is_empty() {
            if down {
                state.at = (state.at + 1) % found.len();
            }
            if up {
                state.at = (state.at + found.len() - 1) % found.len();
            }
        }
        note(
            ui,
            &format!(
                "{}개 항목    ↑ ↓ 선택    Enter 이동    Esc 닫기",
                found.len()
            ),
        );
        let mut next = None;
        let h = (ctx.screen_rect().height() - 255.).clamp(240., 400.);
        let inner = ui.allocate_space(vec2(w, h)).1;
        let mut list = ui.new_child(UiBuilder::new().id_salt("settings-list").max_rect(inner));
        list.set_clip_rect(inner);
        if found.is_empty() {
            label(
                ui.painter(),
                inner.center(),
                Align2::CENTER_CENTER,
                "찾는 설정이 없습니다. 다른 말로 검색하거나 지우기를 누르세요.",
                font(14.),
                SOFT,
            );
        } else {
            ScrollArea::vertical()
                .id_salt(("settings-scroll", &state.query))
                .auto_shrink([false; 2])
                .show(&mut list, |ui| {
                    ui.spacing_mut().item_spacing.y = 3.;
                    for (i, target) in found.iter().enumerate() {
                        let blocked = self.blocked(target);
                        let row = target_row(ui, target, i == state.at, blocked);
                        if row.gained_focus() {
                            state.at = i;
                        }
                        if row.gained_focus() || ((up || down) && i == state.at) {
                            row.scroll_to_me(None);
                        }
                        let chosen = row.clicked() || (enter && i == state.at);
                        if chosen && blocked.is_none() {
                            next = Some(*target);
                        }
                    }
                });
        }
        ctx.data_mut(|d| d.insert_temp(state_id(), state));
        if let Some(target) = next {
            self.go(ctx, target);
        }
    }
}

fn target_row(ui: &mut Ui, target: &Target, current: bool, blocked: Option<&str>) -> Response {
    let name = target.name();
    let r = ui.allocate_space(vec2(ui.available_width() - 8., 36.)).1;
    let response = if blocked.is_none() {
        click(ui, ("target", name), r)
    } else {
        ui.interact(r, ui.id().with(("target", name)), Sense::hover())
    };
    response.widget_info(|| {
        WidgetInfo::selected(
            WidgetType::SelectableLabel,
            blocked.is_none(),
            current,
            name,
        )
    });
    let p = ui.painter_at(r);
    if current || response.hovered() {
        p.rect_filled(r, 5., if current { ACTIVE } else { RAISED });
    }
    if response.has_focus() {
        outline(&p, r, MINT);
    }
    let color = match (blocked, current) {
        (Some(_), _) => DIM,
        (None, true) => MINT,
        (None, false) => WHITE,
    };
    label(
        &p,
        r.left_center() + vec2(14., 0.),
        Align2::LEFT_CENTER,
        name,
        bold(13.5),
        color,
    );
    let place = match target.go {
        Go::Page => "설정 화면",
        Go::Window(_) => "창 열기",
        _ => target.page.row().menu,
    };
    label(
        &p,
        r.right_center() - vec2(14., 0.),
        Align2::RIGHT_CENTER,
        blocked.unwrap_or(place),
        font(12.5),
        DIM,
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        pages::{self, PAGES},
        results::Tab,
        testkit::{App, Part},
    };

    fn names(query: &str) -> Vec<&'static str> {
        search(query).iter().map(|target| target.name()).collect()
    }
    fn small() -> App {
        App::sized(&["vms", "--fresh"], vec2(1060., 680.), Part::Everything)
    }
    fn find(app: &mut App, query: &str) {
        app.press(Key::K, Modifiers::COMMAND);
        assert_eq!(app.work.choices.panel, Some(Panel::Settings));
        app.settle();
        app.frame(vec![Event::Text(query.into())]);
        app.settle();
    }
    fn state(app: &App) -> Finder {
        app.window
            .ctx
            .data(|d| d.get_temp(state_id()))
            .expect("an open finder")
    }

    #[test]
    fn korean_words_find_their_place() {
        assert_eq!(names("").len(), TARGETS.len());
        for (query, first) in [
            ("타이어", "타이어"),
            ("공기저항", "공기 저항"),
            ("  공기  저항 ", "공기 저항"),
            ("항력", "공기 저항"),
            ("무게중심", "차량 세부 제원"),
            ("시드", "계산 간격과 난수 시드"),
            ("ACC", "주행 환경과 센서"),
            ("지도", "지도와 장애물"),
            ("GPU", "여러 조건 비교"),
            ("운전 기록", "핸들과 페달"),
        ] {
            assert_eq!(names(query).first(), Some(&first), "{query}");
        }
        assert!(names("없는 설정").is_empty());
    }

    #[test]
    fn every_target_opens_its_place() {
        for page in PAGES {
            let own = |t: &&Target| t.page == page.id && matches!(t.go, Go::Page);
            assert_eq!(TARGETS.iter().filter(own).count(), 1, "{}", page.menu);
        }
        let mut all = names("");
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), TARGETS.len());
        for target in TARGETS {
            let mut app = App::open(&["vms", "--fresh"]);
            app.work.section = Section::Computer;
            app.work.choices.panel = Some(Panel::Settings);
            let ctx = app.window.ctx.clone();
            app.work.go(&ctx, target);
            let work = &app.work;
            let name = target.name();
            match target.go {
                Go::Page => assert!(!work.input_taken(), "{name}"),
                Go::Details | Go::Part(_) => {
                    assert!(
                        work.choices.open[target.page] && !work.input_taken(),
                        "{name}"
                    );
                }
                Go::Editor(_) => assert!(work.editor_open(), "{name}"),
                Go::Window(_) => {
                    assert!(
                        work.choices.panel.is_some() || work.garage.is_open(),
                        "{name}"
                    );
                    assert_ne!(work.choices.panel, Some(Panel::Settings));
                    assert_eq!(work.section, Section::Computer, "{name}");
                }
            }
            if !matches!(target.go, Go::Window(_)) {
                assert_eq!(work.section, target.page, "{name}");
            }
            if let Go::Part(part) | Go::Editor(part) | Go::Window(part) = target.go {
                assert!(pages::panels().any(|panel| panel == part), "{part}");
            }
            app.settle();
        }
    }

    #[test]
    fn the_keyboard_searches_moves_and_opens() {
        let mut app = small();
        find(&mut app, "타이어");
        app.key(Key::Enter);
        app.settle();
        assert!(app.work.choices.panel.is_none());
        assert_eq!(app.work.section, Section::Vehicle);
        assert!(app.work.choices.open[Section::Vehicle]);
        // Nothing keeps the focus, so that the keys of the playback work again.
        assert_eq!(app.window.focused(), None);

        // The search starts empty again and the choice goes round at both ends.
        app.press(Key::K, Modifiers::COMMAND);
        app.settle();
        assert_eq!((state(&app).query.as_str(), state(&app).at), ("", 0));
        app.key(Key::ArrowUp);
        assert_eq!(state(&app).at, TARGETS.len() - 1);
        app.key(Key::ArrowDown);
        assert_eq!(state(&app).at, 0);
        app.key(Key::ArrowDown);
        assert_eq!(state(&app).at, 1);
        app.key(Key::Escape);
        assert!(app.work.choices.panel.is_none());
        assert_eq!(app.work.section, Section::Vehicle);
    }

    #[test]
    fn a_page_from_the_search_shows_the_same_result_as_the_menu() {
        let mut app = small();
        find(&mut app, "gpu");
        app.key(Key::Enter);
        assert_eq!(
            (app.work.section, app.work.tab),
            (Section::Batch, Tab::Batch)
        );
        find(&mut app, "제어 주기");
        app.key(Key::Enter);
        assert_eq!(
            (app.work.section, app.work.tab),
            (Section::Computer, Tab::Lab)
        );
    }

    #[test]
    fn the_pointer_opens_the_finder_and_a_row() {
        let mut app = small();
        app.click_text("찾기 Ctrl+K");
        app.settle();
        app.frame(vec![Event::Text("항력".into())]);
        app.settle();
        app.click_text("공기 저항");
        assert!(app.work.choices.panel.is_none());
        assert_eq!(app.work.section, Section::Vehicle);
    }

    #[test]
    fn an_empty_result_stays_open_and_can_be_cleared() {
        let mut app = small();
        find(&mut app, "없는 설정");
        assert!(app.sees("찾는 설정이 없습니다. 다른 말로 검색하거나 지우기를 누르세요."));
        for key in [Key::ArrowDown, Key::ArrowUp, Key::Enter] {
            app.key(key);
        }
        assert_eq!(app.work.choices.panel, Some(Panel::Settings));
        assert_eq!(app.work.section, Section::Experiment);
        app.click_text("지우기");
        app.settle();
        assert!(state(&app).query.is_empty());
        // The field has the focus again.
        app.frame(vec![Event::Text("센서".into())]);
        assert_eq!(state(&app).query, "센서");
        app.key(Key::Escape);
        assert!(app.work.choices.panel.is_none());
    }

    #[test]
    fn a_number_being_typed_is_kept_and_gets_the_focus_back() {
        let mut app = App::open(&["vms", "--fresh"]);
        let texts = app.texts();
        let (_, row) = texts.iter().find(|(t, _)| t == "진입 속도").unwrap();
        app.click((1399., row.center().y));
        app.frame(vec![Event::Text("43.5".into())]);
        let field = app.window.focused().expect("the speed is being edited");
        find(&mut app, "센서");
        assert_eq!(app.work.draft.input.speed_kmh, 43.5);
        app.key(Key::Escape);
        app.settle();
        assert_eq!(app.window.focused(), Some(field));
        assert_eq!(app.work.draft.input.speed_kmh, 43.5);
        find(&mut app, "차량 컴퓨터");
        app.key(Key::Enter);
        app.settle();
        assert_eq!(app.work.section, Section::Computer);
        assert_eq!(app.work.draft.input.speed_kmh, 43.5);
    }

    #[test]
    fn other_windows_keep_the_finder_closed() {
        type Prepare = fn(&mut Workbench);
        let cases: [(&str, Prepare); 7] = [
            ("scenarios", |w| w.choices.panel = Some(Panel::Scenarios)),
            ("garage", |w| w.open_garage()),
            ("help", |w| w.show_help = true),
            ("error", |w| w.error = Some("오류".into())),
            ("movie", |w| w.movie.expanded = true),
            ("map editor", |w| {
                w.section = Section::Map;
                w.map_editor.open_editor();
            }),
            ("sensor editor", |w| {
                w.section = Section::World;
                w.equipment.world_editor.open_editor();
            }),
        ];
        for (name, prepare) in cases {
            let mut app = small();
            prepare(&mut app.work);
            app.settle();
            let before = app.work.choices.panel;
            app.press(Key::K, Modifiers::COMMAND);
            assert_eq!(app.work.choices.panel, before, "{name}");
        }
    }

    #[test]
    fn pages_open_during_a_calculation_but_windows_wait() {
        let mut app = small();
        let _job = app.hold_job(false);
        find(&mut app, "차종 선택");
        assert!(app.sees("계산이 끝나면 열 수 있습니다"));
        app.key(Key::Enter);
        assert_eq!(app.work.choices.panel, Some(Panel::Settings));
        app.key(Key::Escape);
        find(&mut app, "제어 주기");
        app.key(Key::Enter);
        assert!(app.work.choices.panel.is_none());
        assert_eq!(app.work.section, Section::Computer);
        assert!(app.work.busy());
    }

    #[test]
    fn the_saved_keys_still_work_after_the_finder() {
        let mut app = small();
        app.press(Key::K, Modifiers::COMMAND);
        app.key(Key::F5);
        assert!(!app.work.busy() && !app.work.has_trace());
        app.key(Key::Escape);
        app.settle();
        app.key(Key::F5);
        app.finish();
        assert!(app.work.calculated());
        app.key(Key::Space);
        assert!(app.work.playing);
    }
}
