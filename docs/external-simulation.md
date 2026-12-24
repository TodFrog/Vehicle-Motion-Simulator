# Python, SUMO, CARLA 연동

2026-12-23 | 형식 `vms-traffic@1` | 코드 [tools/python/vmslink](../tools/python/vmslink) | 시험 [test_vmslink.py](../tools/python/tests/test_vmslink.py)

**외부 교통은 파일로만 들어온다.** SUMO나 CARLA의 주변 차량을 CSV로 기록하고, VMS는 그 기록을 재생한다. VMS 실행에는 Python, SUMO, CARLA가 필요 없다. 외부 프로그램과 라이브러리는 배포본에 넣지 않는다.

```text
SUMO (어댑터가 시작하고 종료)     ─┐
CARLA (사용자가 실행, 읽기만 함)  ─┴→ 교통.csv + 교통.json → VMS 시험
Python 스크립트 → vms 실행 파일 → JSON 결과, 시계열
```

## 1. Python에서 VMS 실행

Python 3.11 표준 라이브러리만 쓴다. 설치 과정은 없고 `tools/python`을 `PYTHONPATH`에 넣는다.

```powershell
$env:PYTHONPATH = "tools/python"
$env:VMS_EXE = ".\vms.exe"
```

```python
from vmslink import VmsClient

vms = VmsClient(runs_dir="runs")
case = vms.create("lane-single", vehicle="suv", speed_kmh=60)
plan = vms.plan(case)
done = vms.run(case, plan_hash=plan["plan_hash"], request_id="suv-60", wait_s=30)
trace = vms.trace(done["run_id"])
print(trace.model, max(map(abs, trace["body_ay_mps2"])))
```

| 메서드 | 동작 |
|---|---|
| `create`, `validate`, `plan`, `run`, `result` | 같은 이름의 `vms` 명령 실행. 시험은 dict 또는 파일 경로로 전달 |
| `trace` | `vms export` 결과의 SHA-256을 확인하고 신호 이름으로 읽기. 72열과 80열을 모두 지원 |
| `lab_init`, `lab` | 교통 기록을 [세션](lab-cli.md)에 넣고 실행. VMS 0.5부터. `lab(폴더, check=True)`는 저장된 결과 검사 |
| `call("명령", ...)` | 그 밖의 `vms` 명령 실행 |

- **실행 파일**: `VmsClient(exe=...)`, `VMS_EXE`, 압축을 푼 폴더의 `vms.exe` 순서로 찾는다.
- **오류**: `VmsError`에 `code`, `stage`, `path`, `retryable`, `exit_code`가 들어 있다.
- **실행 중 오류**: 같은 `request_id`를 다른 프로세스가 처리하고 있으면 `RUN_IN_PROGRESS`가 나온다. `wait_s`를 주면 같은 키로 다시 확인하므로 시험이 두 번 실행되지 않는다. `request_id`가 없거나 `retryable`이 아니면 재시도하지 않는다.
- **시간 초과**: `timeout_s`를 넘으면 `vms`를 종료한다. 해당 키의 미완성 결과는 남으므로 새 키로 실행한다.
- **모델 이름**: `Model.parse`는 `full-car-14@1.10.0`처럼 이 파일이 모르는 버전도 읽고 숫자로 비교한다.

## 2. 교통 파일 형식

`이름.csv`와 `이름.json`이 한 쌍이다.

```text
time_s,actor_id,kind,x_m,y_m,z_m,yaw_rad,world_vx_mps,world_vy_mps,length_m,width_m,height_m
```

| 항목 | 계약 |
|---|---|
| 좌표 | 오른손 전역 좌표. x는 앞, y는 왼쪽, z는 위쪽. [차량 모델](../crates/vms-vehicle/MODEL.md)과 같음 |
| 기준점 | 차체 외곽 상자의 바닥면 중심. **VMS 자차의 `x_m`, `y_m`은 무게중심**이므로 범퍼 간격 계산에 두 기준점과 차체 길이를 반영 |
| `yaw_rad` | 위에서 볼 때 반시계 방향이 양수, (-π, π] |
| 속도 | 전역 축 성분. VMS 신호 `vx_mps`는 자차 진행 방향 성분이므로 서로 다름 |
| `time_s` | 시험 시작이 0. 실제 시각(UTC)은 기록하지 않음 |
| 주기 | 고정 간격 10 ms~1 s, 표본 2개 이상, 최대 40 s |
| 차량 | 최대 16대. 등장부터 이탈까지 모든 표본에 존재. 행이 없는 시각에는 보이지 않음 |
| `actor_id` | 영문자, 숫자, `.`, `_`, `-`로 1~64자 |
| `kind` | `sedan`, `suv`, `hatchback`, `sport`, `coupe`, `minivan`, `pickup` |

