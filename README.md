# Vehicle Motion Simulator

A native Rust workbench for vehicle dynamics and control experiments on **Windows x64**. Change the car, road or control inputs, then compare wheel loads, body motion and trajectory. The desktop app and the command line use the same 14-degree-of-freedom vehicle model and JSON inputs.

[Run an experiment](#run-an-experiment) · [Build from source](#build-from-source) · [Simulation models](#simulation-models) · [MIT license](LICENSE)

[![Vehicle Motion Simulator with the IONIQ 5 example on a road map, its path and the vehicle settings](docs/preview/workbench06.png)](docs/preview/workbench06.png)

## Run an experiment

1. Open `VMS-Desktop.exe` in the extracted Windows kit. The interface is in Korean. Select a scenario in **전체 시나리오** and click the vehicle picture to choose a body style. **Ctrl+G** opens the [garage](docs/garage.md) from the main toolbar. Each of the seven classes holds 24 user vehicles.
2. Set speed, duration and ride comfort under **시험 조건**. Use **Ctrl+K** to find settings such as `tire` or `aero` and press **Enter** to open them. The default setup view shows the starting pose and prescribed inputs. **F5** starts a new calculation from the initial state and saves the result. With automatic preview enabled, edits also trigger an unsaved calculation. F5 still runs the solver again.
3. Press **Space** to play, **F11** to enlarge the view and **Esc** to return. Pin a result under **비교**, change one condition and run again. Use **Ctrl+S** to save the input or **Ctrl+O** to reopen it.
4. Try [a lead vehicle](examples/lab/follow.json). Under **주행 환경과 센서**, add a sensor and drag its marker to set the mounting position. Open **지도와 장애물** to draw roads, move obstacles or import local OpenStreetMap XML and Overpass JSON.

To [export two signals](docs/workbench.md), select them under **신호** and click **그래프 내보내기**. Save an editable Excel workbook or a self-contained MATLAB script, or preview the plot with Matplotlib or MATLAB and save the PNG. Export requires Python 3.10 or later. Writing `.xlsx` and `.m` files requires only the Python standard library.

### Command line and AI agents

Run these commands in PowerShell from the extracted kit. Use a fresh output path for each new file. The CLI works without the GUI, a web server or an MCP connection.

```powershell
.\vms.exe catalog --json
.\vms.exe create --vehicle ioniq5 --scenario lane-double --out lane.json --json
.\vms.exe validate lane.json --json
.\vms.exe run lane.json --json
```

To compare a free drive with a road-following experiment, start from the same car and speed. The map below includes a fixed barrier. The steering controller aims at the road centreline. It does not plan a way around obstacles.

```powershell
.\vms.exe create --vehicle ioniq5 --scenario cruise-flat --speed-kmh 36 --duration-s 16 --out car.json
.\vms.exe map sample --out junction.json
.\vms.exe lab-init car.json --map junction.json --route main --layout hyundai-ioniq-5-drive --out experiment.json
.\vms.exe lab experiment.json --check
.\vms.exe lab experiment.json
.\VMS-Desktop.exe --case experiment.json
```

Inspect a [map](docs/map-cli.md) with `vms map inspect`, list [sensor layouts](docs/sensor-layouts.md) with `vms sensors list`, or use [Python](docs/external-simulation.md) to automate the CLI. Local OSM imports retain attribution to [OpenStreetMap contributors](https://www.openstreetmap.org/copyright). Map geometry defines plan-view roads. Elevation and grip are separate scenario inputs.

## Simulation models

| Experiment | Execution and limits |
|---|---|
| [Full vehicle](crates/vms-vehicle/MODEL.md) | CPU f64 for individual runs. ROS2-W is the default. Subdivided RK4 checks numerical agreement where supported. |
| [Tires and suspension](crates/vms-vehicle/ADVANCED.md) | Optional transient tire forces, nonlinear damping, travel stops and anti-roll coupling. Fit [tire](docs/tire-fit.md) or [damper](docs/damper-fit.md) data separately. |
| [Parameter sweeps](docs/compute.md) | Independent CPU f64 or GPU f32 trials. Recheck selected cases on the CPU. |
| [Sensors and traffic](docs/lab-cli.md) | CPU f64, up to 12 object sensors, 16 scripted vehicles, an optional cruise controller, driver recordings and simulated ECU timing. Overlap is measured without impact forces. |
| [MATLAB and Simulink](simulink/README.md) | Win64 MEX for full-vehicle co-simulation. The [quarter-car model](docs/pilot.md) also offers an [FMI 2.0 interface](docs/interop.md). |

The [50 driving scenarios](docs/scenarios.md) exercise models and controllers. The seven generic vehicles use synthetic parameters. The [Hyundai IONIQ 5 example](docs/ioniq5.md) combines selected public specifications with estimates. Manufacturer diagrams inform the sensor layouts. Exact extrinsics and sensing performance are assumptions. Neither the vehicle response nor driver assistance functions have been validated on the named production cars.

## Build from source

Install Rust for the Windows MSVC target, the C++ build tools and the Windows SDK. From the repository root run

```powershell
cargo build --release --locked -p vms-cli -p vms-desktop
cargo test --release --locked --workspace
.\target\release\VMS-Desktop.exe --scenario lane-double --vehicle ioniq5
```

With Python 3.11, `python -B tools/run_tests.py` runs the same tests with several test programs at once. `python -B tools/compare_cli.py old/vms.exe new/vms.exe` runs a fixed list of commands with two builds and reports every difference in their output and files. The [developer guide](docs/developing.md) has a map of the source, recipes for adding a vehicle, sensor, command or page, and the checks before a push.

`vms-engine` and `vms-vehicle` compute the equations of motion. `vms-runner` manages cases and records. `vms-lab` adds the driving environment, sensors and command timing. `vms-compute` and `vms-gpu` run parameter sweeps. See [the CLI catalog](docs/catalog-cli.md), [the map editor](docs/map-editor.md) and [compatibility notes](docs/interop.md) for details.

Project code is provided under the [MIT license](LICENSE). Dependencies, fonts, imported maps and user-supplied data retain their own terms. The Windows kit includes dependency notices.

<details>
<summary>한국어 사용 안내</summary>

**Rust 차량 동역학 시뮬레이터 0.6.0** | Windows x64 | [0.6에서 달라진 내용](docs/studio06.md) / [주행 환경과 장치](docs/studio05.md) / [확장 모델과 검증](docs/advanced.md) / [Simulink](simulink/README.md) / [데스크톱](docs/workbench.md) / [1/4 차량](docs/pilot.md) / [파일과 FMU](docs/interop.md)

차량 그림에서 차종을 고르고 주행 조건을 바꿔 가며 14자유도 전차량의 움직임을 확인하는 Windows 앱이다. 차량 선택, 시나리오, 물리 계산과 기록 형식을 CLI와 공유한다. 브라우저, 서버, 상용 솔버 없이 동작한다.

0.6에서는 [아이오닉 5](docs/ioniq5.md)를 골라 [센서를 직접 배치](docs/sensor-layouts.md)하고 [지도와 장애물](docs/map-editor.md)을 그리거나 OSM 파일에서 도로를 가져올 수 있다. 눈길과 젖은 도로를 구분하고, 앞차와 센서를 배치하고, 차량 컴퓨터의 명령 주기와 지연을 바꿔 결과를 비교할 수 있다. [7차종](docs/preview/vehicles.png)과 [주행 시험 50종](docs/scenarios.md)에 [공기 저항](examples/full/aero.json)을 선택할 수 있다. 0.2.0~0.5.0 전차량 실행 기록도 계속 열 수 있다.

[![아이오닉 5로 지도 위 도로를 달린 시험을 재생하는 Windows 앱](docs/preview/workbench06.png)](docs/preview/workbench06.png)

## 바로 사용하기

기본 화면은 입력한 조건과 출발 자세만 보여준다. **시험 조건 → 입력 변경 시 자동 미리보기**를 켜면 입력을 바꾼 뒤 저장하지 않은 시험을 계산한다. 이때도 F5는 새로 계산한다. 같은 초기 상태와 입력, 난수 시드에서 같은 결과가 나오는 것은 재현성을 확인하는 방법이다. 타이어와 댐퍼를 실측값에 맞추는 작업은 사용자가 따로 실행하는 보정 도구에서만 한다.

1. 압축을 모두 풀고 **VMS-Desktop.exe**를 실행한다. 오른쪽 차량 그림을 눌러 차종을 고른다. **부드럽게 / 균형 / 탄탄하게** 중 하나를 선택한다. 상단 **내 차량 보관함(Ctrl+G)**에서 차종별로 24대까지 저장할 수 있다.
2. **전체 시나리오**에서 주행 시험을 바꾼다. 현재 속도, 시간, 계산 간격, 마찰계수와 차량은 그대로 남는다. 필요할 때만 **권장 조건 적용**을 누른다. **Ctrl+K**로 `계산 간격`이나 `타이어`를 검색한 뒤 **Enter**를 누르면 해당 설정이 열린다.
3. 평소에는 **빠른 계산**을 사용한다. 시험을 실행한 뒤 **비교 → 두 계산 방법 비교**를 누르면 같은 입력으로 다른 계산법을 실행한다. **F5**를 누르면 초기 상태부터 새로 계산해 기록한다. 스페이스바로 결과를 재생하고 **Ctrl+S**로 입력을 저장한다.
4. [여러 조건 비교](docs/preview/gpu-sweep.png)에서 속도와 감쇠를 조합하고 관심 있는 행을 열어 CPU로 다시 계산한다. [조향 중 바퀴 상태](docs/preview/steer.png)도 살펴볼 수 있다.
5. [앞차 따라가기](examples/lab/follow.json)를 열어 **주행 환경과 센서**에서 앞차의 움직임, 센서 개수와 ACC를 정한다. **F11**로 영상을 키우고 **Esc**로 돌아온다. [실험 탭](docs/preview/lab05.png)에서 첫 감지와 최소 범퍼 간격을 확인한다.

**신호**에서 두 항목을 고르고 **그래프 내보내기**를 누른다. Python 3.10 이상으로 전체 표본을 담은 Excel 통합 문서와 MATLAB 스크립트를 저장할 수 있다. PNG는 Matplotlib 또는 MATLAB으로 미리 본 뒤 저장한다. [설치 방법과 그래프 읽기](docs/workbench.md)를 참고한다.

[개인 보관함](docs/garage.md)에 권한을 가진 사진과 이름, 사용자가 확인한 제원을 따로 저장한다. 주행에는 기본 3D 형상을 쓴다. [차량별 권리 확인](docs/vehicle-rights.md), [차량 컴퓨터](docs/controller.md), [핸들과 페달](docs/wheel.md)도 참고한다.

### CLI로 같은 시험 만들기

압축을 푼 폴더의 PowerShell에서 전기 사륜구동 SUV의 이중 차로 변경을 실행한다. `create`는 속도와 시간을 지정하지 않으면 권장 조건으로 새 입력을 만든다.

```powershell
.\vms.exe catalog --json
.\vms.exe create --vehicle suv --power electric --drive all --ride soft --scenario lane-double --out suv.json --json
.\vms.exe run suv.json --json
.\vms.exe lab examples/lab/follow.json --json
.\VMS-Desktop.exe --case suv.json
```

파일 없이 바로 실행하려면 `.\vms.exe create --scenario lane-double --vehicle suv | .\vms.exe run - --json`을 쓴다. [조합과 검증 규칙](docs/catalog-cli.md), [주행 입력 예제](examples/full/driving.json), [JSON 스키마](examples/full/driving.schema.json)를 제공한다.

### 작업별 실행 경로

| 작업 | 실행 경로 | 결과 |
|---|---|---|
| 전차량 단일 시험 | 앱 또는 CLI, CPU f64 ROS2-W 또는 세분한 RK4 | 기본 72열, 확장 80열 CSV. 확장판은 타이어 내부 상태 8개를 뒤에 추가 |
| 전차량 배치 | 앱 또는 CLI, CPU f64 또는 GPU f32 ROS2-W | 조건별 요약, 순위와 선택한 입력 |
| [주행 환경과 센서](docs/virtual-sensors.md) | 앱 또는 [lab-init과 lab](docs/lab-cli.md), CPU f64 | 주변 차량 궤적, 센서 탐지, 예제 ACC, 운전 기록과 제어 명령 |
| [Python, SUMO와 CARLA](docs/external-simulation.md) | Python에서 CLI 호출, 교통 기록을 VMS에 입력 | 외부 차량의 위치와 속도를 재생하고 같은 입력으로 반복 실행 |
| 전차량 폐루프 시험 | MATLAB 및 Simulink의 Win64 MEX | 상태 36개, 관측 43개, 네 바퀴의 현가 제어 명령 |
| 1/4 차량 | CLI, CPU f64 RK4 단일 시험, CPU 또는 GPU 배치 | 단일 실행은 10열 CSV, 해석식 방지턱의 배치는 조건별 요약 |
| 외부 데이터 교환 | 1/4 차량 CLI와 자체 FMI 2.0 Co-Simulation FMU | 명시적 매핑을 거친 신호 비교, 직선 방지턱 OpenDRIVE 1.4와 1.6 출력 |

## 확장 모델 먼저 실행하기

아래는 압축을 푼 폴더의 PowerShell 명령이다. 결과는 새 파일에만 쓴다.

```powershell
.\vms.exe run examples/full/advanced.json --json
.\vms.exe tire compare examples/full/advanced.json --source examples/full/tire-test.csv --axle front --json
.\vms.exe road generate examples/full/rough.json --out rough.csv --json
.\vms.exe road import examples/full/advanced.json --source examples/full/tracks.csv --out my-road.json --json
.\vms.exe run my-road.json --json
.\vms.exe sweep examples/full/advanced.json --axis /speed_kmh=36,54 --axis /vehicle/suspension/0/spring_n_per_m=26000,31000 --backend cpu --top 2 --json
```

앱에서 `examples/full/advanced.json`을 열면 좌우 노면의 실제 높이와 네 바퀴 응답을 볼 수 있다. 궤적과 표면의 높이를 일관되게 표현할 수 없으면 그래프로 전환한다. 비선형 현가와 타이어 계수는 **차량과 현가장치 → 세부 설정**에서 편집한다. [복합 슬립 시험표 대조](docs/tire-test.md)는 CLI로, [실측 타이어](docs/tire-fit.md)와 [댐퍼](docs/damper-fit.md) 보정은 선택 도구로 실행한다. [Simulink 현가 제어 비교](simulink/demo.png)는 같은 차로 두 제어 설정을 실행한 예다.

## AI 또는 PowerShell에서 한 대 실행

압축을 푼 폴더에서 아래 명령을 실행한다. 소스 빌드에서는 첫 줄의 경로를 `.\target\release\vms.exe`로 바꾼다. [전차량 입력 예제](examples/full/bump.json)와 [요청 스키마](examples/full/request.schema.json)를 볼 수 있다.

```powershell
$vms = ".\vms.exe"
& $vms devices --json
& $vms models list --json
& $vms schema request --model full-car-14@1.0.0 --json
$case = "examples/full/bump.json"
$plan = & $vms plan $case --json | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw ($plan | ConvertTo-Json -Depth 8) }
$key = [guid]::NewGuid().ToString("N")
$run = & $vms run $case --plan-hash $plan.plan_hash --request-id $key --json | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw ($run | ConvertTo-Json -Depth 8) }
$run.summary | ConvertTo-Json
& $vms result $run.run_id --json
& $vms export $run.run_id --out "$($run.run_id).csv" --json
```

`summary`는 차체 수직가속도 최대 절댓값 max|a_z|인 `peak_az_mps2`, 그 시각 t★인 `peak_az_time_s`와 네 바퀴 수직하중 F_z,i(t★)인 `tire_fz_n_at_peak`를 제공한다. 바퀴 순서는 앞 왼쪽, 앞 오른쪽, 뒤 왼쪽, 뒤 오른쪽이다. 현가 최대 이동량 `max_compression_m`은 압축과 늘어남을 모두 포함한 max|dᵢ|다. CSV의 `compression_m`은 압축을 양수로 기록한다. 배포본의 `sample/full-bump.csv`와 `sample/full-summary.json`에는 같은 예제의 CPU 결과가 있다.

## 여러 입력을 탐색하고 한 조건을 다시 계산

진입 속도 30 km/h(8.33 m/s)를 고정하고 감쇠계수를 1,200~3,000 N·s/m 범위에서 16개로 나눈다. 자동 선택은 이 작은 배치를 CPU로 실행한다. 실제 GPU 경로를 확인하려면 `auto`를 `gpu`로 바꾼다. 실행 전후 입력이 일치하는지 해시로 검사하고 가장 작은 max|a_z|를 보인 조건을 CPU로 다시 계산한다.

```powershell
$grid = @("sweep", "examples/full/bump.json", "--axis", "/speed_kmh=30",
          "--axis", "/vehicle/damper_n_s_per_m=1200:3000:16",
          "--backend", "auto", "--budget", "balanced", "--json")
$p = & $vms @grid --dry-run | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw ($p | ConvertTo-Json -Depth 8) }
$s = & $vms @grid --grid-hash $p.grid_hash --top 5 | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw ($s | ConvertTo-Json -Depth 8) }
$s.compute | Select-Object backend, precision, reason, rechecks_passed
$s.selected_input | ConvertTo-Json -Compress -Depth 10 | & $vms run - --json
```

- `--axis`는 쉼표 목록이나 양 끝을 포함한 `시작:끝:개수`를 받는다. 최대 8개 축이고 마지막 축부터 변한다. 기본 상한은 4,096개다. `--max-cases`로 최대 65,536개까지 허용하되 전체 5억 스텝 이내로 제한한다.
- `--top`은 화면에 표시할 개수다. `--out`에는 전체 결과를 새 파일로 쓴다. `--progress`는 진행률을 stderr로 한 줄에 JSON 하나씩 보낸다. stdout에서 최종 JSON 한 건을 읽고 종료 코드를 확인한다.
- `--grid-hash`는 버전, 모델, 입력과 축을 고정한다. 장치를 예약하지 않는다. `--request-id`는 단일 실행의 재시도에 같은 키를 사용한다. 같은 계획의 성공 기록은 다시 쓰지 않는다. 결과는 기본적으로 `runs/<run_id>/`에 둔다.
- GPU 탐색은 일부 조건과 후보를 CPU에서 확인한다. 전체 조건을 대조하려면 `benchmark`를 쓴다. GPU 오류 시 직접 지정은 오류를 반환하고 자동 모드는 CPU로 재계산할 수 있다. 선택된 입력은 탐색 지표 한 가지를 기준으로 하므로 접지와 현가 이동량도 따로 확인한다.

## 개발자용 빌드

Windows x64 Rust MSVC 도구와 Windows SDK가 있는 환경에서 저장소 루트를 작업 폴더로 쓴다. 이 버전은 Rust 1.100.1에서 확인했다.

```powershell
cargo build --release --locked -p vms-cli -p vms-desktop -p vms-fmi2
cargo test --release --workspace --locked
.\target\release\VMS-Desktop.exe examples/full/bump.json
```

`python -B tools/run_tests.py`는 같은 시험을 여러 실행 파일로 나누어 동시에 실행한다. `python -B tools/compare_cli.py 이전/vms.exe 새/vms.exe`는 두 빌드로 정해진 명령을 실행해 출력과 파일의 차이를 모두 보여 준다. 두 도구 모두 Python 3.11이 필요하다. 소스 구조, 차량이나 센서, 명령, 화면을 추가하는 순서와 push 전 확인 항목은 [개발 안내](docs/developing.md)(영문)에 있다.

`vms-vehicle`과 `vms-engine`이 각각 전차량과 1/4 차량의 물리식을 제공한다. `vms-gpu`와 `vms-compute`가 병렬 계산, 장치 선택과 CPU 대조를 담당한다. `vms-runner`에서 입력, 계획, 시계열과 결과 저장을 관리한다. `vms-cli`와 `vms-desktop`은 이 실행기를 공유한다. `vms-simulink`는 같은 전차량 모델을 호출하며 단독 빌드에서 GPU 의존성을 제외한다. `vms-exchange`와 `vms-fmi2`는 1/4 차량 교환을 담당한다. 소스의 `docs/architecture/`에는 초기 설계와 당시 시안이 있다. 현재 명령은 `vms.exe --help`에서 확인한다.

소스에서 Windows 묶음을 만들려면 [Simulink 빌드와 검증](simulink/README.md) 후 [같은 실행 파일의 검증 기록](docs/advanced.md)을 준비한다. Python 3.11과 Rust 고지 파일을 사용한다. `fetch_notices.py`는 로컬 의존성에 없는 고지문을 원본 리비전에서 받기 때문에 최초 실행에 네트워크가 필요할 수 있다. 묶음 생성은 기존 출력 경로를 덮어쓰지 않는다. 아래 명령은 데스크톱에 경량 프로필을 적용한다. 기본 릴리스 실행 파일을 쓰려면 `--compact`를 생략한다. `--fit` 검사에는 NumPy와 SciPy가 필요하다.

```powershell
cargo build --release --locked -p vms-vehicle --examples
cargo build --profile compact --locked -p vms-desktop
python -B tools/package_fmu.py --out dist/vms-quarter-0.6.0-win64.fmu
python -B tools/fetch_notices.py
python -B tools/package_windows.py --compact --advanced-report target/advanced-local.json --aero-report target/aero-local.json --simulink-report target/simulink-local.json --driving-report target/driving-local.json --out dist/VMS-0.6.0-win64.zip
python -B tools/check_kit.py dist/VMS-0.6.0-win64.zip --gpu --desktop --fit --all-scenarios
```

## 적용 범위와 라이선스

[주행 시험](docs/scenarios.md)은 미리 정한 조향과 가감속을 재생한다. 실험 세션에서는 운전 기록이나 예제 ACC를 사용할 수 있다. 주변 차량은 정한 궤적을 따른다. [차종별 현가 및 동력 모델](crates/vms-vehicle/CATALOG.md)은 합성 제원과 휠 기준 등가 특성을 사용한다. 정지 공기에서의 종방향 항력을 선택할 수 있다. 실제 링크의 운동, 변속 과정과 배터리 에너지는 계산하지 않는다. [CPU와 GPU 400건 비교](docs/benchmarks/driving-0.6.0.json)와 [공기 저항 7차종 대조](docs/benchmarks/aero-0.6.0.json)는 최종 상태와 요약값의 장치 간 차이를 확인했다.

[기본 모델](crates/vms-vehicle/MODEL.md)과 [확장 모델](crates/vms-vehicle/ADVANCED.md)은 점 접촉과 작은 롤각 및 피치각을 가정한다. 기본 차량 계수는 합성값이다. 공개 시험과의 비교 범위는 [순수 미끄럼](docs/slip.md), [횡력 응답](docs/lateral.md), [댐퍼 단품](docs/components.md)이다. 실차 전차량 정확도, 전복 판정, 하드 실시간 제어와 상용 솔버의 직접 호환성은 확인하지 않았다. 상용 프로젝트나 고유 파일을 직접 여는 기능은 없다.

[참고한 공개 구현과 직접 사용한 코드](docs/design-sources.md)를 구분했다. 이 프로젝트의 자체 코드에는 [MIT 라이선스](LICENSE)를 적용한다. [MIT 원문](https://opensource.org/license/mit)을 참조할 수 있다. 의존성, 글꼴과 외부 데이터에는 각 권리자의 조건이 적용된다. Windows 묶음의 `notices/dependencies.txt`에서 버전과 고지 위치를 확인할 수 있다. 상용 매뉴얼과 데이터는 포함하지 않았다.

</details>
