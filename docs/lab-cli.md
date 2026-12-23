# 명령줄에서 주변 차량과 제어 주기 시험하기

VMS 0.6.0 | [센서와 주변 차량](virtual-sensors.md) / [제어 주기와 운전자 기록](controller.md) / [외부 교통 기록](external-simulation.md)

`vms lab-init`은 차량 시험 파일에 주변 차량, 센서와 제어 설정을 더해 **세션 파일 하나**로 만든다. `vms lab`은 그 파일을 CPU 배정밀도(f64)로 실행한다. 교통 기록과 운전자 기록도 세션에 들어가므로 실행할 때 원본 CSV가 필요 없다.

## 가장 짧은 사용법

```powershell
.\vms.exe create --scenario bump-both --speed-kmh 50 --duration-s 15 --out case.json --json
.\vms.exe lab-init case.json --scene brake --acc --out session.json --json
.\vms.exe lab session.json --json
```

준비된 예제는 `vms lab examples/lab/follow.json --json`으로 바로 실행한다. 평평한 길에서 50 km/h로 앞차를 따라가는 15초 시험이다.

## 세션 만들기

`vms lab-init CASE [옵션]`. `CASE`는 전차량 시험 파일이며 `-`이면 표준 입력에서 읽는다.

| 옵션 | 뜻 | 생략하면 |
|---|---|---|
| `--scene follow` / `brake` / `cut-in` | 앞차 따라가기 / 앞차 급제동 / 끼어들기. 시험 속도에 맞춰 배치 | 주변 차량 없음 |
| `--traffic 파일.csv` | `vms-traffic@1` 기록. `--scene`과 함께 쓸 수 없음 | 주변 차량 없음 |
| `--sensors N` | 권장 위치의 센서 0~12개. 첫 번째는 앞 레이더 | 주변 차량이나 `--acc`가 있으면 1, 없으면 0 |
| `--layout 이름` | [실차 참고 배치](sensor-layouts.md)의 센서. `--sensors`와 함께 쓸 수 없음 | `--sensors`를 따름 |
| `--map 파일.json` | [`vms map`](map-cli.md)으로 만든 지도. 세션에 함께 저장 | 지도 없음 |
| `--route 도로` | `--map`의 도로 ID. 그 도로를 출발 위치와 방향으로 삼고 중심선을 따라 조향. 구동과 제동은 유지. `--driver`와 함께 쓸 수 없음 | 시험의 조향 사용 |
| `--reverse` | `--route`의 양방향 도로를 끝점에서 거꾸로 따라감 | 첫 점에서 출발 |
| `--acc` | 예제 앞차 추종 제어. 목표 속도는 시험의 초기 속도 | 사용 안 함 |
| `--ecu-period-us` | 명령 계산 주기 [µs] | 20000 |
| `--delay-us` | 계산부터 적용까지의 지연 [µs] | 1000 |
| `--deadline-us` | 허용 지연 [µs] | 주기와 같음 |
| `--driver 파일.csv` | 조향과 페달 기록. `--acc`와 함께 쓸 수 없음 | 시나리오 입력 사용 |
| `--vehicle-label 이름` | 차량에 표시할 이름. 물리 수치는 바꾸지 않음 | 없음 |
| `--out 파일.json` | 새 세션 파일 | 표준 출력에 세션 JSON |

- 제어 주기 옵션을 하나라도 쓰면 주기 모의가 켜진다. 모두 생략하면 계산 간격마다 명령을 바로 적용한다.
- **속도와 시험 시간은 바꾸지 않는다.** 장면의 권장 시간(`follow` 15초, `brake`와 `cut-in` 25초)보다 짧거나 교통 기록이 먼저 끝나면 `notes`로 알려 준다. 세션을 표준 출력으로 내보낼 때는 같은 안내가 표준 오류에 나온다.
- 조건이 서로 맞지 않으면 값을 고치지 않고 거절한다. 예: `--acc --sensors 0`, 계산 간격의 정수배가 아닌 주기.

## 실행과 확인

| 명령 | 동작 | `status` |
|---|---|---|
| `vms lab session.json` | 계산하고 새 폴더에 저장 | `succeeded` |
| `vms lab session.json --check` | 계산 없이 세션 검사 | `valid` |
| `vms lab runs\lab-... --check` | 저장된 결과의 무결성 검사 | `intact` |

실행할 때마다 `--runs-dir`(기본 `runs`) 아래에 `lab-`으로 시작하는 새 폴더를 만든다. 기존 결과를 덮어쓰지 않는다.

