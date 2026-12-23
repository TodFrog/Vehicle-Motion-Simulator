# 명령줄에서 지도 준비하기

`vms map`은 로컬 파일만 사용한다. 각 명령은 JSON 한 건을 출력한다. 지도 파일은 [지도 형식](map-format.md)을 따르며 [편집창](map-editor.md)에서 그대로 다시 열 수 있다.

## 예제로 시작하기

다음 명령은 교차로와 곡선, 고정 장애물 두 개가 있는 지도를 만들고 도로별 ID, 길이, 점 수, 폭과 차로 수를 조회한다.

```powershell
vms map sample --out junction.json
vms map inspect junction.json
```

`--out`을 생략하거나 `--out -`를 사용하면 지도 자체가 표준 출력으로 나온다. 출력 경로를 지정하면 새 파일을 만들고 표준 출력으로 파일명, SHA-256 해시와 요약을 내보낸다. 기존 파일을 덮어쓰려 하면 종료 코드 3과 `ALREADY_EXISTS`를 돌려준다. 지도 JSON이나 OSM 파일 경로 대신 `-`를 넣으면 표준 입력에서 읽는다. 지도 JSON은 32 MiB, OSM은 64 MiB까지다.

## OSM XML 또는 Overpass JSON 변환

```powershell
vms map import district.osm --out roads.json
vms map inspect roads.json
```

자동 원점은 첫 유효 도로의 진행 방향 첫 점이다. `summary.osm`에서 출처, 제외된 도로 수와 추정 폭, 추정 차로 수를 확인한다. `roads`의 `id`가 편집과 주행 시험에 쓰는 도로 식별자다.

구역 안의 특정 위치를 출발점으로 쓰려면 도 단위의 위도와 경도를 함께 지정한다. 다음 예시는 서울 인근의 가상 기준점이므로 실제 파일에 맞게 바꾼다. 방위각은 진북에서 시계 방향이고 두 좌표만 입력하면 0°다.

```powershell
vms map import district.json --lat 37.5 --lon 127.0 --heading-deg 90 --out east.json
vms map to-local east.json --lat 37.5 --lon 127.001
vms map to-geo east.json --x 10 --y -2
```

`to-local`은 전방 거리 `x_m`과 좌측 거리 `y_m`을, `to-geo`는 `lat_deg`와 `lon_deg`를 출력한다. 위경도 원점이 없는 수동 지도에서는 좌표 변환을 할 수 없다.

## 출발점 정렬과 고정 장애물 편집

```powershell
vms map align junction.json --road main --point 1 --out start.json
vms map add-obstacle start.json --id parked --kind car --x 16 --y -2 --yaw-deg 0 --length-m 4.7 --width-m 1.8 --height-m 1.5 --out parked.json
vms map inspect parked.json
vms map remove-obstacle parked.json --id parked --out cleared.json
```

- `align`은 지정한 도로의 중심점을 원점으로 옮겨 모든 도로와 장애물을 함께 정렬한다. `--point` 번호는 1부터 센다. 생략하면 첫 점을 사용하고 `--reverse`에서는 마지막 점을 사용한다. 정렬 자체는 경로 추종을 켜지 않는다.
- 장애물은 `box`, `car`, `cone`, `barrier`, `pedestrian` 중에서 선택한다. `--x`, `--y`는 밑면 중심의 위치다. `--yaw-deg`는 지도 전방에서 반시계 방향이며 기본값은 0°다. 치수는 m 단위이며 생략한 치수는 종류별 기본값을 사용한다.
- `--id`는 지도 안에서 고유해야 한다. `remove-obstacle`은 ID가 일치하는 장애물 한 개만 지운다. 편집할 때마다 출력 파일을 새로 지정한다.

## 시험 설정에 지도 넣기

```powershell
vms create --scenario bump-both --speed-kmh 50 --duration-s 2 --out case.json
vms lab-init case.json --map parked.json --route main --out trial.json
vms lab trial.json --check
```

위 명령은 지도와 주행 조건을 묶고 파일을 검증한다. 시뮬레이션은 실행하지 않는다. 마지막 출력에서 `summary.map`에 도로 2개와 장애물 3개, `summary.follow_route.road_id`에 `main`이 표시된다. `--route`는 도로의 진행 방향 첫 점에 지도를 정렬하고 해당 도로의 중심선을 따라 조향한다. 양방향 도로에서 반대로 출발하려면 `--reverse`를 함께 준다. 지도 좌표계와 기존 조향 입력을 유지하려면 `--route`를 생략한다.

