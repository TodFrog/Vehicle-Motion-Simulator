# CarMaker와 CarSim 연동 범위

2026-12-23 | VMS 0.6.0 | [실행 방법](pilot.md) / [검증 기록](validation.md) / [전차량](workbench.md)

전차량은 자체 JSON과 기본 72열 또는 확장 80열 CSV, [거리 기준 좌우 노면 CSV](advanced.md), [전차량 Simulink S-Function](../simulink/README.md)을 지원한다. 아래의 신호 매핑, 비교, OpenDRIVE 생성과 FMI 공동 시뮬레이션은 1/4 차량에 적용된다. Windows 압축본의 자체 FMU는 `exchange/vms-quarter-0.6.0-win64.fmu`다.

**권장 순서는 결과 표 교환 → 시험 노면 전달 → 독립 호스트에서 공동 시뮬레이션 → 필요시 정식 SDK 연동이다.** 첫 구현에는 텍스트 파일을 읽고 쓰는 기능, 직선 방지턱을 OpenDRIVE로 내보내는 기능, 자체 차량 모델을 FMU로 제공하는 기능이 있다. 파일 확장자나 제품 이름만으로 결과의 물리적 의미를 추정하지 않는다.

제품별 설명은 CarMaker 14.0.1(win64)과 CarSim 2024.1을 대상으로 한다. 설치 여부, 라이선스가 허용하는 기능, 실제로 시험한 기능을 구분한다. 각 솔버를 별도로 실행해 동일한 노면에 대한 출력을 비교하는 일과, VMS 파일이나 FMU를 상대 도구에서 직접 여는 일은 검증 범위가 다르다. 상용 프로젝트, 제원, 비공개 분석 결과와 해당 도구의 실행 파일은 묶음에서 제외한다.

## 1. 어느 방향으로 교환할 수 있는가

