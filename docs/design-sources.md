# 0.5.0에서 사용한 오픈 소스와 자체 구현

0.5에서는 Windows의 장치 조회 API를 읽기 전용으로 감싼 Rust 코드와 차량 실험용 모듈을 추가했다. 노면 효과와 센서 표시에는 기존 렌더러를 사용한다. [외부 시뮬레이터 연결](external-simulation.md)은 사용자가 따로 설치한 도구의 Python 모듈을 선택적으로 호출한다. SUMO와 CARLA 실행 파일이나 차량 자산, 상용 도구의 제품 코드는 배포하지 않는다.

2026년 12월 23일 기준으로 이번 변경에 직접 포함한 코드와 설계에 참고한 자료를 구분했다. 자체 작성한 코드는 [프로젝트 MIT 라이선스](../LICENSE)를 따른다.

## 앱에 포함한 구성 요소

- Rust의 eframe, egui를 이용해 설정 화면과 차종 선택을 구성하고, wgpu로 3D 장면과 조건별 병렬 물리 계산을 실행한다. 2D 차량 그림과 3D 차체는 차종별 합성 치수에서 직접 생성한다. 외부 차량 모델, 사진, 상표와 제조사 제원표를 묶음에 넣지 않았다.
- 기존 serde, serde_json, clap, rayon 등으로 시나리오 저장, 명령줄과 CPU 배치를 처리한다. 차량 선택과 파형 추가에 새 외부 크레이트를 도입하지 않았다. 각 크레이트의 버전과 라이선스는 배포본의 `notices/dependencies.txt`와 해당 폴더의 원문에서 확인한다. Rust 런타임 고지는 `notices/rust/`에 둔다.
- 개인이 보유한 타이어 및 댐퍼 측정값과 상용 제품 매뉴얼은 별도 자료다. 계수 보정은 사용자 컴퓨터에서 실행한다. 저장하거나 공유할 때는 데이터 및 파생 결과의 사용 조건도 확인한다.

## 설계에 참고한 공개 프로젝트

| 참고한 부분 | 공개 자료와 원 라이선스 | VMS에서 구현한 범위 |
|---|---|---|
| 차종과 현가 형식 | Project Chrono의 [차량 예제](https://api.projectchrono.org/vehicle_models.html), [현가 모델 분류](https://api.projectchrono.org/8.0.0/wheeled_suspension.html), [BSD 3-Clause](https://projectchrono.org/license-chrono.txt) | [카탈로그](../crates/vms-vehicle/CATALOG.md)에서 차량별 질량과 휠 기준 강성, 댐퍼, 안티롤바를 결정한다. 각 링크의 기하와 부싱을 풀지 않는다. |
| 동력원과 차량 입력 분리 | FASTSim의 [동력계별 입력](https://natlabrockies.github.io/fastsim/vehicle/), [Apache 2.0](https://raw.githubusercontent.com/NatLabRockies/fastsim/fastsim-3/LICENSE) | 엔진과 모터가 낼 수 있는 구동 토크와 출력을 바퀴 속도에 따라 제한한다. 연비, 배터리 충전량과 변속 제어를 계산하지 않는다. |
| 반복할 수 있는 주행 시험의 구성 | CARLA ScenarioRunner 0.9.16의 [끼어들기 시나리오](https://github.com/carla-simulator/scenario_runner/blob/v0.9.16/srunner/scenarios/cut_in.py), [MIT](https://github.com/carla-simulator/scenario_runner/blob/v0.9.16/LICENSE) | [주행 시험 50종](scenarios.md)은 차량 한 대의 노면과 [조향, 구동, 제동 파형](../crates/vms-vehicle/WAVES.md)을 직접 생성한다. 주변 차량의 행동과 충돌은 이 범위에 포함하지 않는다. |

위 세 프로젝트의 소스, 데이터 파일과 차량 메시를 가져와 배포하지 않는다. 무거운 외부 실행 환경을 추가하지 않도록 공통 Rust 입력과 물리 계산식을 사용했다. 공개 프로젝트의 라이선스는 개별 데이터와 제삼자 자산의 사용 허락까지 보장하지 않는다. 각 제품의 호환성 및 파일 교환 범위는 [연동 문서](interop.md)에 구분했다.
