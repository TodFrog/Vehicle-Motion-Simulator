# 시간에 따른 제어 입력과 좌우 마찰

`Controls::program`의 수식과 연산 순서의 계약이다. CPU 구현은 `src/wave.rs`이고 다른 계산 장치는 이 문서를 따른다. `program`이 없으면 [MODEL.md](MODEL.md)의 기존 상승 곡선 하나를 쓰며 결과는 비트 단위로 같다.

파형은 −1에서 1 사이의 값을 내고 크기는 `Controls`의 기존 항목이 정한다. 그래서 크기에 대한 기존 범위와 안정성 검사가 그대로 유효하다. 정해진 입력을 재생할 뿐 경로나 속도를 따라가는 제어는 아니다.

## JSON

```json
"controls": {
  "front_steer_deg": 1.5,
  "brake_nm": 1400,
  "program": {
    "steer_wave": { "shape": "sine", "start_s": 0.5, "frequency_hz": 0.4, "cycles": 1 },
    "brake_wave": { "shape": "ramp", "start_s": 2.0, "rise_s": 0.2 },
    "rear_brake_ratio": 0.43,
    "grip": [1.0, 0.4]
  }
}
```

| 항목 | 뜻 | 기본값 | 범위 |
|---|---|---|---|
| `steer_wave` | 앞뒤 조향각에 곱하는 파형 | 기존 상승 곡선 | |
| `drive_wave` | 구동 토크 또는 `pedal`에 곱하는 파형 | 기존 상승 곡선 | `pedal` 사용 시 0 이상 |
| `brake_wave` | `brake_nm`에 곱하는 파형 | 기존 상승 곡선 | 0 이상 |
| `rear_brake_ratio` | 앞바퀴에 대한 뒷바퀴 제동 토크의 비 | 1 | 0–1 |
| `pedal` | 가속 페달 최댓값. 양수면 `Params::design`의 구동계를 쓴다 | 0 | 0–1 |
| `grip` | 왼쪽과 오른쪽 바퀴의 마찰 배율. `mu`에 곱한다 | [1, 1] | 0.1–1 |
| `grip_after` | 바뀐 뒤의 배율 `grip`과 전환 시각 `start_s`, `rise_s` | 없음 | 위와 같음 |

파형이 없는 항목은 `Controls`의 `start_s`, `ramp_s`를 쓴다. 생략은 허용하고 `null`과 모르는 이름은 거부한다. `mu`와 가장 작은 배율의 곱은 0.05 이상이어야 한다. `pedal`은 `design`이 있어야 하고 직접 구동 토크와 함께 쓸 수 없다.

## 파형

S(x) = u²(3 − 2u), u = clamp(x, 0, 1). τ = t − `start_s`. 표에 적은 구간 밖의 값은 0이고, `ramp`만 1을 유지한다.

| `shape` | 값 | 끝나는 τ |
|---|---|---|
| `ramp` | S(τ/rise) | rise |
| `pulse` | τ ≤ rise + hold이면 S(τ/rise), 이후 1 − S((τ − rise − hold)/fall) | rise + hold + fall |
| `sine` | sin(2πfτ) | cycles/f |
| `paired_sine` | sin 한 주기, `gap_s` 동안 0, 부호를 바꾼 sin 한 주기 | 2/f + gap |
| `sine_dwell` | 3/4 주기에서 −1을 `dwell_s` 동안 유지한 뒤 나머지 주기 | 1/f + dwell |
| `chirp` | sin(2πn) S(τ/taper) S((length − τ)/taper), n = τ(f0 + (f1 − f0)τ/(2 length)) | length |

`start_s`는 0–100000 s, 상승과 하강 시간은 0.01–1000 s, 유지 시간은 0–1000 s, 주파수는 0.01–20 Hz이다. 최대 계산 간격 1 ms에서도 한 주기에 50단계 이상이 들어간다. `cycles`는 0.5의 배수여야 끝에서 0이 된다. `chirp`의 `length_s`는 0.02 s 이상, `taper_s`는 그 절반 이하이다.

모든 파형은 연속이다. `sine`과 `paired_sine`, `sine_dwell`은 시작과 끝에서 기울기가 바뀐다. 적분은 이런 점을 포함해도 2차 정확도를 유지하며 `tests/wave.rs`에서 RK4와 비교한다.

## 계산 순서

매 적분 단계의 각 내부 시각 t에서 다음을 계산한다.

```
[ws, wd, wb] = 조향, 구동, 제동 파형의 값
조향각  = (ws · steer_deg) · π/180
구동    = pedal > 0이면 powertrain(pedal · wd, 바퀴 회전 속도), 아니면 wd · drive_nm
제동    = [wb · brake_nm, 같은 값, 앞바퀴 값 · rear_brake_ratio, 같은 값]
마찰    = mu · (grip + (grip_after − grip) · S((t − start)/rise)),   왼쪽 FL, RL, 오른쪽 FR, RR
```

바퀴별 마찰은 브러시 타이어의 μ와 과도 타이어의 `friction`을 대신한다. 구동계 수식은 `src/powertrain.rs`에 있다.

외부 `Commands`가 있으면 조향, 구동, 제동은 모두 외부 값으로 바뀐다. 마찰 배율은 노면의 성질이므로 그대로 적용한다.

## 다른 계산 장치

- `Controls::waves()`는 기존 상승 곡선까지 `ramp`로 채운 파형 세 개를 돌려준다. 장치 쪽에는 기존 입력을 위한 갈래가 필요 없다.
- `Wave::packed()`는 [종류, 선언 순서의 항목, 0 …] 여덟 값이다. 종류는 표의 순서대로 1–6이다.
- f32에서는 sin을 계산하기 전에 주기 수의 정수 부분을 빼면 긴 `chirp`의 위상 오차가 줄어든다.

## 검사

- 파형 항목의 범위와 부호, 마찰의 하한. 오류는 `program/steer_wave/frequency_hz`처럼 `/controls` 아래의 경로로 시작한다.
- RK4의 타이어 완화 검사는 가장 낮은 마찰을 쓴다. 마찰이 낮을수록 완화가 빨라지기 때문이다.
- 페달을 쓰면 구동 토크가 속도에 따라 줄어드는 기울기 D에 대해 h·pedal·D/Iw ≤ 0.5여야 한다. D는 토크 한계 T와 출력 한계 P가 만나는 점의 기울기 T²/P와 최고 속도 부근의 감소 구간을 더한 상한이다.

## 한계

- 마찰은 시간에 따라 바뀌며 노면 위치에 묶여 있지 않다. 앞뒤 바퀴의 마찰이 동시에 바뀌므로 노면 경계를 지나는 순간은 나타내지 못한다.
- 속도를 유지하는 제어가 없어 선회 중에는 속도가 줄어든다.
- 잠김 방지 제동과 자세 제어는 없다. Simulink 같은 외부 제어기로 연결한다.