JSON의 최상위 키는 아래 13개이며 모두 필수다.

```json
{"schema_version":"1.0","kind":"traffic","format":"vms-traffic@1",
 "csv":"lead.csv","csv_sha256":"(64자리)","rows":224,
 "step_us":100000,"samples":61,"actors":4,
 "frame":"world_x_forward_y_left_z_up","reference":"box_bottom_center",
 "origin":{"x_m":100.0,"y_m":-4.8,"z_m":0.0,"yaw_rad":0.0},
 "source":{"tool":"sumo","tool_version":"SUMO 1.29.0","data_origin":"synthetic"}}
```

- `origin`은 VMS 원점을 원본의 오른손 좌표로 적은 기록이다. CSV에는 이미 반영되어 있어 다시 적용하지 않는다.
- `source`에는 도구별 항목을 더 넣을 수 있다. 이 도구는 차종 대응과 난수 시작값 등을 남긴다.
- **재생**: `Traffic.at(time_s)`는 표본 사이의 위치와 속도를 선형으로, 요 각도를 최단각으로 보간한다. 양쪽 표본에 모두 있는 차량만 나오고 기록 밖은 외삽하지 않는다.
- `python -m vmslink check 이름.csv`로 형식과 SHA-256을 확인한다.

## 3. SUMO에서 가져오기

별도 가상환경에 공식 PyPI의 `eclipse-sumo`와 `traci`를 설치한다. 아래 도로와 차량은 이 저장소에서 만든 합성 예제다.

```powershell
$x = "tools/python/examples/sumo"
python -m vmslink sumo-net --nodes $x/road.nod.xml --edges $x/road.edg.xml --out road.net.xml
python -m vmslink sumo --net road.net.xml --routes $x/traffic.rou.xml --duration-s 6 `
  --origin=100,-4.8,0,0 --kind lead_car=sedan --kind tall_car=suv --kind work_truck=pickup --out lead.csv
python tools/python/examples/lead_gap.py --traffic lead.csv
```

`lead`는 0 s에 원점의 10 m 앞에서 30 km/h로 출발한다. 같은 속도로 출발하는 VMS 세단과의 범퍼 간격은 VMS 0.4.0에서 6초 동안 5.50 m에서 7.21 m로 늘었다. VMS 차량이 구름 저항으로 느려지기 때문이다.

- **연결 범위**: 어댑터가 새로 시작한 SUMO만 읽고, 끝나면 종료한다. 실행 중인 SUMO에는 연결하지 않으며 차량 명령도 보내지 않는다.
- **좌표 변환**: SUMO의 앞 범퍼 위치와 나침반 각도(북쪽 0, 시계 방향)를 상자 중심과 반시계 각도로 바꾼다.
- **시각**: TraCI의 `getTime()`은 방금 계산한 상태보다 한 간격 뒤를 가리킨다. 기록 시각은 SUMO의 FCD 출력과 같게 맞춘다.
- **속도**: 차체 중심의 위치 변화로 구한다. 차로 변경 중에는 SUMO의 `speed`가 차체 방향이 아니라 차로 방향이기 때문이다. 차량이 처음 나타난 표본만 `speed`와 차체 방향을 쓴다.
- **차로 변경**: SUMO의 기본값은 한 간격에 옆 차로로 이동하는 것이므로, 3 s에 걸쳐 이동하도록 설정한다.
- **차종**: `--kind 원본형식=차종`으로 직접 정한다. 이름이나 크기로 추정하지 않는다.
- **거절**: 순간이동, 속도로 설명되지 않는 위치 변화, 중간 공백, 16대 초과. 일부 차량만 쓰려면 `--only`나 `--exclude`를 쓴다.

## 4. CARLA에서 가져오기

```powershell
python -m vmslink carla --host 127.0.0.1 --port 2000 --duration-s 6 `
  --origin=X,Y,Z,YAW_DEG --kind vehicle.tesla.model3=sedan --out carla.csv
```

