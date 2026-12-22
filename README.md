# Vehicle Motion Simulator

**Rust 차량 동역학 시뮬레이터 0.3.0** | Windows x64 | [확장 모델과 검증](docs/advanced.md) / [Simulink](simulink/README.md) / [데스크톱](docs/workbench.md) / [1/4 차량](docs/pilot.md) / [파일과 FMU](docs/interop.md)

14자유도 전차량의 방지턱 통과, 4륜 조향과 제동을 재생하고, 같은 입력을 명령줄에서 실행한다. 단일 시험에는 CPU f64를 사용한다. 여러 조건을 동시에 시험할 때는 CPU 병렬 처리 또는 GPU f32 물리 계산을 선택한다. 브라우저, 서버, MCP, 상용 차량 솔버 없이 동작한다.

**0.3.0에서** 하중과 슬립에 따른 타이어의 과도 응답, 비선형 현가장치, 좌우 노면 생성 및 CSV 입력을 추가했다. [같은 차로 두 현가 제어를 비교하는 예제](simulink/demo.png)는 실제 Simulink 실행 결과다. [복합 슬립 시험표 대조](docs/tire-test.md)는 Rust CLI에서 실행한다. [타이어 보정](docs/tire-fit.md)과 [댐퍼 보정](docs/damper-fit.md)은 선택 기능이다.

[![양쪽 방지턱 시험을 재생하는 Windows 앱](docs/preview/workbench.png)](docs/preview/workbench.png)

## 바로 사용하기

Windows 묶음의 압축을 모두 풀고 **VMS-Desktop.exe**를 연다. 스페이스바로 재생하고 오른쪽에서 속도나 현가 감쇠계수를 바꾼다. **F5**로 실행 기록을 만든다. **배치 시험**에서는 속도와 감쇠계수를 탐색한 뒤 한 행을 CPU로 열 수 있다. [GPU 배치 화면](docs/preview/gpu-sweep.png)과 [조향 중 바퀴 상태](docs/preview/steer.png)는 앱에서 캡처했다.

| 작업 | 실행 경로 | 결과 |
|---|---|---|
| 전차량 단일 시험 | 앱 또는 CLI, CPU f64 ROS2-W 또는 세분한 RK4 | 기본 72열, 확장 80열 CSV. 확장판은 타이어 내부 상태 8개를 뒤에 추가 |
| 전차량 배치 | 앱 또는 CLI, CPU f64 또는 GPU f32 ROS2-W | 조건별 요약, 순위와 선택한 입력 |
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

앱에서 `examples/full/advanced.json`을 열면 노면과 각 바퀴 응답을 볼 수 있다. 공간 프로파일은 4개 바퀴의 노면 높이 그래프로 표시한다. 비선형 계수는 JSON에서 수정하고 CLI에서 탐색한다. 기본 방지턱 예제에는 기존 3D 화면을 사용한다.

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

`vms-vehicle`과 `vms-engine`이 각각 전차량과 1/4 차량의 물리식을 제공한다. `vms-gpu`와 `vms-compute`가 병렬 계산, 장치 선택과 CPU 대조를 담당한다. `vms-runner`에서 입력, 계획, 시계열과 결과 저장을 관리한다. `vms-cli`와 `vms-desktop`은 이 실행기를 공유한다. `vms-simulink`는 같은 전차량 모델을 호출하며 단독 빌드에서 GPU 의존성을 제외한다. `vms-exchange`와 `vms-fmi2`는 1/4 차량 교환을 담당한다. 소스의 `docs/architecture/`에는 초기 설계와 당시 시안이 있다. 현재 명령은 `vms.exe --help`에서 확인한다.

소스에서 Windows 묶음을 만들려면 [Simulink 빌드와 검증](simulink/README.md) 후 [같은 실행 파일의 검증 기록](docs/advanced.md)을 준비한다. Python 3.11과 Rust 고지 파일을 사용한다. `fetch_notices.py`는 로컬 의존성에 없는 고지문을 원본 리비전에서 받기 때문에 최초 실행에 네트워크가 필요할 수 있다. 묶음 생성은 기존 출력 경로를 덮어쓰지 않는다.

```powershell
cargo build --release --locked -p vms-vehicle --examples
python -B tools/package_fmu.py --out dist/vms-quarter-0.3.0-win64.fmu
python -B tools/fetch_notices.py
python -B tools/package_windows.py --advanced-report target/advanced-local.json --simulink-report target/simulink-local.json --out dist/VMS-0.3.0-win64.zip
python -B tools/check_kit.py dist/VMS-0.3.0-win64.zip --gpu
```

## 적용 범위와 라이선스

[기본 모델](crates/vms-vehicle/MODEL.md)과 [확장 모델](crates/vms-vehicle/ADVANCED.md)은 점 접촉과 작은 롤각 및 피치각을 가정한다. 기본 차량 계수는 합성값이다. 공개 시험과의 비교 범위는 [순수 미끄럼](docs/slip.md), [횡력 응답](docs/lateral.md), [댐퍼 단품](docs/components.md)이다. 실차 전차량 정확도, 전복 판정, 하드 실시간 제어와 상용 솔버의 직접 호환성은 확인하지 않았다. 상용 프로젝트나 고유 파일을 직접 여는 기능은 없다.

이 프로젝트의 자체 코드에는 [MIT 라이선스](LICENSE)를 적용한다. [MIT 원문](https://opensource.org/license/mit)을 참조할 수 있다. 의존성, 글꼴과 외부 데이터에는 각 권리자의 조건이 적용된다. Windows 묶음의 `notices/dependencies.txt`에서 버전과 고지 위치를 확인할 수 있다. 상용 매뉴얼과 데이터는 포함하지 않았다.
