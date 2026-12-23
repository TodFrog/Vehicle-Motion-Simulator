# Windows에서 1/4 차량 시험 실행하기

Vehicle Motion Simulator 0.5.0 | 1/4 차량 수직 운동 | CPU f64 | Windows x64

이 문서는 `examples/quarter/`의 수직 운동 시험과 외부 데이터 교환에 관한 안내다. PowerShell에서 `vms.exe`를 사용한다. 브라우저, 상용 솔버, MCP 서버와 Python이 없어도 실행된다. 14자유도 전차량은 [데스크톱 앱](workbench.md)과 [CLI](../README.md)에서 지원한다.

## 1. 시작 위치 선택

압축 파일을 풀었다면 풀린 폴더에서 PowerShell을 열고 다음 한 줄을 실행한다.

```powershell
$vms = ".\vms.exe"
```

소스 저장소에서 시작하는 경우 Rust와 MSVC 빌드 환경을 준비한 뒤 저장소 루트에서 다음을 실행한다. 로컬 빌드가 있으면 첫 두 줄은 생략할 수 있다.

```powershell
cargo build --locked --release -p vms-cli -p vms-fmi2
if ($LASTEXITCODE -ne 0) { throw "Build failed" }
$vms = ".\target\release\vms.exe"
```

## 2. 실행하고 결과를 확인하기

아래에서 `$vms`는 앞서 지정한 실행 파일이다. 새 폴더에서 같은 명령을 반복하면 별도 실행 ID를 받는다. 명령은 성공 또는 실패를 JSON 한 건으로 반환한다.

```powershell
$case = ".\examples\quarter\bump.json"
& $vms models list --json
& $vms validate $case --json
if ($LASTEXITCODE -ne 0) { throw "Invalid case" }
$plan = & $vms plan $case --json | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw $plan.error.message }
$run = & $vms run $case --plan-hash $plan.plan_hash --json | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw $run.error.message }
& $vms result $run.run_id --json
$run.summary
```

기본 설정은 속도 v₀ = 30 km/h(8.333… m/s), 높이 h = 20 mm, 길이 L = 1.5 m다. 첫 0.6 s는 평지다. 차체 수직가속도 최대 절댓값 max|aₛ|는 약 2.541 m/s²이고 해당 시각 t*는 0.664 s다. 이 수치는 자체 합성 모델의 계산 결과다.

`runs/<실행 ID>/`에는 확정 설정 `plan.json`, 2,401개 표본이 있는 `signals.csv`, 요약과 출처 지문이 있는 `manifest.json`, 검사용 `manifest.sha256`과 잠금 파일이 생긴다. 요약은 전체 표본에서 계산한다. 최대 절댓값이 같으면 최초 값을 사용한다.

## 3. 파일을 내보내고 다시 비교하기

아래는 같은 결과를 내보내 다시 읽는 검사다. 비교 오차가 0이어야 한다. `export`, `export-road`와 `import`는 이미 존재하는 목적지를 덮어쓰지 않는다. 재실행 시 새 경로를 선택한다.

```powershell
$csv = ".\signals-$($run.run_id).csv"
$map = ".\examples\quarter\si.map.json"
& $vms export $run.run_id --format csv --out $csv --json
& $vms compare $run.run_id --source $csv --map $map --json
& $vms export-road $case --revision 1.6 --out ".\road-$($run.run_id).xodr" --json
```

`export-road`는 `raised_cosine` 시험에서 직선과 도로 전체 폭에 걸친 고도를 기록한다. 1.4와 1.6을 지원한다. 기본 노면은 길이 100 m, 좌우 차로 폭 각 3.5 m, 도로 기준선 방향 +x, 높이 시작점 s = 5 m, 정상 s = 5.75 m, 끝점 s = 6.5 m다. 차량, 진입 속도, 제어 명령과 바퀴 접촉 모델은 도로 파일에 들어가지 않는다. 차량을 배치할 때에는 **기준점과 바퀴 사이 거리**를 고려한다. 시계열만 있는 노면에서 가상의 도로 폭이나 주행거리를 추정하지 않는다.

## 4. 외부 CSV 또는 ASCII 데이터 읽기

제품에서 사용할 권리가 있는 신호를 텍스트 표로 내보낸다. 다음 예시는 직접 구성한 합성 표다. 표와 매핑을 복사해 실제 데이터의 열 이름, 단위, 방향, 시각과 기준점을 설정한다. 상용 원본이나 결과를 외부 AI로 전송할 필요가 없다.

```powershell
$table = ".\examples\quarter\synthetic.dat"
$mapping = ".\examples\quarter\text.map.json"
& $vms columns $table --delimiter whitespace --skip-rows 1 --json
& $vms schema mapping --json
& $vms inspect $table --map $mapping --json
& $vms import $table --map $mapping --out ".\normalized.csv" --json
```

