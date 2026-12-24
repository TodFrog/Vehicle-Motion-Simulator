# 14자유도 전차량으로 타이어, 현가장치와 노면 시험하기

VMS 0.6.0 | Windows x64 | [기본 사용법](../README.md) / [모델 수식](../crates/vms-vehicle/ADVANCED.md) / [Simulink](../simulink/README.md) / [신호와 부호](../simulink/PORTS.md)

[복합 노면 예제](../examples/full/advanced.json)는 54 km/h(15 m/s)로 출발한다. 앞축이 4 m를 지나면서 왼쪽 바퀴만 높이 40 mm인 사다리꼴 요철을 통과한다. 12 m부터 양쪽 바퀴에 진폭 6 mm, 파장 5 m에서 1.2 m로 변하는 파형을 준다. 앞바퀴 2°, 뒷바퀴 −0.4° 조향은 0.55 s부터 0.55 s에 걸쳐 적용한다. 적분 간격은 500 µs이고 2.4 s 동안 초기값을 포함해 4,801개 시각을 기록한다.

## 같은 차로 시작하기

압축을 푼 폴더의 PowerShell에서 실행한다. 소스 빌드라면 실행 파일을 `.\target\release\vms.exe`로 바꾼다. 출력 경로에는 기존 파일을 쓸 수 없다.

```powershell
$vms = ".\vms.exe"
$case = "examples/full/advanced.json"
& $vms schema request --model full-car-14@1.1.0 --json
& $vms plan $case --json
$r = & $vms run $case --json | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw ($r | ConvertTo-Json -Depth 8) }
$r.summary | ConvertTo-Json -Depth 6
& $vms export $r.run_id --out "$($r.run_id).csv" --json
```

같은 입력으로 Simulink에서 실행할 때는 압축을 푼 폴더에서 아래 MATLAB 명령을 사용한다. `vms_setup`은 [편집할 수 있는 모델](../simulink/VMSFullCar14.slx)을 연다. `demo_vms`는 기본 현가와 각 장착점 속도에 비례한 이상적인 힘을 더한 현가를 비교한다.

```matlab
addpath(fullfile(pwd,'simulink'))
vms_setup
r = vms_fullcar("examples/full/advanced.json");
runs = demo_vms();
```

[![동일 노면에서의 차체 수직가속도 및 앞 왼쪽 현가 제어 명령](../simulink/demo.png)](../simulink/README.md)

## 모델을 바꿀 때

- **타이어**는 앞축과 뒤축 순으로 `vehicle.tire`에 넣는다. 하중별 최대 힘 및 슬립 강성, 복합 슬립, 구름저항, 종횡력의 지연을 계산한다. 접지부의 내부 상태가 바퀴당 2개씩 늘어나 상태 수는 36개다. 차체 6개, 바퀴 상하 운동 4개와 회전 4개로 기계 자유도는 14개다. `vehicle.mu`는 계수에 추가로 곱하는 배율이다.
- **현가장치**는 `vehicle.suspension`에 앞축과 뒤축의 휠 기준 계수를 넣는다. 압축과 복원에 서로 다른 저속 및 고속 감쇠계수와 전환 속도를 쓴다. 스트로크가 커지면 범프 또는 리바운드 스토퍼가 작동한다. 안티롤바의 힘은 같은 축의 좌우 압축량 차이에 비례한다. 단품 댐퍼 시험값을 옮길 때는 장착 위치와 모션비가 필요하다.
- **호환성**은 모델 버전으로 구분한다. [기본 입력](../examples/full/bump.json)의 `full-car-14@1.0.0`은 72열 CSV를 유지한다. 확장 입력 `full-car-14@1.1.0`은 80열이며 마지막 8열은 타이어 내부 상태다. [확장 스키마](../examples/full/advanced.schema.json)와 `plan`으로 기본값, 시간 간격, 노면을 확인한다. [차종과 파형 입력](../examples/full/driving.schema.json) `full-car-14@1.2.0`도 80열을 출력한다. [종방향 공기 저항](../examples/full/aero.schema.json)을 선택하면 `full-car-14@1.3.0`으로 80열을 유지한다. [아이오닉 5](ioniq5.md)를 고른 입력은 `full-car-14@1.4.0`이다. 구버전 입력은 항력을 자동으로 적용하지 않는다. [명령줄 생성기](catalog-cli.md)에서 기본 제원과 제어 파형을 조합할 수 있다.
- **데스크톱**은 공간 노면을 3D 장면에 실제 높이로 그린다. 표면의 높이를 일관되게 표현할 수 없으면 바퀴별 노면 높이 그래프로 바꾼다. 비선형 현가와 타이어 계수는 **차량과 현가장치 → 세부 설정**에서 편집한다.