## 경로 추종 명령과 결과 해석

기록된 운전자 입력과 경로 추종은 같이 사용할 수 없다. 경로 추종은 차량 상태를 직접 위치시키지 않고 앞바퀴 두 개에 같은 조향각을 명령한다. 뒷바퀴 조향 명령은 0이다.

1. 매 시뮬레이션 시각에 차량 중심을 현재 선분 위에 투영한다. 일반 굽힘에서는 인접 선분으로만 순서대로 이동한다. 다음 선분이 차량 전방과 반대 방향이면 전환하지 않는다. 도로 방향이 90°보다 크게 꺾이면 현재 구간의 끝을 지나기 전에도 전환하지 않는다. 이 규칙은 헤어핀에서 가까운 복귀 구간으로 건너뛰는 현상을 줄인다. 코너를 크게 가로지른 차량을 새 구간으로 자동 복귀시키지는 않는다.
2. 제어 시각마다 차량 종방향 속도 v [m/s]에 따라 투영 위치에서 3 m + 0.45 s × v 앞의 경로점을 선택한다. 끝을 넘어선 목표점은 마지막 구간의 연장선 위에 둔다. 후륜축에서 본 목표점의 전방 거리 a [m], 좌측 거리 b [m], 축간거리 L [m]로 순수 추종(Pure Pursuit) 목표각 atan2(2 L b, a² + b²)를 구한다. a가 0 이하로 바뀌어도 같은 식을 사용하고 후방 목표 경고를 남긴다.
3. 목표각의 절댓값은 30°와 atan2(6 m/s² × L, v²) 중 작은 값으로 제한한다. 6 m/s²는 기하학적 조향 요구를 조절하는 설정값이다. 실제 횡가속도나 타이어 접지력이 이 범위 안에 든다는 보장은 없다. 앞바퀴 명령은 0°에서 시작해 초당 60°, 한 번에 3°까지만 바뀐다. 속도에 따른 목표각 한도가 작아져도 명령 변화율 제한을 적용한다.
4. ECU를 설정하면 명령 계산 주기에만 명령을 바꾸고, 설정한 지연 뒤에 적용한다. 예를 들어 주기 20 ms이면 갱신당 최대 1.2°가 바뀐다. ECU가 없을 때는 시뮬레이션 간격을 사용한다. `tracking.steering_rad`는 지연 전 최근 명령, `commands.steer_rad`는 해당 시각의 적용 명령이다.
5. 후진하거나 마지막 구간의 끝을 가로지르는 직선을 통과하면 목표각을 0°로 두고 같은 변화율 제한을 적용한다. 종료 후에는 경로 추종을 재개하지 않는다. 기존 종방향 제어는 유지한다. `route_end_us`는 마지막 구간의 끝을 통과한 시각이다. 도로 폭 밖에서 통과한 경우 별도 경고가 남는다.

`max_abs_offset_m`은 종료 전 차량 중심과 현재 유한 선분 사이의 최대 거리다. `first_road_departure_us`는 이 거리가 도로 폭의 절반보다 처음 커진 시각이다. 차량 전체의 경계나 충돌 여부는 이 거리만으로 판정할 수 없다.

합성 회귀시험 `crates/vms-lab/tests/driving_map.rs`에서 IONIQ 5 모델, 평탄 노면, 폭 7 m, 점 (0, 0) → (16, 0) → (16, 14) m, 계산 간격 1 ms, 제어 주기 20 ms, 지연 0 ms로 다음 값을 얻었다. 속도는 시작 시점 값이며 측정값은 이 시뮬레이션에 한정된다.

| 초기 속도 [km/h] | 시험 시간 [s] | 최대 거리 [m] | 첫 이탈 [s] | 끝 통과 [s] |
|---:|---:|---:|---:|---:|
| 18 | 8 | 1.223 | 없음 | 6.625 |
| 36 | 6 | 8.920 | 2.077 | 3.426 |
| 90 | 3 | 47.945 | 0.785 | 2.702 |

조향 제한을 추가하기 전 같은 시험의 최대 거리는 각각 1.223 m, 4.470 m, 36.939 m였다. 급격한 명령 변화는 줄었지만 고속 직각 코너에서는 편차가 커졌다. 같은 속도에서 더 완만한 경로를 사용하거나 시험 속도를 낮추고 이탈 여부를 다시 확인한다.