- `columns`는 지정한 위치의 열 이름을 보여 준다. `--units-row`를 추가하면 이름 다음 한 줄에서 단위도 읽는다. 첫 줄이 실제 헤더인 CSV라면 `--delimiter comma --skip-rows 0`이다. `inspect`는 전체 표를 검사하되 결과 파일을 만들지 않는다.
- `delimiter`는 `comma`, `tab`, `semicolon`, `whitespace` 중 하나다. UTF-8과 선두 BOM, 한 줄에 한 레코드, 마침표 소수점을 지원한다. `skip_rows`는 열 이름 앞에서 건너뛸 줄 수다. 단위가 별도 행에 있으면 매핑에 `"units_row": true`를 넣는다. 표와 매핑의 단위가 충돌하면 거부한다.
- `time`은 시험 시작 시각 0부터 초 또는 밀리초로 기록한다. `step_us`는 표본 간격을 마이크로초로 표시한 정수다. k번째 시각은 k × Δt와 1 ns 이내로 일치해야 한다. 누락, 중복, 역행, 빈칸, 비정상 수치를 임의로 채우지 않는다.
- `road_z`는 바퀴 위치의 노면 높이 zᵣ [m 또는 mm]다. `body_az`는 현가질량의 관성 수직가속도 aₛ [m/s² 또는 g], `tire_fz`는 단일 바퀴 전체 수직하중 F_z [N 또는 kN]이다. 위쪽이 양수면 `up`, 아래쪽이 양수면 `down`이다. `g`는 9.80665 m/s²로 변환한다. 가속도계의 중력 오프셋을 자동으로 빼지 않는다.
- 시간과 노면은 필수다. 나머지 두 신호는 생략할 수 있다. `tire_fz`를 쓰면 `force_observation`에 `at_grid_time` 또는 `before_input_change`를 명시한다. `tire_fz`를 빼면 이 필드도 뺀다. 하중 관측 시점이 다르면 비교가 거부된다.
- 입력 표는 최대 32 MiB, 2~200,001개 표본이다. 명령줄 설정과 매핑 파일은 각각 최대 1 MiB다. 상용 전용 바이너리의 확장자만 변경해서는 읽을 수 없다.

## 5. 외부 노면으로 다시 주행하기

위 3단계에서 내보낸 `$csv`와 `$map`을 그대로 사용한다. 이 예제는 표본 수와 간격이 `replay.json`과 일치한다. 앞의 합성 DAT는 형식 검사용 5개 행이므로 그대로 2.4 s 시험에 사용하면 거부된다.

```powershell
$inputCase = ".\examples\quarter\replay.json"
$again = & $vms run $inputCase --source $csv --map $map --json | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw $again.error.message }
& $vms compare $again.run_id --source $csv --map $map --json
```

시험 시작점의 노면은 정적 평형 기준 0 m(허용 차이 10⁻⁸ m)다. 절대 고도나 센서 설치 높이는 근거를 확인한 뒤 별도 파일에서 보정한다. 실행 시간은 `duration_us = (표본 수 − 1) × step_us`다. 적분 간격은 1~10,000 µs 중 안정성 검사를 통과한 값이어야 한다.

`linear`는 중간 시각의 높이를 직선으로 보간한다. 최초 해석식의 코사인 곡선과 표본 사이가 달라져 오차가 0이 아닐 수 있다. `hold`는 구간 시작 노면을 다음 통신 시점까지 유지한다. 이때 k번째 행의 높이는 새 입력이며, 하중과 가속도는 갱신 직전의 값이다. 초기 표본은 초기 입력을 쓴다. 이 규칙은 자체 FMU와 같다.

`compare`는 격자와 입력 높이 차이 max|Δzᵣ| ≤ 10⁻⁸ m를 확인한 뒤 지정된 출력의 차이를 보고한다. 표본을 자동으로 이동하거나 재정렬하지 않는다. `accuracy_verdict: not_assessed`는 수치 차이를 계산했으며 실제 차량과의 일치 판정은 내리지 않았다는 뜻이다.

## 6. AI가 안전하게 반복 실행하기

`version`, `models list`, `devices`, `schema request`, `schema mapping`을 먼저 조회한다. 파일 대신 `vms run - --json`으로 표준 입력에서 JSON 한 건을 받을 수 있다. 표준 출력과 종료 코드를 함께 검사한다. `--runs-dir`로 실행 저장 위치를 바꾸면 이후 조회에도 같은 폴더를 지정한다.

| 종료 코드 | 처리 |
|---|---|
| 0 | 명령의 `status`와 실행 ID를 확인한다. |
| 2 | 입력, 신호, 단위 또는 격자 오류를 고친다. |
| 3 | 계획 변경, 요청 키 충돌, 기존 출력, 완료되지 않은 실행을 확인한다. |
| 4 | 계산 장치 요청을 확인한다. 1/4 차량의 단일 `run`은 `gpu/f32`를 거부하고 `auto/auto`는 CPU 선택 이유를 남긴다. GPU 배치에는 `sweep`을 쓴다. |
| 5 | 수치 실패 지점을 확인한다. 같은 입력으로 무한 재시도하지 않는다. |
| 6 | 저장 경로와 파일 손상 여부를 확인한다. |

`run --request-id <키>`는 같은 결과 폴더 안에서 같은 계획의 중복 실행을 막는다. 성공했다면 기존 ID를 돌려준다. 실행 중이면 `RUN_IN_PROGRESS`일 때만 같은 키로 대기 후 재조회한다. 다른 입력은 `REQUEST_CONFLICT`다. `RUN_INTERRUPTED`와 `PRIOR_FAILURE`는 이전 폴더를 보존한다. 새 시험은 원인 확인 후 새 키를 사용한다. CLI는 동기 실행 방식이다. 작업 서버와 중단점 재개는 제공하지 않는다.

## 1/4 차량의 배치 시험

해석식 방지턱에서 속도와 감쇠계수를 바꿔 계산한다. 표본 노면 재생은 단일 시험으로 실행한다. `--backend auto`는 아래 64개 조건을 CPU에서 처리한다. GPU를 직접 비교하려면 `--backend gpu`를 지정한다.

```powershell
& $vms sweep examples/quarter/bump.json --axis /road/speed_kmh=20:60:8 --axis /vehicle/damper_n_s_m=1200:3000:8 --backend auto --top 5 --json
```
