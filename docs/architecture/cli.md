# AI와 사람이 함께 쓰는 CLI 설계

제안 버전 1.0 초안 | 2026-12-22 | [아키텍처](architecture.md) / [시안과 요약](../../README.md)

이 문서는 14자유도 모델과 비동기 배치 실행까지 포함한 **목표 규격**이다. `demo-001`은 설명용 ID다. 실제 `vms.exe` 0.1.0의 [지원 명령과 입력](../pilot.md)은 1/4 차량과 동기 실행을 기준으로 한다. `columns`, `inspect`, `import`, `export-road`와 외부 표 비교의 의미는 [연동 설계](../interop.md)에 정의한다.

![같은 방지턱 시험을 정상 실행하거나 길이가 0인 입력으로 거부하는 터미널 시안](preview/terminal.png)

## 1. 사람과 AI가 같은 시험을 실행하는 과정

**요청 예시**

> “세단으로 높이 50 mm 방지턱을 30 km/h로 통과해 봐. 차체 수직가속도가 가장 큰 시점과 그때 네 바퀴 수직하중을 알려 줘.”

1. AI가 설치된 실행 파일에서 지원 모델과 명령, 입력 스키마를 조회한다. 요청에 없는 차종 버전, 방지턱 길이, 제어기 설정은 출처가 있는 프리셋에서 읽는다. 프리셋에 값이 없으면 미정으로 남긴다.
2. [bump.json](examples/bump.json) 같은 파일을 저장한다. 이 예제는 길이 1 m, 초기 거리 5 m, 축거 2.80 m인 가상 세단을 가정한다. 차종과 입력값은 시험용이다.
3. 아래처럼 입력 검사와 계획 확인을 거쳐 실행한다. PowerShell 예시의 현재 경로는 입력 파일이 있는 폴더다. 첫 예시에서는 CPU f64를 명시한다.

```powershell
vms version --json
vms models list --json
vms schema request --model full-car-14@1.0.0 --json
vms validate bump.json --json
vms plan bump.json --json
vms run bump.json --json
```

4. AI는 `$LASTEXITCODE`와 응답의 `status`를 함께 확인한다. 성공 시 실제 반환된 `run_id`로 원본 신호의 최대 절댓값을 구한다. 예를 들어 앞선 명령이 `demo-001`을 반환했다면 다음과 같다.

```powershell
vms result demo-001 --metric peak_abs --signal body.az_mps2 --at-peak wheel.fz_n --json
vms export demo-001 --format csv --out demo-001.csv --json
```

5. 응답에는 최대 절댓값 max|a_z| [m/s²], 원래 부호를 유지한 a_z [m/s²], 시각 t [s], 같은 단계의 바퀴별 수직하중 F_z [N], 시험 ID와 유효 표본 수를 넣는다. 최대값이 여러 번 나오면 최초 시각을 보고한다. 신호가 없거나 시험이 불완전하면 추측하지 않는다. AI는 필요한 구간만 읽고 데스크톱에서는 해당 실행을 다시 연다.

기본 경로에는 GUI, 웹 서버, Computer Use, MCP, 특정 모델 계정이 필요 없다. 터미널 명령은 AI 도구가 실행하고 시뮬레이터는 파일과 표준 입출력만 받는다. 네트워크 연결이 없는 환경에서도 같은 명령을 사람이 직접 실행할 수 있도록 설계한다.

## 2. 외부에서 관찰되는 동작

| 명령 | 의미 | 변경과 결과 |
|---|---|---|
| `version`, `models list`, `schema`, `devices` | 버전, 등록 모델, 신호, 단위, 장치와 허용 조합 조회 | 읽기 전용. GPU 점유를 예약하지 않는다. |
| `validate PATH` | 문법, 스키마, 단위와 물리 제약 검사 | 계산하지 않는다. 오류 위치는 JSON Pointer로 표시한다. |
| `plan PATH` | 기본값과 모델을 풀고 예상 단계 수, 저장량, 선택 가능한 장치, `plan_hash` 산출 | 작업을 만들지 않는다. 실행 예약이나 속도 보장이 아니다. |
| `run PATH` | 한 조건 동기 실행 | 종료 시 성공 응답 또는 오류를 한 건 반환한다. |
| `sweep PATH --axis /speed_kmh=20,30,40` | 조건별로 독립된 실행 생성 | 한 묶음 ID와 조건별 실행 ID를 기록한다. 축이 여러 개면 입력한 순서로 곱집합을 만든다. |
| `status ID`, `events ID --jsonl` | 작업 상태 확인 또는 진행 이벤트 구독 | 구독을 끊어도 분리 실행은 유지한다. |
| `cancel ID`, `resume ID` | 중단 요청 또는 호환되는 저장점부터 새 시도 시작 | 중단 요청 수락과 실제 중단 완료를 구분한다. |
| `result ID`, `compare A B`, `export ID` | 지표 조회, 일치 조건 대조, 파일 내보내기 | 기존 원본을 바꾸지 않는다. 내보내기 경로가 이미 있으면 오류로 반환한다. |