| 응답 항목 | 뜻 |
|---|---|
| `run_dir` | 결과 폴더 |
| `backend`, `precision` | 항상 `cpu`, `f64` |
| `stats` | 명령 계산과 적용 횟수, 마감 초과, 센서 전달과 감지 횟수, 최소 범퍼 간격 [m], 최소 충돌 예상 시간 [s], 차체가 겹친 시점 수 |
| `warnings` | 해석 전에 확인할 점. 계산이 끝났어도 비어 있지 않을 수 있음 |
| `timing` | 이 컴퓨터에서 걸린 시간. 모의 결과와 마감 판정에는 영향 없음 |
| `summary.plan_hash` | 차량 시험 부분의 해시. `vms plan`과 같음 |
| `summary.session_sha256` | 공백을 정리한 세션 전체의 해시. 파일 자체의 해시와 다를 수 있음 |

결과 폴더의 파일은 다음과 같다. `manifest.sha256`이 마지막에 기록되므로 이 파일이 없으면 끝나지 않은 결과다.

| 파일 | 내용 |
|---|---|
| `session.json` | 실행에 쓴 입력 전체. 다시 `vms lab`에 넣을 수 있음 |
| `signals.csv` | 차량 시계열. `vms run`과 같은 열 |
| `frames.jsonl` | 시점별 주변 차량, 센서 결과, 적용한 명령 |
| `stats.json` | 통계, 경고, 계산 시간 |
| `manifest.json` | 버전과 위 파일들의 SHA-256 |

SHA-256은 실수로 바뀌거나 잘린 파일을 찾는다. 모든 파일을 일부러 다시 쓴 경우까지 막지는 않는다.

## 외부 교통 기록 사용

```powershell
.\vms.exe lab-init case.json --traffic lead.csv --sensors 1 --out lead-session.json --json
.\vms.exe lab lead-session.json --json
```

Python에서는 `vms.lab_init(case, traffic="lead.csv", sensors=1)`과 `vms.lab(session)`을 쓴다. 전체 예제는 [lab_traffic.py](../tools/python/examples/lab_traffic.py)다.

2026-12-23에 실제 기록 두 개를 6초, 30 km/h 시험에 재생했다. 값은 VMS 0.5.0 개발 빌드의 결과다.

| 기록 | 설정 | 센서 전달 | 감지 | 최소 간격 |
|---|---|---|---|---|
| SUMO 1.29.0, 4대 | 레이더 1개 | 119회 | 216건 | 5.55 m |
| CARLA 0.9.15, 2대 | 레이더 1개, ACC | 119회 | 238건 | 5.94 m |

예제 `lead_gap.py`의 간격은 이보다 약 5 cm 작다. 그 예제는 앞뒤 오버행이 같다고 가정하고, `lab`은 차종의 앞 오버행을 쓰기 때문이다.

## 오류

| 종료 코드 | `error.code` | 처리 |
|---|---|---|
| 2 | `INVALID_ARGUMENT` | 함께 쓸 수 없는 옵션이나 허용값 확인. 결과 폴더에는 `--check` 필요 |
| 2 | `INVALID_INPUT` | 메시지와 `error.path`가 가리키는 조건 수정 |
| 3 | `ALREADY_EXISTS` | 다른 `--out` 이름 사용 |
| 5 | `MODEL_RANGE` | 계산이 모델 범위를 벗어남. 결과 폴더를 만들지 않음 |
| 6 | `INTEGRITY_ERROR` | 결과 파일이 바뀌었거나 없음. 0.5.0과 0.6.0이 아닌 버전의 결과도 거절 |
| 6 | `IO_ERROR` | 입력 파일, 폴더와 쓰기 권한 확인. 저장 도중 실패하면 미완성 폴더가 남을 수 있음 |

## 한계

- 주변 차량은 정해진 대로 움직이며 자차에 반응하지 않는다. 차체가 겹쳐도 충돌력을 계산하지 않는다.
- 센서와 ACC 값은 합성 예시다. 특정 제품의 성능이 아니다.
- 제어 주기는 모의 시간이다. 실제 제어기의 실시간 성능이나 마감 준수를 뜻하지 않는다.
- `lab`은 한 번에 시험 하나를 CPU로 계산한다. GPU 배치 시험(`sweep`)에는 세션을 넣을 수 없다.
- VMS 0.4는 세션 파일을 거절한다. 0.4의 `vms run` 결과는 0.5의 `vms result`로 읽을 수 있다.
