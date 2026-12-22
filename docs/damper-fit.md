# 댐퍼 단품 측정값을 차량 입력으로 옮기기

`tools/fit_damper.py`는 댐퍼 단품 시험 CSV로 감쇠 계수를 맞추고, 바퀴 기준으로 바꿔 차량 JSON의 앞축 또는 뒤축에 넣는다. Python 표준 라이브러리만 쓴다. 계수 맞춤은 부품 시험 프로그램(소스에서는 `target/release/examples/bench.exe`, 키트에서는 `vms-components.exe`)이 한다.

## 사용법

소스 폴더와 키트 폴더에서 명령이 같다. 먼저 합성 예제로 형식을 확인한다.

```powershell
python tools/fit_damper.py --example my-damper.csv
python tools/fit_damper.py my-damper.csv --calibration-repeats 1,2 --validation-repeats 3 --motion-ratio 0.8 --axle front --template examples/full/advanced.json --out-case front.json
```

뒤축은 앞축 결과를 템플릿으로 삼아 한 번 더 실행한다.

```powershell
python tools/fit_damper.py rear-damper.csv --calibration-repeats 1,2 --validation-repeats 3 --motion-ratio 0.9 --axle rear --template front.json --out-case car.json
```

예제 CSV는 만들어 낸 값이며 실제 댐퍼가 아니다. 위 모션비도 형식을 보이기 위한 값이다.

| 옵션 | 뜻 |
|---|---|
| `--calibration-repeats` | 계수를 맞출 때 쓰는 시험 회차 |
| `--validation-repeats` | 오차 확인에만 쓰는 회차. 계수에 영향을 주지 않는다 |
| `--motion-ratio` | 댐퍼 속도 / 바퀴 상하 속도. 0.1에서 2까지 |
| `--axle` | `front` 또는 `rear` |
| `--template` | `vehicle.suspension`이 앞뒤 두 항목으로 적힌 `full-car-14@1.1.0` JSON |
| `--out-case` | 새로 만들 JSON. 이미 있는 파일이면 거부한다 |
| `--bench`, `--vms` | 두 프로그램의 위치를 직접 지정할 때만 쓴다 |

`--example`을 뺀 실행에서는 `--bench`, `--vms` 말고 모두 필수다.

## CSV

UTF-8로 저장하고, 첫 줄은 아래 두 형식 중 하나와 이름과 순서까지 똑같아야 한다. 직접 잰 값은 4열로 적으면 된다.

```text
test_repeat,speed_mps,compression_force_magnitude_N,rebound_force_magnitude_N
```

`tools/extract_components.py`가 만드는 `kuda-damper.csv`의 6열도 그대로 읽는다. 4열과 달리 신장력이 압축력보다 앞에 온다.

```text
test_repeat,source_cycle,speed_mps,rebound_force_magnitude_N,compression_force_magnitude_N,role
```

- `source_cycle`은 원래 표의 행 번호다. 1 이상의 정수이고 한 회차 안에서 겹치면 거부한다.
- `role`은 `calibration` 또는 `validation`이다. 명령에 적은 회차와 다르거나 한 회차에 두 역할이 섞이면 거부한다. 역할이 적혀 있어도 회차 옵션은 생략할 수 없다.

두 형식에 공통인 규칙은 다음과 같다.

- 속도와 힘은 댐퍼 축에서 잰 값이다. 바퀴 기준으로 미리 바꾼 값을 넣으면 모션비가 두 번 적용된다.
- 압축력과 신장력은 모두 부호 없는 크기로 적는다. 머리글은 맞는데 두 열의 숫자를 서로 바꿔 적은 경우는 찾지 못한다.
- 속도 단위는 m/s, 힘 단위는 N이다. 속도가 10 m/s를 넘거나 보정 회차의 최대 힘이 10 N보다 작으면 단위 오류로 보고 거부한다. 이 범위 안에 드는 단위 실수는 찾지 못한다.
- 한 회차에 같은 속도를 두 번 적을 수 없다.
- 보정 회차에는 서로 다른 속도가 4개 이상 있어야 한다. 저속에서 고속으로 기울기가 바뀌는 구간의 앞뒤를 모두 재야 계수가 잘 정해진다.