- `PATH`가 `-`이면 표준 입력에서 UTF-8 JSON 한 건을 읽는다. 파일 안에 있는 값을 다시 셸 명령으로 해석하지 않는다. 명시하지 않은 셸 호출, 외부 경로 또는 URL에서 실행 코드를 불러오지 않는다.
- `--json`은 stdout에 UTF-8 JSON 한 건을 쓴다. 진단과 로그는 stderr를 사용한다. 색상, 안내 배너, 확인 질문을 기계용 출력에 섞지 않는다. `--jsonl`은 `events`용이며 한 줄에 한 이벤트를 쓴다. 터미널 표시는 읽기 좋게 들여쓰기한 예시다.
- `--detach`는 작업을 기록한 뒤 ID와 `queued`를 반환한다. 성공적인 제출은 계산 완료를 뜻하지 않는다. `status` 조회 자체가 성공해도 작업의 `status`는 `failed`일 수 있다.
- 무인 실행은 `--max-cases`, `--timeout-s`, `--max-output-mib`, `--cpu-workers`, `--gpu-memory-mib`로 한도를 지정한다. 계산 시작 전에 먼저 검사하고 실행 중에도 제한을 적용한다. 중간 결과는 별도로 보존한다.

## 3. 입력에서 오류까지 검사하는 예제

[요청 스키마](examples/request.schema.json)는 예시에 쓰인 `full-car-14@1.0.0` 모델과 방지턱 시나리오의 조합에만 적용한다. [응답 스키마](examples/run.schema.json)는 **동기 실행 성공과 입력 거부 두 경우**만 정의한 검토용 초안이다. 상태 조회, 장치 오류, 배치 이벤트를 위한 전체 규격은 구현 전에 명령별로 추가한다.

| 확인 항목 | 입력이나 출력 | 기대하는 처리 |
|---|---|---|
| 정상 입력 | [bump.json](examples/bump.json) | 형식과 기본 범위를 검사하고 `2,400,000 / 1,000 = 2,400`단계를 계획한다. |
| 실행 성공 | [success.json](examples/success.json) | `ticks`는 완료한 적분 횟수다. 초기 표본을 포함해 매 단계 저장하면 상태 표본은 2,401개다. 종료 코드는 0이다. |
| 길이가 0인 방지턱 | [rejected.json](examples/rejected.json) | `/road/length_m`과 `INVALID_INPUT`을 반환한다. 종료 코드 2이며 수정 없이 재시도하지 않는다. |
| 미지원 조합 | GPU와 f64를 함께 명시 | 이 예시 프로필의 지원 조합이 아니므로 거부한다. 장치가 실제로 없는 경우와 구분한다. |

스키마만으로 확인할 수 없는 조건도 있다. 실행기는 `duration_us`가 `step_us`의 정수배인지, 요청한 차량과 타이어 데이터가 존재하는지, 시각별 입력 순서가 맞는지 확인한다. 완료 후에는 디렉터리와 `run_id`가 일치하는지, 매니페스트의 파일이 실제로 있고 해시가 일치하는지 검사한다. JSON의 필드 형식이 맞아도 물리적 타당성은 별도 검증이 필요하다.

## 4. 긴 시험과 중복 호출

다음은 검사한 계획과 실행 요청을 연결하는 예시다. 셸에서 성공을 확인한 뒤에만 다음 단계로 넘어간다.

```powershell
$raw = vms plan bump.json --json
if ($LASTEXITCODE -ne 0) { throw $raw }
$plan = $raw | ConvertFrom-Json
if (-not $plan.plan_hash) { throw "Missing plan_hash" }
$raw = vms run bump.json --plan-hash $plan.plan_hash --request-id ride-01-attempt-a --detach --json
if ($LASTEXITCODE -ne 0) { throw $raw }
$job = $raw | ConvertFrom-Json
vms status $job.run_id --json
```

**시험 이름, 계획 지문과 중복 방지 키의 역할**

