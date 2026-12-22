# 시험표로 타이어 힘 대조하기

[타이어를 보정](tire-fit.md)한 뒤 다른 시험 조건에서 계수를 고정하고 종력 Fₓ와 횡력 Fᵧ를 비교한다. `tire compare`는 선택한 차축의 타이어와 마찰 배율을 읽는다. 시험표의 수직하중과 슬립으로 각 행의 정상 상태 힘을 계산한다. 시간 적분, 계수 변경, 축별 스케일 보정은 수행하지 않는다.

## 예제

압축을 푼 Windows 폴더의 PowerShell에서 실행한다. 별도의 Python이나 MATLAB 설치가 필요 없다.

```powershell
$case = "examples/full/advanced.json"
$test = "examples/full/tire-test.csv"
$r = .\vms.exe tire compare $case --source $test --axle front --out differences.csv --json | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw ($r | ConvertTo-Json -Depth 8) }
$r.groups.combined | ConvertTo-Json -Depth 5
```

[예제 21행](../examples/full/tire-test.csv)은 계산 절차를 점검할 **합성 시험표**다. [복합 노면 차량](../examples/full/advanced.json)의 앞축 계수로 계산한 정상 힘에 종력 +12 N과 횡력 −5 N을 더하고 소수점 아래 아홉 자리로 반올림했다. 복합 슬립 행 12개에서 계산값에서 시험값을 뺀 평균 오차는 종방향 −12 N, 횡방향 +5 N이다. 한 행의 두 오차로 구하는 벡터 크기는 √(12² + 5²) = 13 N이다. 뒤축은 횡방향 강성이 달라서 다른 결과가 나온다.

## 측정 자료 준비

`--axle`에 `front` 또는 `rear`를 꼭 지정한다. `--source`는 바퀴 하나의 정상 상태 시험표다. 열 이름, 단위, 부호와 순서를 맞춘다. 기본 모델에는 이 타이어가 없으므로 `full-car-14@1.1.0`과 앞뒤 두 항목의 `vehicle.tire`가 필요하다.

| CSV 열 | 물리량 | 허용 범위와 부호 |
|---|---|---|
| `speed_mps` | 바퀴 평면의 전진 속도 V [m/s] | 1~100. 차량 속력과 구별 |
| `fz_n` | 바퀴 수직하중 F_z [N] | 해당 타이어 기준하중의 5% 이상, 1,000,000 N 이하 |
| `kappa` | 종슬립률 κ = (ωR − V)/V | −1~2. 구동이 양수, 백분율은 100으로 나눔 |
| `alpha_rad` | 횡슬립각 α [rad] | −1~1. tan α = −vᵧ/V. 양의 α에서 양의 횡력 |
| `fx_n` | 타이어에 작용하는 종력 Fₓ [N] | 전방이 양수, 절댓값 10⁷ N 이하 |
| `fy_n` | 타이어에 작용하는 횡력 Fᵧ [N] | 바퀴 왼쪽이 양수, 절댓값 10⁷ N 이하 |

ω는 바퀴 각속도 [rad/s], R은 구름 반지름 [m], vᵧ는 바퀴 좌표계의 횡속도 [m/s]다. 측정 장비가 노면에 전달한 힘을 기록한다면 반작용에 맞게 부호를 바꾼다. 시험 노면에서 맞춘 계수 자체를 대조할 때는 `vehicle.mu`를 1로 둔다. 기본 예제의 배율은 0.95다.

파일 크기는 최대 32 MiB다. 중복 측정은 별도 행으로 취급하고 각 행에 같은 가중치를 준다. 셀에 숫자가 없거나 유한하지 않으면 거부한다. 입력 범위 검사가 단위 착오를 모두 찾을 수는 없다. [모델 수식](../crates/vms-vehicle/ADVANCED.md)에 맞춰 슬립률과 tan α에 V/√(V² + ε²)를 곱한다. ε은 `low_speed_mps`다.

## 결과 해석

- `overall`은 전체 행이고 `groups`는 실제 있는 그룹만 포함한다. 슬립이 없는 행(`zero_slip`)은 κ = α = 0, 순수 종슬립(`pure_x`)은 κ만 0이 아닌 행, 순수 횡슬립(`pure_y`)은 α만 0이 아닌 행이다. 복합 슬립(`combined`)은 두 값이 모두 0이 아닌 행이다. 각 값을 정확히 0과 비교하며 측정 잡음을 임의로 제거하지 않는다.
- 각 축에서 ΔF = F_계산 − F_시험이다. `bias_n`은 mean(ΔF), `rmse_n`은 √mean(ΔF²), `max_abs_n`은 max|ΔF|이며 단위는 N이다. `vector_rmse_n`은 √mean(ΔFₓ² + ΔFᵧ²), `vector_rmse_per_load`는 √mean((ΔFₓ² + ΔFᵧ²)/F_z²)이다.
- `--out`을 생략하면 JSON만 출력한다. 지정하면 원래 순서대로 측정 6열 다음에 계산 2열, 오차 2열을 붙인다. 기존 파일을 덮어쓰지 않는다. `plan_hash`, `source_sha256`과 출력 해시를 보관하면 적용한 차량과 비교표를 확인할 수 있다.
- `status = evaluated`는 차이를 계산했다는 뜻이다. 허용오차와 합격 여부는 시험 목적에 따라 따로 정한다. 캠버, 공기압, 노면과 온도가 다른 측정치를 함께 섞거나 과도 구간을 정상 상태로 간주하면 비교가 왜곡될 수 있다.
