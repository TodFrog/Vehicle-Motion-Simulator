# Vehicle Motion Simulator

**Rust 네이티브 차량 동역학 시뮬레이터** | 0.1.0 | Windows x64

[Windows 실행 방법](docs/pilot.md) / [CarMaker와 CarSim 연동](docs/interop.md) / [검증 기록](docs/validation.md) / [전체 설계](docs/architecture/architecture.md) / [프로젝트 저장소](https://github.com/TodFrog/Vehicle-Motion-Simulator)

차량 한 대의 현가장치를 앱에서 조정하고, 같은 시험 파일로 AI가 수백 가지 조건을 탐색한 뒤, 선택한 조건을 앱에서 다시 확인하는 도구를 목표로 한다. **데스크톱 앱과 명령줄 프로그램이 하나의 Rust 물리 엔진과 실행 기록을 공유한다.**

## 지금 실행할 수 있는 범위

**1/4 차량 CPU 계산과 파일 교환을 구현했다.** 현가질량과 바퀴의 수직 운동을 풀고 원본 시계열을 저장한다. CSV와 ASCII 표의 단위와 기준을 검사하고, 같은 노면으로 다시 계산해 가속도와 하중의 차이를 구할 수 있다. 아래 명령은 저장소 루트에서 사용한다.

```powershell
cargo run --locked --release -p vms-cli -- run examples/quarter/bump.json --json
```

| 원하는 작업 | 먼저 볼 곳 |
|---|---|
| 설정을 바꿔 첫 시험 실행 | [1/4 차량 예시](examples/quarter/bump.json), [지원 명령과 오류 처리](docs/pilot.md) |
| 외부 신호 표 읽기 | [열 매핑 예시](examples/quarter/text.map.json), [매핑 스키마](examples/quarter/mapping.schema.json) |
| OpenDRIVE 노면 전달, 자체 FMU로 공동 시뮬레이션 | [제품별 지원 방향과 제한](docs/interop.md), [독립 실행기로 검증한 범위](docs/validation.md) |
| 전체 제품과 AI 자동화 설계 | [아키텍처](docs/architecture/architecture.md), [확장 CLI 초안](docs/architecture/cli.md) |

아래 데스크톱, 14자유도 차량, 배치 실행과 GPU 물리는 **제품 목표와 시안**이다. 현재 실행 파일은 CPU f64를 지원한다. 상용 제품 자체에서 파일을 열거나 두 솔버를 비교한 결과는 없다.

## 1. 운전자가 보고 연구자가 확인하는 화면

[![데스크톱에서 세단의 양쪽 방지턱 통과 시험을 설정하고 재생하는 예상 화면](docs/architecture/preview/workbench.png)](docs/architecture/preview/workbench.png)

왼쪽에서 차량 구성과 시험을 고르고 오른쪽에서 제원을 편집한다. 가운데 장면에서 선택한 시각에 맞춰 아래의 차체 수직가속도 a_z [m/s²]와 피치각 θ [°]을 읽는다. **CLI 명령 복사**를 누르면 화면에서 저장한 시험을 터미널에서 다시 실행할 수 있게 한다.

시안의 가상 세단은 양쪽 바퀴로 높이 h = 50 mm, 길이 L = 1 m 방지턱에 초기 속도 v₀ = 30 km/h(8.33 m/s)로 접근한다. 계산 간격 Δt = 1 ms, 총시간 T = 2.40 s를 적용하면 적분 횟수 N = T/Δt = 2,400회다. 오른쪽 설정과 [bump.json](docs/architecture/examples/bump.json)은 같은 시험을 가리킨다.

## 2. AI가 터미널만으로 시험하는 방법

예를 들어 “방지턱을 통과할 때 차체 수직가속도의 절댓값이 가장 큰 순간과 그때 바퀴별 수직하중을 알려 줘”라는 요청을 받으면 AI가 아래 순서로 명령을 호출한다. 입력 파일이 있는 폴더에서 실행하는 **제안 문법**이다.

```powershell
vms validate bump.json --json
vms plan bump.json --json
vms run bump.json --json
vms result demo-001 --metric peak_abs --signal body.az_mps2 --at-peak wheel.fz_n --json
```

마지막 명령에는 직전 실행에서 반환한 ID를 쓴다. `demo-001`은 예시다. AI는 정상 결과에서 최대 절댓값 max|a_z|, 시각 t*와 네 바퀴의 수직하중 F_z,i(t*)를 읽는다. 잘못된 길이를 넣으면 오류 경로를 읽고 해당 입력을 수정한다. 계산이 중단되면 완료 결과와 구분한다.

[![터미널 정상 실행과 유효하지 않은 방지턱 길이의 거부 응답](docs/architecture/preview/terminal.png)](docs/architecture/preview/terminal.png)

모델 목록과 입력 형식을 명령으로 조회하고, 표준 출력으로 JSON 한 건 또는 진행 이벤트를 한 줄씩 받는다. 화면 조작, MCP 연결, 전용 AI 계정이 필요 없는 경로다. [CLI 명세](docs/architecture/cli.md)에는 중복 요청, 장시간 실행, 취소, 재개, 오류 코드와 실제 JSON 예제가 있다.

## 3. 기능이 늘어날 때 유지할 구조

[![공통 시험 정의, 계산 코어, CPU와 GPU, 결과 저장과 외부 제어의 관계](docs/architecture/preview/architecture.png)](docs/architecture/preview/architecture.png)

| 설계 결정 | 사용자에게 미치는 영향 |
|---|---|
| 차량 데이터, 물리 모델, 계산 장치, 화면을 분리 | 차종은 프리셋으로, 타이어와 후륜 조향은 교체 가능한 모델로 추가한다. |
| CPU f64로 단일 차량과 제어기 실행 | 화면 주사율과 독립적으로 계산한다. GPU가 없는 컴퓨터에서도 기준 시험을 수행한다. |
| 남는 GPU로 독립적인 물리 시험을 병렬 실행 | 여러 속도와 감쇠계수를 탐색한다. 화면 지연과 제어 부하가 커지면 배치를 줄인다. GPU f32 후보는 CPU f64로 다시 확인한다. |
| 작업마다 확정한 설정, 장치와 원본 신호를 보존 | 사람이 앱에서 연 기록과 AI가 읽은 결과를 같은 실행 ID로 추적한다. |
| MATLAB과 Simulink를 위한 외부 제어 경계 | 파일 기반 반복 시험부터 시작해 C 인터페이스와 FMU 방식의 공동 시뮬레이션으로 확장한다. |

## 4. 다음 개발 단계

다음 목표는 **같은 1/4 차량 입력으로 GPU 배치의 정확도와 처리 시간을 검증하는 것**이다. 이후 7자유도 조종과 구동, 화면에 보인 14자유도 전차량 승차감과 조종 통합, 외부 제어와 실측 대조 순서로 확장한다. GPU 자동 선택은 모델과 장치별로 전송과 대기를 포함해 병렬 CPU보다 빠르고 정확도와 응답성 기준도 충족할 때 허용한다.

[14자유도 입력](docs/architecture/examples/bump.json)과 [응답 초안](docs/architecture/examples/run.schema.json)은 설계 검토 전용이다. 실행 시에는 [현행 요청 형식](examples/quarter/request.schema.json)을 사용한다.

자체 코드의 라이선스는 MIT를 우선 검토한다. 제3자 코드, 차량 데이터, 가중치와 그래픽 자산은 출처와 사용 권한을 따로 관리한다.