| 사용자 작업 | 제품에서 공개한 경로 | VMS에서 구현하고 확인한 범위 |
|---|---|---|
| CarMaker 결과를 읽기 | Output Quantities에서 원하는 출력을 선택하고 ASCII `.dat`로 저장하는 [IPG 안내](https://forums.ipg-automotive.com/t/saving-results-to-excel/543) | 열 이름과 단위를 지정한 숫자 표 읽기. 합성 공백 구분 파일 시험 완료. 14.0.1 실제 파일의 머리글과 인코딩은 미확인 |
| CarSim 결과를 읽기 | [CarSim Math Models 3쪽](https://www.carsim.com/users/pdf/release_notes/carsim/CarSim_Math_Models.pdf#page=3)의 CSV 시계열 출력 | UTF-8 CSV 읽기와 SI 단위 변환. 합성 데이터와 VMS 자체 출력으로 시험. 2024.1 실제 출력 미확인 |
| 방지턱을 다른 도구에 전달 | [IPG의 OpenX 설명](https://www.ipg-automotive.com/blog/open-standards-flexible-development-simplifying-data-exchange-with-asam-openx)은 OpenDRIVE 입출력과 14.0 및 15.0의 지원 확대를 다룬다. [VS Scene Builder](https://www.carsim.com/products/supporting/scene_builder/index.php)는 OpenDRIVE를 읽어 장면을 구성한다. | `.xodr` 1.4, 1.6 내보내기. 공개 스키마와 형상 검사 완료. 각 제품에서의 차선 선택, 실제 접촉 높이 반영, 타이어가 느끼는 하중은 미확인 |
| VMS 모델을 CarMaker에서 구동 | [IPG 튜토리얼 14번](https://www.ipg-automotive.com/know-how/videos/online-tutorials)에서 외부 FMU를 불러와 신호를 연결한다. | 자체 Windows x64 FMI 2.0 Co-Simulation FMU를 FMPy에서 실행했다. CarMaker 14.0.1에서 해당 FMU 유형, 신호 연결, 호출 순서와 라이선스가 맞는지는 별도 시험 대상 |
| CarSim과 같은 시각에 계산 | [VehicleSim FMI 설명](https://www.carsim.com/products/supporting/simulink/)은 CarSim을 공동 시뮬레이션용 FMU로 생성하는 경로다. [누적 릴리스 노트](https://www.carsim.com/users/pdf/release_notes/carsim/CarSim_New_Features.pdf)에서 2023.2의 FMI 3.0 추가를 확인할 수 있다. | 첫 후보는 외부 호스트에서 VMS FMU와 별도 허가받은 CarSim FMU를 나란히 실행하는 방식이다. 현재 실행한 것은 VMS FMU 하나뿐이다. CarSim이 임의의 VMS FMU를 직접 받아들인다고 전제하지 않는다. |
| 상용 시험 자동 실행 | [IPG Python API 안내](https://forums.ipg-automotive.com/t/python-api-and-automation/414), [VehicleSim 자동화](https://www.carsim.com/products/supporting/automation/index.php), [VS SDK](https://www.carsim.com/products/supporting/vehiclesim/vs_api.php) | 후속 선택 기능. 사용자 환경의 버전별 공식 API와 사용권을 먼저 확인한다. 현재 VMS는 상용 앱을 시작하거나 DLL을 로드하지 않는다. |

**그대로 열거나 저장할 수 없는 파일**에는 CarMaker 프로젝트, TestRun, Vehicle, Road, ERG 원본, CarSim 데이터베이스와 파라미터 묶음, 전용 바이너리 결과가 있다. 전용 형식에 대한 공개된 입출력 API가 존재하는 경우에도 해당 제품의 정의, 라이선스와 버전별 검증이 필요하다. OpenSCENARIO, OpenCRG와 임의의 OpenDRIVE 읽기도 현재 구현 범위 밖이다. 노면이 같아도 차량, 타이어, 운전자와 제어기까지 변환되는 것은 아니다.

## 2. 프로그램 경계

```text
CarMaker ASCII / CarSim CSV / 측정 표 + 사용자 매핑
         → vms-exchange → SI 표와 출처 지문
                           ├→ 노면 높이 입력 → vms-runner → vms-engine
                           └→ 비교 기준 신호 ← 동일 격자에서 원본과 대조

VMS 방지턱 설정 → export-road → 직선 OpenDRIVE 파일
vms-engine → vms-fmi2 → 자체 FMU → 외부 호스트
```

- **일괄 시험**에서 프로그램을 따로 실행하고 교환 파일만 연결한다. `vms columns`로 열을 확인하고 `inspect`로 설정을 검사한다. `run`은 외부의 노면 높이만 입력으로 사용한다. 측정된 차체 가속도와 수직하중을 풀어야 할 상태에 주입하지 않는다. `compare`는 두 출력을 비교한다.
- **1/4 차량의 제어 주기별 교환**은 FMU가 맡는다. 외부 호스트가 통신 시각을 진행한다. 한 스텝마다 CLI를 새로 시작하지 않는다. 모델이 둘이면 같은 입력을 각 모델에 전달하고 같은 시각의 출력을 별도로 보관한다. [Simulink FMU 블록](https://www.mathworks.com/help/simulink/ref_extras/fmu.html)에서 이 1/4 차량 FMU는 아직 시험하지 않았다. 전차량은 [별도 S-Function](../simulink/README.md)으로 Simulink에서 시험했다.
- **기존 설계와의 관계**에서 FMI 3.0은 후속 확장 후보로 남겨 두었다. 이 구현은 [FMI 2.0.5 공개 규격](https://github.com/modelica/fmi-standard/releases/tag/v2.0.5)을 참조한 FMI 2.0 공동 시뮬레이션에 한정했다. C 호출 경계와 상태 전이 코드를 `vms-fmi2`로 분리해 코어가 특정 제품이나 FMI 버전에 의존하지 않게 했다.
- **향후 제품별 자동화**는 별도 로컬 프로세스에서 설치된 SDK를 호출하는 구조를 제안한다. 명시적 요청과 유효한 실행 권한이 있어야 한다. 공통 설치 프로그램에는 제조사 DLL이나 라이선스 파일을 묶지 않는다. 프로세스 분리만으로 계약상 통합 허가가 생기지는 않는다.

## 3. 잘못된 물리 비교를 막는 조건

| 확인할 값 | 필요한 정의 | 다르면 생기는 문제 |
|---|---|---|
| 시각 t [s] | 동일한 시험 시작점, 출력 간격 Δt, 표본 수 N | 실제 응답 오차와 한 스텝의 지연이 섞인다. |
| 노면 높이 zᵣ [m] | 바퀴 위치의 점 입력, 평탄한 출발면을 0, 위쪽을 양수로 정의 | 해발고도와 접촉 변형을 혼동할 수 있다. 절대고도를 그대로 넣으면 정적 하중부터 바뀐다. |
| 차체 수직가속도 aₛ [m/s²] | 1/4 차량 현가질량의 수직 관성 가속도, 정지 시 0 | IMU 비력, 좌석 가속도, 차체 중심 가속도에는 중력과 회전 효과가 다르게 들어갈 수 있다. |
| 수직하중 F_z [N] | 노면이 단일 타이어에 주는 전체 상향 하중. 정적 하중 포함 | 양쪽 합, 정적값을 뺀 하중, 반대쪽 물체에 작용하는 힘은 다른 물리량이다. |
| 하중 관측 시점 | 같은 시각의 노면을 적용한 후인지, 다음 제어 입력을 갱신하기 직전인지 구분 | 타이어 강성 kₜ = 200,000 N/m에서 노면 차이 Δzᵣ = 0.01 m가 있으면 접촉 중 정지 순간의 힘 차이 kₜΔzᵣ가 2,000 N에 이른다. |

자동으로 정렬하거나 시각을 이동하지 않는다. 잘못된 기준점이나 장비의 축 방향을 데이터만으로 알아내기는 어렵다. 매핑은 사용자 선언이다. 서로 다른 차종과 모델의 차이를 곧바로 제품 정확도나 성능 순위로 해석하지 않는다.

## 4. 실제 설치 제품에서 확인할 순서

1. 해당 버전의 사용권, 허용 작업과 내보낼 수 있는 신호를 확인한다. 제품마다 사용자가 만든 평탄 직선 시험에서 시각과 단일 바퀴 노면을 먼저 내보낸다. 상용 자료는 로컬 `vendor-data/` 등 공개 대상에서 제외한 위치에 둔다.
2. 원본을 보존하고 열별 단위, 기준점, 출처와 부호를 기록한다. 시간과 노면부터 맞춘 뒤 같은 의미로 확인된 신호만 추가한다. 센서 비력밖에 없다면 해당 가속도 비교는 보류한다.
3. OpenDRIVE를 읽히는 도구에서 차로 중심, 주행 방향, 입력 속도, 시작 위치와 바퀴가 실제로 만나는 높이를 확인한다. 장면 표시 성공과 물리 노면 적용 성공을 따로 기록한다. 원본 노면 표본을 재수출해 VMS와 대조한다.
4. FMI를 지원하는 제품에서는 먼저 평지의 초기 하중, 1 ms 간격, 상태 초기화와 반복성을 확인한다. CarSim FMU 연동에서는 외부 호스트가 두 모델을 각각 구동해야 하는지 확인한다. 제품마다 실제 성공한 파일, 버전, 신호와 유효 조건만 지원 목록으로 올린다.

## 5. 라이선스와 공개 범위

자체 구현의 배포 조건은 MIT를 우선 검토한다. 설치된 소프트웨어나 상용 데이터의 라이선스까지 바뀌지는 않는다. [IPG 공개 약관](https://www.ipg-automotive.com/fileadmin/data/legal/IPG_Automotive_EULA_2023.pdf)의 벤치마크 공개 조항과 실제 계약의 차이를 확인해야 한다. [VS SDK 안내](https://www.carsim.com/products/supporting/vehiclesim/vs_api.php)는 유효한 제품 라이선스를 전제로 한다. 본 검토는 해당 기관의 SDK 통합, 제3자 배포나 벤치마크 공개 권한을 확정하지 않는다.

이 저장소의 예제는 자체 합성 자료다. 상용 매뉴얼, 고객 데이터, 제조사 프로젝트와 실행 파일을 넣지 않는다. 표준 파일의 스키마 검증에는 [ASAM의 공개 검사기](https://github.com/asam-ev/qc-opendrive)를 별도 환경에서 사용했다. XSD를 배포물에 넣지 않는다. [ASAM 사용 조건](https://www.asam.net/license/)은 의존성 라이선스와 별도로 확인한다.