- `case_id`는 사람이 붙이는 시험 이름이다. 시안을 다시 편집해도 유지할 수 있다.
- `plan_hash`는 기본값이 채워진 입력, 모델과 데이터 버전 및 내용 해시, 적분과 출력 설정, 계산 정책, 계획 규격 버전에 대한 지문이다. 임시 메모리 여유나 현재 시각은 제외한다. 실행 시 입력이 달라지면 `PLAN_CHANGED`를 반환한다. 장치의 실제 가용성은 다시 확인한다.
- `--request-id`는 호출자가 정하는 중복 방지 키다. 작업 공간 단위로 같은 키와 같은 계획을 받으면 이전 `run_id`를 돌려준다. 같은 키와 다른 계획은 `REQUEST_CONFLICT`다. 키가 없거나 새 키를 쓰면 같은 입력도 의도적으로 다시 실행할 수 있다. `run_id`는 등록에 성공한 한 작업의 식별자다.

작업 원장에서 요청 키를 먼저 조회하거나 원자적으로 등록한다. 수락 직후 응답이 유실되어도 재요청이 두 번째 계산을 만들지 않는다. 동일 작업의 재개 이력은 `attempt`로 분리한다. `events`는 `run_id`, `attempt`, 단조 증가하는 `seq`, 사건 종류, 완료 단계와 전체 단계를 전달한다. 이전 `seq` 이후부터 구독을 이어갈 수 있다.

| 프로세스 종료 코드 제안 | 대표 원인 | AI의 처리 |
|---|---|---|
| 0 | 요청한 명령 수행 성공 | 비동기이면 작업의 최종 상태를 추가 확인 |
| 2 | 문법, 스키마, 물리 제약 | 오류 경로를 수정하고 다시 검사 |
| 3 | 계획 변경, 중복 키 충돌, 호환되지 않는 저장점 | 변경 내용을 확인하고 새 계획 수립 |
| 4 | 장치 기능 미지원, 임대 중, 메모리 부족 | `retryable`이 참이면 제한된 대기 후 다시 시도 |
| 5 | 발산, 비정상 수치, 필수 신호 누락 | 같은 입력으로 자동 반복하지 않고 진단 기록 확인 |
| 6 | 저장 실패, 파일 손상, 내부 오류 | 원본과 실패 로그 보존 후 복구 가능 여부 판정 |
| 7 | 동기 실행이 취소되거나 설정한 시간 초과 | 부분 결과를 정상 비교에서 제외 |

모든 명령 오류는 `code`, `stage`, `retryable`, `message`를 제공하며 입력 문제에는 `path`를 추가한다. 실행 ID가 만들어진 이후의 오류에는 그 ID를 넣는다. 비동기 작업이 실패한 경우에는 해당 실행의 오류 정보가 상태 조회에 남는다. 묶음 일부가 실패하면 `partial`로 표시하고 실패 개수와 사유, 성공한 조건만 비교했는지를 명시한다.

## 5. AI 사용성을 판단할 첫 시험

| 터미널만 제공한 상황 | 통과 조건 |
|---|---|
| 새 AI가 사전 지식 없이 모델 입력을 작성 | 지원 모델과 스키마를 조회하고 유효한 파일 생성. GUI 호출 0회 |
| 단위를 잘못 쓰거나 잘못된 길이를 입력 | 오류 위치를 읽고 해당 필드만 수정. 거부된 시험의 계산 시작 0회 |
| 응답을 받기 직전에 연결이 끊김 | 같은 요청 키로 재호출해 작업 한 건만 존재 |
| GPU를 명시했지만 사용 불가 | 묵시적 CPU 대체 0회. 자동 모드에서 대체했다면 이유 기록 |
| 여러 배치 중 한 건 실패 | 실패한 건을 분리하고 결과 요약에 전체 분모와 실패 수 표시 |
| 동일 시험을 데스크톱에서 다시 읽음 | 같은 ID, 입력 지문, 원본 신호와 지표를 표시. 불필요한 재계산 0회 |

## 6. 외부 근거와 적용 범위

- [OpenAI Codex의 비대화형 실행](https://developers.openai.com/codex/noninteractive/)과 [Claude Code의 프로그램 방식 실행](https://code.claude.com/docs/en/headless)은 터미널과 구조화된 입출력을 이용한 자동화 사례다. VMS는 둘 중 어느 클라이언트에도 종속되지 않게 설계했다.
- [Terminal-Bench 2.0 논문](https://arxiv.org/abs/2601.11868)은 실제 업무에서 유래한 터미널 과제로 에이전트를 평가한다. 위 여섯 시험은 그 평가 관점을 적용한 자체 제안이다.
- [SUMO의 CLI 문서](https://eclipse.dev/sumo/docs/Basics/Using_the_Command_Line_Applications.html)는 구성 파일로 시험을 실행하는 사례다. [JSON Schema 2020-12](https://json-schema.org/draft/2020-12)와 [JSON Lines](https://jsonlines.org/)는 각각 입력 검증과 진행 이벤트 형식의 근거다.
