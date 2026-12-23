# 명령줄에서 센서 배치하기

VMS 0.6 | 코드: `crates/vms-cli/src/commands/sensors.rs` | 시험: `crates/vms-cli/tests/sensors.rs` | [배치의 근거와 가정](sensor-layouts.md) / [세션 만들기](lab-cli.md)

`vms sensors`는 `vms lab-init`이 만든 세션 파일의 센서를 하나씩 더하고, 옮기고, 고친다. 앱의 센서 배치 창과 같은 규칙을 쓴다. 입력 파일은 바꾸지 않으며, 차량, 주변 교통, 제어 설정, 운전 기록과 지도는 그대로 새 세션에 옮긴다.

## 가장 짧은 사용법

```powershell
.\vms.exe sensors add session.json radar left-mirror --out s1.json
.\vms.exe sensors edit s1.json left-mirror-radar --x 0.9 --yaw 75 --out s2.json
.\vms.exe lab s2.json
```

## 명령

`SESSION`은 세션 파일이며, `-`이면 표준 입력에서 읽는다.

| 명령 | 동작 |
|---|---|
| `vms sensors list` | 배치와 출처, 설치 위치, 센서 종류 목록 |
| `vms sensors inspect SESSION` | 세션의 센서 전체와 ACC가 쓰는 센서 |
| `vms sensors apply SESSION LAYOUT` | 모든 센서를 이름 있는 배치로 바꿈 |
| `vms sensors add SESSION KIND SPOT` | 센서 하나 추가 |
| `vms sensors place SESSION ID SPOT` | 센서를 설치 위치로 옮기고 바깥쪽을 보게 함 |
| `vms sensors edit SESSION ID [값]` | 준 값만 바꿈 |
| `vms sensors remove SESSION ID` | 센서 하나 삭제 |

- `LAYOUT`: `general`, `tesla-model-3-current`, `tesla-model-3-current-bumper`, `tesla-model-3`(구형), `hyundai-ioniq-5-drive`, `hyundai-ioniq-5-around`, `hyundai-ioniq-5-parking`
- `KIND`: `radar`, `camera`, `lidar`, `ultrasonic`
- `SPOT`: `front`, `windshield`, `roof`, `left-mirror`, `rear-right-corner` 등 22곳. 전체는 `vms sensors list`로 본다.
- `ID`: 센서 이름. 추가하면 `left-mirror-radar`처럼 정해지고, 이미 있으면 뒤에 `-2`가 붙는다.

## `edit`의 값

| 옵션 | 뜻 |
|---|---|
| `--x`, `--y`, `--z` | 무게중심에서 앞, 왼쪽, 노면에서 위로 잰 위치 [m] |
| `--yaw`, `--pitch` | 왼쪽이 양수인 좌우 방향, 아래가 양수인 상하 방향 [도] |
| `--hfov`, `--vfov` | 가로, 세로 시야각 [도] |
| `--range` | 최대 거리 [m] |
| `--period-us`, `--delay-us` | 측정 주기와 전달 지연 [µs]. 계산 간격의 배수 |
| `--kind` | 종류. 위치와 방향만 두고 나머지를 새 종류의 기본값으로 바꾼 뒤 다른 옵션을 적용 |

## 출력

- `--out 파일.json`: **새 파일**에 세션을 쓰고, 표준 출력에 요약을 낸다. 이미 있는 파일은 덮어쓰지 않는다.
- `--out` 생략 또는 `-`: 표준 출력에 세션 JSON을 내므로 다음 명령으로 이어 쓸 수 있다. 새 센서 이름과 ACC 센서 변경은 표준 오류에 `note:`로 나온다.

| 요약 항목 | 뜻 |
|---|---|
| `sensor` | 더하거나 바꾼 센서의 이름 |
| `notes` | 새 센서 이름, ACC가 따르는 센서의 변경 |
| `session_sha256` | 새 파일의 SHA-256 |
| `summary.layout` | 센서가 이름 있는 배치와 정확히 같으면 그 이름, 아니면 `null` |
| `summary.acc_sensor` | ACC가 쓰는 센서. ACC가 없으면 `null` |

## 거절하는 경우

오류가 나면 파일을 만들지 않는다.

| 경우 | `error.code` |
|---|---|
| ACC가 쓰는 센서를 삭제, 앞에서 45도 넘게 회전, 초음파로 변경 | `INVALID_INPUT` |
| ACC가 켜진 세션에 앞을 멀리 보는 센서가 없는 배치 적용 | `INVALID_INPUT` |
| 센서 12개 초과, 없는 센서 이름, 범위 밖의 값, 계산 간격의 배수가 아닌 시간 | `INVALID_INPUT` |
| 없는 배치, 종류, 위치 이름, 값이 없는 `edit` | `INVALID_ARGUMENT` |

세션이 아닌 차량 시험 파일은 받지 않는다. 먼저 `vms lab-init`으로 세션을 만든다.
