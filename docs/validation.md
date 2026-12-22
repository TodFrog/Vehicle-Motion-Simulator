# 1/4 차량의 실행 범위와 검증 기록

2026-12-22 | Windows x64 | VMS 0.1.0 | [실행 방법](pilot.md) / [연동 검토](interop.md)

이 문서는 0.1.0 기준의 기록이다. 0.2.0에서 1/4 차량의 SciPy, OpenDRIVE, FMPy 시험을 다시 실행했다. 전차량과 GPU 측정은 [새 검증 기록](compute.md), 현재 빌드 방법은 [저장소 안내](../README.md)를 따른다. 아래 소스 파일 링크는 소스 저장소에서 열 수 있다.

## 1. 검증한 모델

이 시험은 가상 차량의 한 모서리를 평탄면의 정적 평형에서 시작한다. 양의 z 방향은 위다. 현가질량과 비현가질량의 수직 운동만 계산한다. 계수는 동작을 확인하기 위해 직접 정한 값이며 양산 차량 제원이나 상용 예제에서 가져온 값이 없다.

| 기호 | 물리량 | 값 또는 단위 | 구현 이름 |
|---|---|---|---|
| mₛ, mᵤ | 차체 일부의 현가질량, 바퀴 쪽 비현가질량 | 300 kg, 40 kg | `sprung_mass_kg`, `unsprung_mass_kg` |
| kₛ, cₛ | 현가 스프링 강성, 선형 감쇠계수 | 20,000 N/m, 1,500 N s/m | `spring_n_m`, `damper_n_s_m` |
| kₜ, g | 타이어 수직강성, 표준중력 | 200,000 N/m, 9.80665 m/s² | `tire_n_m`, `G` |
| zₛ, zᵤ, zᵣ | 차체, 바퀴, 노면의 평형 기준 높이 | m | `body_z_m`, `wheel_z_m`, `road_z_m` |
| vₛ, vᵤ | 차체와 바퀴의 수직 속도 | m/s | `body_vz_mps`, `wheel_vz_mps` |
| aₛ, aᵤ | 차체와 바퀴의 수직 가속도 | m/s² | `body_az_mps2`, `wheel_az_mps2` |
| d, F_z | 현가장치 압축량, 단일 타이어의 총 수직하중 | m, N | `susp_compression_m`, `tire_fz_n` |
| t, Δt, N | 물리 시각, 적분 간격, 초기값 포함 표본 수 | s, s, 개 | `time_s`, `step_us` × 10⁻⁶, `samples` |

압축량 d = zᵤ − zₛ, 현가장치가 차체에 주는 동적 힘 Fₛ = kₛd + cₛ(vᵤ − vₛ)이다. 정적 하중 F₀ = (mₛ + mᵤ)g = 3,334.261 N이다. 타이어가 도로를 잡아당기지 않도록 F_z = max(0, F₀ + kₜ(zᵣ − zᵤ))로 계산한다. 운동방정식은 mₛaₛ = Fₛ, mᵤaᵤ = F_z − F₀ − Fₛ다.

