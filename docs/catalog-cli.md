# 명령줄에서 차량과 주행 시험 고르기

VMS 0.6.0 | 기본 모델 `full-car-14@1.2.0` | 공기저항 포함 `full-car-14@1.3.0` | 아이오닉 5 `full-car-14@1.4.0` | [차량 계산식](../crates/vms-vehicle/CATALOG.md) / [입력 파형](../crates/vms-vehicle/WAVES.md)

`vms catalog`로 고를 수 있는 항목을 확인하고, `vms create`로 시험 파일을 만들고, `vms run`으로 실행한다. 데스크톱 앱과 같은 차량 목록, 시나리오와 JSON을 사용한다. 네트워크와 화면은 필요 없다.

## 가장 짧은 사용법

```powershell
.\vms.exe catalog --json
.\vms.exe create --scenario lane-single --vehicle suv --ride firm --out suv.json --json
.\vms.exe run suv.json --json
```

파일을 만들지 않고 바로 이어서 실행할 수도 있다. `--out`이 없거나 `--out -`이면 표준 출력에는 시험 JSON만 나온다.

```powershell
.\vms.exe create --scenario bump-both --json | .\vms.exe plan - --json
.\vms.exe create --scenario bump-both --json | .\vms.exe run - --json
```

`plan`은 실행 없이 입력을 확인한다. `run`은 결과를 `runs` 폴더에 저장하고 `run_id`를 돌려준다. 저장 위치는 `--runs-dir`로 바꾼다.

## 고를 수 있는 항목

| 옵션 | 값 | 생략하면 |
|---|---|---|
| `--scenario` | `catalog`의 `scenarios[].id` | 필수 |
| `--vehicle` | `sedan`, `suv`, `hatchback`, `sport`, `coupe`, `minivan`, `pickup`, [`ioniq5`](ioniq5.md) | `sedan` |
| `--ride` | `soft`, `balanced`, `firm` | 차종 권장값 |
| `--front-suspension` | `mac_pherson`, `double_wishbone`, `multi_link` | 차종 권장값 |
| `--rear-suspension` | 위 세 가지와 `torsion_beam`, `leaf_axle` | 차종 권장값 |
| `--power` | `gasoline`, `diesel`, `electric`, `hybrid` | 차종 권장값 |
| `--drive` | `front`, `rear`, `all` | 차종 권장값 |
| `--aero` | `on`, `off` | `off`. `ioniq5`는 `on` |
| `--cd` | 공기저항 계수 Cᴅ, 0~2 | 차종 권장값 |
| `--front-area-m2` | 정면 투영 면적 A [m²], 0.1~10 | 차종 권장값 |
| `--density-kg-m3` | 공기 밀도 ρ [kg/m³], 0.1~2 | 1.225 |
| `--speed-kmh` | 초기 속도 [km/h] | 시나리오 권장값 |
| `--duration-s` | 시험 시간 [s] | 시나리오 권장값 |
| `--step-us` | 계산 및 출력 간격, 1~1000 µs | 1000 |
| `--method` | `ros2w`, `rk4` | `ros2w` |
| `--seed` | 노면 난수의 시작값 | 42 |

시험 시간은 계산 간격의 정수배이고 40,000스텝 이하여야 한다. 간격이 1000 µs이면 최대 40 s, 100 µs이면 최대 4 s다.

**직접 적은 값은 바꾸지 않는다.** 시나리오는 노면, 조향과 가감속 입력, 시험 이름만 정한다. 적은 조건으로 계산할 수 없으면 값을 조정하지 않고 오류를 돌려준다.

`catalog` 응답에는 차종별 권장 장비(`vehicles[].recommended`), 현가장치를 쓸 수 있는 축(`suspensions[].axles`), 시나리오별 권장 속도와 시간(`scenarios[].recommended`), 먼저 볼 결과(`scenarios[].watch`)가 들어 있다.

## 공기저항을 포함한 시험

`--aero on`을 지정하면 차종별 합성값을 사용한다. 예를 들어 SUV의 기본값은 공기저항 계수 Cᴅ = 0.34, 정면 투영 면적 A = 2.65 m², 공기 밀도 ρ = 1.225 kg/m³다. 아래 명령은 Cᴅ만 0.30으로 바꾼다.

```powershell
.\vms.exe create --scenario lane-single --vehicle suv --aero on --cd 0.30 --out drag.json --json
.\vms.exe plan drag.json --json
.\vms.exe sweep drag.json --axis /vehicle/aero/cd=0,0.30,0.34 --backend cpu --json
```

무풍 상태에서 차체 종방향 속도 vₓ [m/s]에 따른 힘 Fₓ = −½ρ Cᴅ A vₓ |vₓ| [N]을 차체 무게중심에 적용한다. 위 조건으로 20 m/s에서 전진할 때 Fₓ는 약 −195 N이다. 측풍이나 양력은 계산하지 않는다.