- **읽기 전용**: 차량 생성, 조종, 시간 전진, 설정 변경을 하지 않는다. 다른 클라이언트가 동기 모드와 고정 간격(`fixed_delta_seconds`)으로 세계를 진행시키고 있어야 한다.
- **주소**: 같은 컴퓨터의 루프백 주소만 받으며 주소와 포트에 기본값이 없다.
- **좌표 변환**: CARLA는 왼손 좌표계다. y와 요 각도의 부호를 바꾸고, 차량 원점에서 경계 상자 바닥 중심으로 옮긴다. `--origin`도 부호를 바꾼 뒤의 값(y는 왼쪽, 각도는 반시계)으로 적는다.
- **식별자**: `carla-번호`로 기록한다. 자차는 `--exclude carla-번호`로 뺀다.
- **누락**: 프레임이 하나라도 빠지거나 간격이 바뀌면 파일을 만들지 않는다.
- **Python 버전**: CARLA 0.9.15의 Windows 배포본에는 Python 3.7용 패키지가 들어 있다. 기록 명령은 3.7에서도 실행된다.

## 5. 확인한 범위

| 대상 | 2026-12-23에 확인한 내용 |
|---|---|
| VMS 0.4.0 (실제 실행) | `create`부터 `trace`까지 전체 경로, 구조화된 오류, 잠긴 키의 `RUN_IN_PROGRESS`와 대기, 여섯 프로세스가 같은 키로 요청했을 때 한 번만 실행 |
| VMS 0.5.0 | 최종 CLI와 Python 연동 시험 19건 통과. 6초 교통 기록을 `lab-init`과 `lab`으로 재생하고 저장한 결과를 다시 검사했다. SUMO에서는 감지 216건, 최소 범퍼 간격 5.55 m, CARLA에서는 ACC를 켜고 감지 238건, 최소 범퍼 간격 5.94 m였다. 차량과 설정이 달라 두 수치를 성능 비교에 쓰지 않는다. |
| SUMO 1.29.0 (실제 실행) | 9초, 차량 4대의 위치와 각도를 SUMO가 직접 쓴 FCD 파일과 비교해 소수 넷째 자리까지 일치. 같은 조건의 반복 기록 일치 |
| CARLA 0.9.15 (전용 로컬 서버, 1회) | Town10HD_Opt의 직선 도로, 차량 2대, 50 ms 간격 121표본. 시간을 진행시킨 클라이언트가 따로 저장한 값과 위치, 속도, 각도 일치. VMS 0.4.0 주행에서 앞차를 121표본 모두 감지 |
| CARLA 거절 조건 | 스텁으로만 시험. 외부 주소, 비동기 모드, 프레임 누락, 간격 변경 |

CARLA의 경사로, 곡선 도로, 기록 도중의 차량 생성과 이탈은 시험하지 않았다. CARLA 속도는 서버가 알려 준 값 그대로다. 등속 모드로 움직인 이 시험에서는 위치 변화가 8.33 m/s, 서버의 속도가 8.15 m/s로 약 2% 달랐다. 차간 거리의 변화율을 정밀하게 볼 때는 위치를 기준으로 한다.

시험은 다음과 같이 다시 실행한다. `VMS_EXE`나 SUMO 패키지가 없으면 해당 시험을 건너뛴다.

```powershell
python -m unittest discover -s tools/python/tests
```

## 6. 한계

- **일방향 재생**: 주변 차량은 VMS 자차에 반응하지 않는다. 자차가 끼어들어도 피하거나 멈추지 않으므로 상호작용 시험에 쓸 수 없다.
- **평면 자세**: 요 각도만 기록한다. 경사로의 피치와 롤은 없으며, 경사에서는 상자 중심 높이에 오차가 생긴다.
- **도로 별도**: 교통 파일은 도로 형상이나 노면을 옮기지 않는다. 원점과 방향을 사용자가 맞춰야 한다.
- **합성 자료**: SUMO와 CARLA의 움직임은 실제 교통 측정값이 아니다.

## 7. 후속 연동 항목

| 항목 | 먼저 정할 것 |
|---|---|
| 자차와 주변 차량의 상호작용 | 두 프로그램의 시간 전진 순서, 자차 상태 전달, 재현 방법 |
| SUMO FCD 파일 읽기 | 차량 크기가 없는 파일의 처리 |
| 도로 가져오기(OpenDRIVE, SUMO net) | 곡선 도로 지원 범위와 VMS 노면 좌표의 대응 |
| 경사로의 피치와 롤 | 형식 `vms-traffic@2`의 열과 부호 |
| 실차 또는 제어기 연결 | 현재 범위 밖. 안전 절차와 송신 권한을 별도로 결정 |