[엔진의 힘 계산](../crates/vms-engine/src/lib.rs#L177)과 [RK4 단계](../crates/vms-engine/src/lib.rs#L279)는 같은 수식을 사용한다.

```rust
let compression = s.wheel_z_m - s.body_z_m;
let compression_rate = s.wheel_vz_mps - s.body_vz_mps;
let suspension_n = p.spring_n_m * compression + p.damper_n_s_m * compression_rate;
let static_load_n = p.static_tire_load_n();
```

평지에서 d = 0이고 두 속도가 0이면 Fₛ = 0, F_z = F₀, aₛ = aᵤ = 0이다. 공중에 떠서 F_z = 0이면 두 질량에 작용하는 외력의 합은 −F₀이다. 타이어 감쇠, 접촉 영역, 범프 스톱, 피치, 롤, 조향과 구동계는 포함하지 않았다.

## 2. 입력과 독립 검증

[노면 수식](../crates/vms-runner/src/simulate.rs#L64)은 속도 v₀ = 30 km/h(8.333… m/s), 초기 거리 5 m, s = v₀t − 5 m에서 0 ≤ s ≤ L일 때 zᵣ = h[1 − cos(2πs/L)]/2를 쓰고 그 밖에서 0을 쓴다. 기본 방지턱은 높이 h = 0.020 m와 길이 L = 1.50 m다. 0.600 s에 진입하고 0.690 s에 정상 20 mm를 지나 0.780 s에 벗어난다. 접촉 손실 시험에서는 h = 0.100 m, L = 0.50 m로 변경한다. 이는 수치적인 접촉 전환 시험이다.

[독립 검증 코드](../tools/check_dynamics.py)는 같은 물리식을 Python으로 별도 구현하고 SciPy DOP853으로 계산한다. 상대 허용오차 10⁻¹², 절대 허용오차 10⁻¹⁴, 최대 적분 간격 0.25 ms다. 노면 시작과 끝, 접촉 전환에서 구간을 나눴다. 두 구현 모두 2.40 s를 계산한다. 아래 E(y) = maxₖ |y_Rust(k) − y_기준(k)|는 같은 시각에서 가장 큰 절대 차이다.

| 시험 | Δt [ms] | N [개] | E(aₛ) [m/s²] | E(F_z) [N] | 무하중 표본 수 N₀ = Σ 1[F_z = 0] |
|---|---:|---:|---:|---:|---:|
| 기본 방지턱 | 1.0 | 2,401 | 4.91433 × 10⁻⁷ | 0.000376623 | 0 |
| 기본 방지턱 | 0.5 | 4,801 | 3.05403 × 10⁻⁸ | 0.000023440 | 0 |
| 접촉 손실 | 1.0 | 2,401 | 0.000135222 | 0.0439694 | 90 |
| 접촉 손실 | 0.5 | 4,801 | 0.000074876 | 0.0269976 | 180 |

기본 시험에서 E(aₛ)의 감소비 E₁ₘₛ/E₀.₅ₘₛ = 16.09, 접촉 손실에서는 1.81이다. 기준해에서 접촉을 잃은 구간은 약 0.640666~0.730685 s다. 두 격자에서 무하중 표본의 위치가 모두 맞았다. 접촉 전환이 있는 구간의 수렴을 매끄러운 운동의 4차 수렴과 동일하게 해석하지 않는다.

[기본 시험](../examples/quarter/bump.json)의 1 ms Rust 결과로 max|aₛ| = 2.540882 m/s², 그 시각 t* = 0.664 s, F_z(t*) = 4,013.99 N, min F_z = 2,520.87 N을 얻었다. 실제 차량이나 상용 제품과의 오차를 나타내는 값은 없다.

## 3. 인터페이스 시험과 한계

- **텍스트 입출력**에서 VMS가 내보낸 CSV의 2,401개 표본을 다시 읽어 원본과 대조했다. E(aₛ), E(F_z) 모두 0이다. 이 표에서 노면만 읽고 표본 사이를 선형 보간해 다시 계산하면 E(aₛ) = 0.000342069 m/s², E(F_z) = 0.271221 N이다. 중간 시각의 코사인 높이와 선형 보간 높이가 다르다.
- **공동 시뮬레이션**은 [FMPy](https://fmpy.readthedocs.io/en/latest/tutorial/) 0.3.32에서 자체 FMU의 XML과 패키지를 확인하고 실제 DLL을 불러왔다. 평지, 기본 방지턱과 접촉 손실의 세 조건에서 각 2,401개 표본을 계산했다. 같은 구간 입력 유지 방식을 적용한 CLI와의 차이 E(aₛ), E(F_z), E(zₛ), E(zᵤ)는 모두 0이었다. 두 경로가 같은 Rust 엔진을 사용하므로 인터페이스 정합성을 검증한 결과다. 외부 호스트는 0 s부터 1 ms 단위로 진행해야 한다. [신호 정의](../crates/vms-fmi2/modelDescription.xml)에 따라 노면 높이 한 개를 입력받고 출력 네 개를 반환한다. 계수 변경, 임의 간격, 상태 복원, Model Exchange는 지원하지 않는다.
- **OpenDRIVE**는 [ASAM QC의 버전 매핑](https://raw.githubusercontent.com/asam-ev/qc-opendrive/v1.0.0/qc_opendrive/schema/schema_files.py)에 따라 1.4는 1.4H, 1.6은 1.6.1 XSD로 확인했다. asam-qc-opendrive 1.0.0에서 각각 23개 중 10개 완료, 13개 버전 조건 제외, 보고된 문제 0건이었다. [독립 검사](../tools/check_road.py)가 [내보낸 32개 3차식 구간](../crates/vms-runner/src/road.rs)의 연결점 높이와 기울기를 검사했다. 10,001개 위치에서 원식 대비 높이 최대 절대 차이 E(zᵣ) = 3.85 × 10⁻⁸ m 이하였다. 외부 도구의 재표본화 오차와 접촉 계산은 검증 범위에 포함하지 않았다.
- **실행 관리**에서 입력 지문 변경, 중복 키, 저장 도중 중단, 결과 변조, 시간과 기준면 오류, 장치 미지원과 기존 파일 덮어쓰기 거부를 시험했다. 체크섬은 로컬 파일의 손상 감지를 위한 것으로 작성자 인증 수단은 아니다.
- **Windows 묶음**을 별도 한글 경로에 풀고 내부 파일별 SHA-256을 대조했다. 같은 요청 키로 실행 파일 8개를 동시에 호출한 시험에서 새 계산 1건, 실행 중 응답 7건, 생성된 실행 폴더 1개를 확인했다. 완료 후 같은 요청은 저장된 결과를 다시 읽었다. 호출 시점에 따라 일부 응답이 완료된 결과일 수 있다.

## 4. 0.1.0 시험의 재실행과 0.2.0 확인

Windows x64, Rust 1.100.1 MSVC, Python 3.11에서 확인했다. 개발용 Python 패키지는 각각 독립 환경에 설치할 수 있다. 기본 실행기에는 Python이 필요 없다. 아래 명령은 0.2.0 소스의 저장소 루트에서 사용한다. `package_fmu.py`는 기존 파일을 변경하지 않으므로 두 번째 빌드에서는 `--out`으로 새 이름을 지정하고 `check_fmu.py --fmu`에도 같은 경로를 준다.

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --locked --release -p vms-cli -p vms-fmi2
python tools/package_fmu.py --out target/vms-quarter-0.2.0-win64.fmu
python tools/check_dynamics.py target/release/vms.exe
python tools/check_fmu.py --fmu target/vms-quarter-0.2.0-win64.fmu
python tools/check_road.py
```

- 0.1.0에서 Rust 검사 55개가 통과했다. 엔진 11개, 텍스트 교환 12개, CLI 12개, FMU 19개와 노면 1개다.
- [수치 검증](../tools/check_dynamics.py)은 NumPy 1.26.4와 SciPy 1.16.3에서 실행했다. [FMU 검사](../tools/check_fmu.py)와 [OpenDRIVE 검사](../tools/check_road.py)는 위에 적은 별도 도구 버전을 사용했다.
- FMU는 실행 코드를 포함한다. 검증 스크립트는 이 작업 공간의 자체 빌드와 내용이 동일한 패키지만 불러온다. 두 상용 제품의 파일과 솔버, 실차 인증, 실시간 보장은 시험하지 않았다.
- 0.2.0에서는 1/4 차량의 독립 수치 대조가 통과했다. FMPy에서 평지, 방지턱과 접촉 상실 각각 2,401표본의 E(aₛ), E(F_z), E(zₛ), E(zᵤ)가 모두 0이었다. OpenDRIVE 1.4와 1.6은 버전별로 검사 10개가 완료되고 13개가 건너뛰어졌다. 높이의 최대 차이 E(zᵣ)는 각각 3.85 × 10⁻⁸ m 이하였다.
- 현재 Windows 묶음의 조립과 압축 해제 후 검사는 [빌드 안내](../README.md)에서 확인한다. 0.2.0의 전차량과 1/4 차량 CPU 및 GPU 비교는 [연산 검증 기록](compute.md)에 있다.