- `catalog --json`의 `vehicles[].aero`에서 각 차종의 수치를, `aero.overrides`에서 허용 범위를 확인한다. 세 수치 중 하나만 바꿀 수도 있다. 시험 파일의 `vehicle.aero`와 저장 응답의 `summary.aero`에는 적용한 세 수치를 모두 기록한다.
- 일곱 차종에서 `--aero`를 생략하거나 `off`를 선택하면 1.2.0 입력을 유지한다. 이때 저항 수치 옵션을 주면 `INVALID_INPUT`으로 거부한다. `--aero on --cd 0`은 1.3.0 형식을 유지하면서 공기저항만 0으로 만드는 비교 조건이다.
- JSON을 직접 작성할 때는 [예제](../examples/full/aero.json)처럼 `vehicle.aero`에 `cd`, `front_area_m2`, `density_kg_m3`를 모두 넣는다. `vms schema request --model full-car-14@1.3.0`으로 입력 형식을 확인한다.

## 파일로 저장했을 때의 응답

`--out`은 새 파일만 만든다. 같은 이름의 파일이 있으면 원본을 그대로 두고 `ALREADY_EXISTS`로 끝난다. 파일은 전체 입력 검사를 통과한 뒤에만 쓴다.

```json
{"schema_version":"1.0","kind":"create","status":"created","file":"suv.json",
 "case_id":"lane-single","model":"full-car-14@1.2.0","plan_hash":"(64자리)",
 "summary":{"scenario":"lane-single","design":{"kind":"suv","...":"..."},
  "speed_kmh":80.0,"duration_s":6.0,"step_us":1000,"samples":6001,"method":"ros2w","seed":42}}
```

`plan_hash`는 같은 프로그램 버전의 `vms plan`이 계산하는 값과 같다. `vms run suv.json --plan-hash 값`으로 실행하면 파일이 바뀌었을 때 실행을 거부한다.

## 여러 조건 비교

만든 파일의 숫자 항목을 축으로 지정한다.

```powershell
.\vms.exe create --scenario brake-hard --out brake.json --json
.\vms.exe sweep brake.json --axis /controls/brake_nm=400:1200:5 --backend cpu --out brake-grid.json --json
```

- 배치 시험은 `ros2w`만 지원한다. 노면 프로필을 쓰는 시험에서는 `/road/` 항목을 축으로 쓸 수 없다.
- **배치에서 속도나 차량 수치를 바꿔도 조향과 제동의 크기는 다시 계산되지 않는다.** 시나리오는 `create`를 실행할 때의 차량과 속도로 입력 크기와 노면 길이를 정한다. 속도에 맞춘 입력으로 비교하려면 속도마다 `create`를 실행한다.
- 차종이나 현가장치처럼 이름으로 고르는 항목은 축이 될 수 없다. 조합마다 파일을 만든다.

## AI 에이전트가 사용하는 순서

1. `vms catalog --json`에서 `id`를 읽는다. 목록을 코드에 고정하지 않는다.
2. `vms create ... --out 새파일 --json`을 실행하고 종료 코드와 `status`를 확인한다.
3. `vms run 새파일 --plan-hash 값 --json`을 실행하고 `run_id`와 `summary`를 읽는다.
4. 시계열이 필요하면 `vms export RUN_ID --out 새파일.csv --json`을 쓴다.

입력 형식은 `vms schema request --model full-car-14@1.2.0`, 출력 신호 이름은 `vms models list`에서 확인한다.

| 종료 코드 | `error.code` | 처리 |
|---|---|---|
| 2 | `UNKNOWN_SCENARIO` | 오류 문장에 적힌 `id` 중에서 고른다. |
| 2 | `INVALID_ARGUMENT` | 옵션 이름과 값을 확인한다. `error.message`에 허용값이 있다. |
| 2 | `INVALID_INPUT` | `error.path`가 가리키는 조건을 고친다. |
| 3 | `ALREADY_EXISTS` | 다른 파일 이름을 쓴다. |
| 6 | `IO_ERROR` | 폴더와 쓰기 권한을 확인한다. |

## 결과를 해석할 때의 한계

- **합성 예시**: 차량 제원, 타이어 계수와 동력 성능은 차종을 대표하도록 만든 값이다. 특정 차량의 측정값이 아니며, 실차와의 일치는 확인하지 않았다.
- **미리 정한 입력**: 조향, 가속, 제동은 시간에 따라 정해져 있다. 경로를 따라가는 운전자, ABS, 차체 자세 제어와 외부 제어기는 `create`에 없다. 차로 변경에서 차가 목표 위치에 도달한다는 보장도 없다.
- **인증 시험 아님**: 이름이 비슷한 표준 시험의 절차와 합격 기준을 구현한 것이 아니다.
- **현가장치 형식**: 강성, 감쇠, 질량과 움직임 범위의 차이로 표현한다. 링크의 실제 형상과 바퀴 정렬 변화는 계산하지 않는다.
- **RK4 제한**: 타이어 반응이 빠른 고속 또는 저마찰 조건에서 `rk4`는 거절될 수 있다. 기본 `ros2w`를 쓰거나 속도를 낮춘다. 기본 세단의 `lane-single`은 60 km/h에서 통과하고 70 km/h에서 거절된다. 간격을 50 µs보다 줄여도 통과할 수 있지만, 스텝 수 제한 때문에 시험 시간이 짧아져 조향이나 제동이 끝나기 전에 멈출 수 있다. 자동으로 다른 방법으로 바꾸지 않는다.