## 임의 노면과 측정값

```powershell
& $vms road generate examples/full/rough.json --out rough.csv --json
& $vms road import $case --source rough.csv --out my-rough.json --json
& $vms road import $case --source examples/full/tracks.csv --out measured.json --json
& $vms run measured.json --json
```

`road import`는 지정한 차량과 시간 설정을 복사하고 노면만 교체한다. 파일 이름이 measured여도 [동봉한 표](../examples/full/tracks.csv)는 합성값이다. 아래 세 형식 중 하나로 머리글 순서를 맞춘다.

| CSV 머리글 | 데이터 처리 |
|---|---|
| `distance_m,left_m,right_m` | 미터 높이에서 형상 보존 보간 기울기 계산 |
| `distance_m,left_mm,right_mm` | 밀리미터를 미터로 변환한 뒤 같은 처리 |
| `distance_m,left_m,right_m,left_slope,right_slope` | 내보낸 높이와 무차원 기울기를 모두 보존 |

출발 앞축이 거리 0 m이고 좌우 높이는 모두 0 m에서 시작한다. 거리는 등간격, 위쪽이 양수다. 최대 65,536점이며 높이 절댓값 0.3 m, 경사 절댓값 0.5 이내여야 한다. 시작 전에는 0, 끝 이후에는 마지막 높이가 유지된다. 종료 지점을 지나면 실행 요약의 `profile_end_exceeded`를 확인한다. 바퀴의 전역 X 위치로 각 좌우 트랙을 조회한다. 횡경사가 있는 2차원 지형이나 바퀴가 지나는 횡위치별 마찰 변화는 표현하지 않는다.

[노면 생성 규칙](../crates/vms-vehicle/ROAD.md)에 따라 정현파, 파장이 변하는 파형, 부드러운 계단, 사다리꼴과 [난수 요철](../examples/full/rough.json)을 합성한다. 난수에는 입력의 `seed`와 공간 주파수별 파워 스펙트럼 밀도를 사용한다. CPU에서 만든 높이 곡선의 미분을 경사로 쓰며 GPU도 같은 표를 받는다. `profile.vmsroad`와 해시가 실행 폴더에 보존된다. 외부 표에는 측정 이전의 짧은 파장이 남아 있는지 알 수 없으므로 원자료의 표본 간격을 확인한다.

## 어느 정도까지 실측과 대조했나

기본 차량은 합성 제원이다. 단품마다 출처와 시험 조건이 다르므로 각 결과를 별도 예제에 둔다. 아래 평균제곱근오차 RMSE는 비교값과 계산값 차이 Δ의 제곱 평균에 제곱근을 취한 값 √mean(Δ²)이다.