## 바퀴 기준 변환

압축과 신장마다 저속 기울기 cl, 고속 기울기 ch, 기울기가 바뀌는 속도 vk를 맞춘다.

```text
F(v) = v (ch + (cl - ch) / sqrt(1 + (v / vk)^2))
```

모션비를 r이라 하면 바퀴 속도가 v일 때 댐퍼 속도는 r v이고, 바퀴에서의 힘은 댐퍼 힘의 r배다. 그래서 다음과 같이 바꾼다.

```text
바퀴 cl = r^2 cl
바퀴 ch = r^2 ch
바퀴 vk = vk / r
```

예를 들어 r이 0.8이면 댐퍼의 5200 N·s/m는 바퀴에서 3328 N·s/m가 되고, 0.14 m/s는 0.175 m/s가 된다. 도구는 보정 속도마다 두 힘의 관계를 솔버로 다시 계산해 확인하며, 값을 반올림하지 않는다.

모션비는 추정하지 않는다. 현가 도면이나 실측에서 얻어 넣어야 한다. 힘에 r이 두 번 들어가므로 r이 5% 틀리면 바퀴 기울기는 약 10% 틀린다.

## 결과

새 JSON에서는 고른 축의 `compression_*`과 `rebound_*` 여섯 값만 바뀐다. 스프링, 안티롤, 스토퍼, 다른 축, 타이어는 그대로다. 템플릿의 한 객체에 같은 키가 두 번 있으면 어느 값이 맞는지 알 수 없어 거부한다. 저장 전에 `vms validate`와 `vms plan`을 통과해야 하고, 풀어 쓴 입력에서도 여섯 값만 달라졌는지 비교한다.

표준 출력은 JSON 하나다.

| 항목 | 내용 |
|---|---|
| `status` | `ok` 또는 `rejected` |
| `damper`, `wheel` | 댐퍼 축 계수와 바퀴 기준 계수 |
| `damper_axis_fit` | 압축과 신장별 오차, 직선 하나로 맞췄을 때의 오차. 모두 댐퍼 축 기준 N |
| `calibration_speed_mps` | 보정에 쓴 속도 범위(댐퍼, 바퀴) |
| `wheel_force_max_relative_difference` | 변환 전후 바퀴 힘의 최대 상대 차이 |
| `unused_repeats` | 어느 쪽에도 쓰지 않은 회차 |
| `warnings` | 계수가 한계에 닿았거나 잘 정해지지 않은 경우 등 |
| `case` | 저장한 파일, 축, `plan_hash` |

종료 코드는 성공이 0, 거부가 2다. 거부하면 `error`에 이유를 적고 차량 파일을 만들지 않는다. 경고만 있으면 파일을 만들고 0으로 끝나므로 `warnings`를 확인한다. 검증 오차에는 합격 기준이 없다. 쓸 만한지는 사용자가 판단한다.

## 한계

- 모션비는 상수 하나다. 현가 행정이나 조향에 따라 변하는 모션비는 다루지 않는다.
- 힘은 속도만의 함수다. 온도, 주파수, 행정 위치, 이력 현상은 들어가지 않는다.
- 가스 반력과 마찰력을 분리하지 않는다. CSV에 섞여 있으면 감쇠 계수에 들어간다.
- 측정 속도 밖의 힘은 식을 늘려 얻은 값이다. 차량 해석의 현가 속도가 `calibration_speed_mps`의 바퀴 범위를 넘는지 따로 확인해야 한다.
- 검증 회차가 같은 댐퍼의 반복 시험이면 반복성만 확인한다. 다른 댐퍼나 실제 차량에서의 정확도를 뜻하지 않는다.
- 부싱, 링크 유연성, 마운트의 영향은 없다.

## 시험

```powershell
python -m unittest discover -s tools -p test_fit_damper.py
```

합성 자료만 쓴다. 두 프로그램이 먼저 빌드되어 있어야 하며, 임시 파일은 `target/` 아래에 만들고 지운다.