| 시험 | 계수 추정에 쓰지 않은 조건에서의 결과 | 해석 |
|---|---|---|
| [Xia 등, 2022 부록 A1과 A2](https://doi.org/10.3390/machines10090791) | 4,600 N에서 종력 RMSE(Fₓ) 기본 871.3 N, 보정 335.8 N. 횡력 RMSE(Fᵧ) 기본 156.6 N, 보정 261.5 N | 1,850 N과 7,360 N의 그림에서 시험 곡선 중심을 수치화했다. 단순 하중 보간은 각각 205.6 N과 200.6 N으로 보정식보다 작았다. [순수 슬립 시험](slip.md)과 [별도 입력](../examples/full/slip.json) |
| [Vargas 등, 2022 그림 5와 10](https://doi.org/10.3390/s22176380) | 횡방향 완화 길이 RMSE(σᵧ) 0.125 m에서 속도 보정 후 0.027 m | 다른 타이어의 작은 슬립각 시험이다. 비교 자료를 본 뒤 추가한 탐색적 보정이다. [횡력 지연 시험](lateral.md)과 [별도 입력](../examples/full/lateral.json) |
| [Nurchasanah 등, 2023 표 2](https://doi.org/10.1016/j.dib.2023.109166) | 세 번째 반복 시험에서 댐퍼 힘 RMSE(F_d)는 압축 168 N, 복원 161 N. 선형식은 각각 262 N, 671 N | 처음 두 회차로 맞춘 단품의 반복 비교다. [댐퍼 시험](components.md) |

실차 정확도를 판단하려면 같은 차량과 타이어의 하중, 속도, 압력, 온도별 순수 및 복합 슬립 시험과 현가 특성, 별도 주행 계측이 필요하다. 현재 캠버 힘, 복원 모멘트와 열 거동은 포함하지 않는다. 작은 롤각과 피치각, 점 접촉을 가정하며 제동 중 경사에서 느린 이동이 남을 수 있다.

[복합 슬립 대조](tire-test.md)는 이미 결정한 계수를 사용해 같은 시각에 측정한 종력과 횡력을 계산값과 비교한다. `tire-test.csv`는 부호와 오차 계산을 점검할 합성표다. 실제로 보정한 타이어를 평가하려면 비교 자료를 별도로 준비한다.

```powershell
& $vms tire compare $case --source examples/full/tire-test.csv --axle front --out force-errors.csv --json
```

[사용자 타이어 CSV 보정](tire-fit.md)은 `split`으로 보정과 비교 하중을 분리한다. [댐퍼 CSV 보정](damper-fit.md)은 보정과 비교 회차를 구분해 원하는 축에만 적용한다. 두 도구는 원본 파일을 보존하고 새 입력을 만든다. 아래는 타이어 보정에 이어 앞축 댐퍼를 바꾸는 합성 예제다. 0.8은 댐퍼 속도를 바퀴 상하 속도로 나눈 예시 값이다. Python이 필요하며 타이어 보정에는 NumPy와 SciPy도 사용한다.

```powershell
python tools/fit_tire.py --example tire.csv
python tools/fit_tire.py tire.csv --out-case fitted.json
python tools/fit_damper.py --example damper.csv
python tools/fit_damper.py damper.csv --calibration-repeats 1,2 --validation-repeats 3 --motion-ratio 0.8 --axle front --template fitted.json --out-case fitted-front.json
& $vms run fitted-front.json --json
```

## 계산 간격을 줄여야 할 때

[급제동과 바퀴 들림](../examples/full/contact.json)은 72 km/h(20 m/s)에서 시작한다. 하중이나 타이어 완화율이 급변하면 ROS2-W가 외부 간격을 최대 64개로 나눈다. `summary.integration.intervals_at_limit`가 양수이면 그 개수만큼의 외부 구간에서 한계에 도달했다. CLI 배치에는 `refinement.limited_cases`를, Simulink에는 실행당 경고 한 번을 남긴다. 경고가 나오면 시간 간격을 줄이고 피크와 과도 응답을 다시 비교한다.

동일한 힘 함수를 쓰는 CPU f64 RK4 25 µs를 기준으로 공통 시각 501개(0~0.5 s, 1 ms 간격)에서 비교했다. Δ는 ROS2-W 결과에서 RK4 값을 뺀 차이다. 힘은 네 바퀴 중 가장 큰 절대 차이다.

| 외부 간격 Δt [µs] | 분할 한계 도달 구간 수 | 수직하중 max abs(ΔF_z) [N] | 종력 max abs(ΔFₓ) [N] | 차체 수직가속도 max abs(Δa_z) [m/s²] |
|---:|---:|---:|---:|---:|
| 1,000 | 8 | 24.043 | 18.020 | 0.027057 |
| 500 | 0 | 7.784 | 15.718 | 0.008832 |
| 250 | 0 | 2.122 | 4.599 | 0.002407 |
| 125 | 0 | 0.534 | 1.151 | 0.000594 |

그래서 급제동 예제는 250 µs로 설정했다. 이 시험은 적분 오차를 확인한다. 실제 타이어 힘의 정확도는 별도 계측으로 확인해야 한다.

## CPU와 GPU를 함께 쓰는 기준

단일 실행과 Simulink는 CPU f64를 쓴다. 배치에서 독립적인 조건끼리 GPU f32로 계산할 수 있다. 노면은 한 배치에서 공유한다. 노면이 바뀌면 배치를 구분한다. `auto`는 과도 타이어를 적용한 전 조건이 1,024개 이상이고 총 200만 스텝 이상일 때 GPU 예비 계산을 허용한다. 장치 초기화, 읽기와 CPU 재검산 비용까지 반영한다. 다른 앱을 함께 사용하는 경우 기본 `balanced`로 시작한다. 아래 예제는 기본 예산을 사용한다.

```powershell
& $vms sweep $case --axis /speed_kmh=36:54:16 --axis /vehicle/suspension/0/spring_n_per_m=26000:36000:8 --axis /vehicle/tire/1/stiffness_y=12:18:8 --backend auto --budget balanced --top 1 --json
```

[Windows 측정 기록](benchmarks/advanced-0.6.0.json)은 논리 코어 16개 중 계산 스레드 14개와 RTX 4060(Vulkan, NVIDIA 610.88)에서 8개 배치 1,233조건을 비교했다. 전체 조건의 요약과 종단 상태가 설정한 허용오차 안에 들었다. 최저 수직하중 차이 max abs(Δmin F_z)는 0.020 N, 차체 수직가속도 피크 차이 max abs(Δpeak a_z)는 0.000011 m/s² 이내였다. GPU의 모든 시각을 대조하지는 않았다. 급제동에서 1 ms를 사용한 4조건 중 2조건이 양쪽 장치에서 분할 한계에 도달해 기록 전체는 `warning`이다.

| 복합 노면 조건 수 | CPU 첫 계산 t [ms] | GPU 초기화 포함 첫 계산 t [ms] | CPU 추가 3회 중앙값 t [ms] | GPU 추가 3회 중앙값 t [ms] |
|---:|---:|---:|---:|---:|
| 1 | 16.8 | 304.7 | 12.3 | 48.4 |
| 128 | 115.0 | 299.9 | 102.8 | 51.9 |
| 1,024 | 776.0 | 307.6 | 779.5 | 152.9 |

추가 계산에는 버퍼 전송, 대기와 결과 읽기가 포함된다. 1,024조건에서 첫 계산의 시간비 t_CPU/t_GPU는 2.52, 추가 계산 중앙값의 비는 5.10으로 측정했다. 단일 조건에서는 CPU가 더 빨랐다. 여덟 배치 중 첫 계산에서 한 배치, 이후의 중앙값에서 두 배치만 GPU가 빨랐다. 1,024조건을 CLI의 `auto`로 실행했을 때는 예비 계산까지 포함한 GPU 예상 시간 970.9 ms가 CPU 예상 시간 956.3 ms보다 길어 CPU를 골랐다. 측정 중 다른 프로그램의 부하는 기록하지 않았으므로 이 수치로 장치 전환점을 일반화할 수 없다. 이 표는 장치별 계산 경로의 측정이며, CLI 시작과 자동 장치 선정, 결과 파일 작성까지 걸리는 시간은 별도로 봐야 한다. 장치와 다른 프로그램의 부하에 따라 달라진다.

[공기 저항 시험](benchmarks/aero-0.6.0.json)은 7차종에 36, 72, 108, 144 km/h (10, 20, 30, 40 m/s)를 적용했다. 28조건의 요약과 최종 상태가 모두 장치 간 허용오차 안에 들었다. 별도 타력 시험은 108 km/h에서 공기 저항을 켜고 끈 순간의 차이를 확인했다. 세단은 항력 F_D = −339.57 N이고 초기 가속도 차이 Δa_x = −0.20816 m/s²였다.

[주행 시험 400건](benchmarks/driving-0.6.0.json)은 [50개 시나리오](scenarios.md)마다 표준 7차종과 전기 사륜구동 세단을 권장 조건으로 실행한 결과다. GPU를 직접 지정해 CPU 기준과 요약값 및 최종 상태를 비교했다. 모두 끝까지 계산했고 허용 범위를 벗어난 조건은 없었다. 최종 위치 차이 max‖Δ(x,y)‖는 0.340 mm 이내, 최저 수직하중 차이 max abs(Δmin F_z)는 0.052 N 이내였다. 매 시각의 전체 상태, 실제 차량의 오차, 폐루프 제어 성능은 이 비교에 포함되지 않는다.

## 소스에서 검증 기록 다시 만들기

[기본 빌드 순서](../README.md)와 [Simulink 빌드](../simulink/README.md)를 따른다. 소스 루트의 PowerShell에서 새 파일 이름으로 실행한다. 첫 시험은 하드웨어 GPU와 NumPy가 필요하다.

```powershell
cargo test --release --workspace --locked
$env:VMS_DRIVING_REPORT = Join-Path (Get-Location) "target/driving-local.json"
cargo test --release --workspace --locked -- --ignored --test-threads 1
Remove-Item Env:VMS_DRIVING_REPORT
cargo build --release --locked -p vms-cli
python -B tools/benchmark_advanced.py advanced --out target/advanced-local.json
python -B tools/benchmark_advanced.py aero --out target/aero-local.json
```

소스 루트의 MATLAB에서 [재현 검사](../simulink/verify_vms.m)를 실행한다. [기록한 시험](benchmarks/simulink-0.6.0.json)은 Simulink R2024a Update 7 Normal 모드와 CLI의 11개 실행, 55,111개 공통 시각에 대해 최대 정규화 차이가 0이었다. 실시간 제어 성능이나 독립 차량 모델의 검증을 포함하지 않는다.

```matlab
addpath(fullfile(pwd,'simulink'))
report = verify_vms(fullfile("target", "simulink-local.json"));
```

FMU와 고지를 준비한 뒤 아래처럼 해당 빌드에서 만든 네 기록의 경로를 지정한다. CLI, MEX, 모델과 시험 입력 파일의 해시가 검사 기록과 다르면 묶음 생성을 중단한다. 기존 원본 기록은 유지한다. 마지막 명령은 압축을 임시 폴더에 풀어 GPU, 앱 재생과 합성 타이어 및 댐퍼 보정까지 확인한다. 보정 시험에는 NumPy와 SciPy가 필요하다. `--all-scenarios`까지 주면 배포본 CLI로 400개의 물리 입력을 다시 생성해 계획 해시를 확인한다. 50개 시나리오에 일곱 차종을 돌아가며 배정하고 앱과 CLI에서 별도로 실행해 모든 시각의 CSV가 같은지도 확인한다.

```powershell
cargo build --profile compact --locked -p vms-desktop
python -B tools/package_windows.py --compact --advanced-report target/advanced-local.json --aero-report target/aero-local.json --simulink-report target/simulink-local.json --driving-report target/driving-local.json --out dist/local-vms.zip
python -B tools/check_kit.py dist/local-vms.zip --gpu --desktop --fit
```
