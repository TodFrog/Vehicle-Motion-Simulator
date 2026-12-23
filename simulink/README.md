# Simulink에서 14자유도 전차량 실행하기

Windows x64에서 MATLAB과 Simulink R2024a Update 7의 Normal 모드로 시험했다. 모델 안의 C MEX S-Function은 CPU에서 Rust f64 차량 모델을 실행한다. Windows 묶음에는 컴파일한 MEX가 들어 있다. 단일 시뮬레이션에 Python, 웹 서버, MCP 또는 상용 차량 솔버가 필요하지 않다.

## 첫 주행

압축을 모두 풀고 MATLAB 현재 폴더를 `vms.exe`가 있는 폴더로 맞춘다. 소스에서 실행한다면 아래 빌드를 먼저 진행한다.

```matlab
addpath(fullfile(pwd,'simulink'))
vms_setup
r = vms_fullcar();
disp(max(abs(r.observations(:,3))))
runs = demo_vms();
```

- `vms_setup`은 이 세션에 MEX 경로를 추가하고 [모델](VMSFullCar14.slx)을 연다. 기본값으로 Run을 누르면 앞 왼쪽 바퀴가 40 mm 방지턱을 넘은 뒤 양쪽 바퀴가 파장이 짧아지는 노면을 따라간다.
- `vms_fullcar`는 모델을 열어 두지 않아도 된다. JSON 입력과 실행 설정은 그 시험에만 적용한다. `demo_vms(false)`는 그림 없이 두 계산 결과를 돌려준다.
- 다른 버전을 열어 놓았다면 편집한 내용을 보관한 뒤 해당 모델을 닫고 `clear vms_vehicle_sfun`을 실행한다. 다른 MEX를 잘못 읽을 때는 `which vms_vehicle_sfun -all`로 실제 경로를 확인한다.

![Simulink의 입력 5개 묶음과 차량, 피드백, 출력](VMSFullCar14.png)

## 차량과 시나리오 선택

[명령줄 생성기](../docs/catalog-cli.md)로 만든 `full-car-14@1.2.0` 파일도 읽는다. 모델의 입출력 개수는 그대로다. 모드 0과 2에서는 파일의 조향 파형과 구동 및 제동 명령을 재생한다. 모드 1과 3에서는 외부에서 각 바퀴에 내리는 명령으로 대체한다. 외부 구동 토크에 차량의 가속 페달 토크를 더하지 않는다. 시간에 따른 좌우 마찰 배율은 외부 제어 중에도 유지된다. `examples/full/driving.json`으로 이 경로를 확인할 수 있다.

### 공기저항과 실험 세션

`full-car-14@1.3.0`은 무풍 상태의 종방향 공기저항을 포함한다. [SUV 예제](../examples/full/aero.json)는 초기 속도 50 km/h(13.89 m/s), 계산 간격 1 ms, 시험 시간 5 s다. 조향과 페달을 외부 명령으로 대체해도 공기저항 계수 0.34, 정면 투영 면적 2.65 m²와 공기 밀도 1.225 kg/m³는 유지된다. 기존 1.0.0~1.2.0 입력에는 공기저항을 추가하지 않는다.

```matlab
file = fullfile(pwd,'examples','full','aero.json');
drive = vms_fullcar(file);
coast = vms_fullcar(file,Mode=1,Input=zeros(5001,20));
disp([drive.state(end,15), coast.state(end,15)])  % 종방향 속도 [m/s]
```

입력은 전차량 시험 JSON 하나다. 주변 차량, 센서, ECU와 운전자 기록을 묶은 `vms-lab` 세션 파일은 열 수 없다. 세션의 차량 조건만 추출하면 실제로 적용한 제어 명령이 사라질 수 있어 자동 변환하지 않는다. MATLAB에서 JSON 전체를 다시 인코딩하면 정수 5000000이 5e6처럼 바뀌어 정수 전용 필드의 입력 검사를 통과하지 못할 수 있다. 원본 텍스트를 유지한다.

## 입력과 결과

제어 간격 Ts는 JSON의 `solver.step_us`를 초로 바꾼 값이고, 구간 수 N은 `duration_us / step_us`이다. 초기와 마지막 시각을 포함해 입력과 출력은 N+1행이다. 각 네 열은 앞 왼쪽, 앞 오른쪽, 뒤 왼쪽, 뒤 오른쪽 순이다. [전체 신호 색인과 부호](PORTS.md)는 MATLAB처럼 1부터 센다.

| 입력 행렬 열 | 물리량 | 방향 |
|---|---|---|
| 1–4 | 바퀴 아래 가상 시험대의 높이 [m] | 위쪽이 양수 |
| 5–8 | 각 바퀴 조향각 [rad] | 좌회전이 양수 |
| 9–12 | 구동 토크 [N m] | 전진이 양수 |
| 13–16 | 제동 토크 크기 [N m] | 0 이상, 회전 반대로 작용 |
| 17–20 | 외부 현가 제어 명령 [N] | 차체에 위쪽, 차륜에 아래쪽 |

| Mode | 노면 | 조향과 토크 |
|---|---|---|
| 0 | JSON의 공간 노면 | JSON의 시간 함수 |
| 1 | JSON의 공간 노면 | 외부 입력 |
| 2 | 외부 시험대 4개 | JSON의 시간 함수 |
| 3 | 외부 시험대 4개 | 외부 입력 |

현가 제어는 모든 모드에서 가능하다. 외부 조향과 토크는 JSON의 램프를 대체한다. 시험대는 수평으로 움직이지 않는 네 개의 평판에 수직 변위를 주며 바퀴별 공간 경사는 0이다. 실제 주행 거리와 노면 기울기를 쓰려면 Mode 0 또는 1로 실행한다.

### 왼쪽 앞바퀴만 10 mm 들어 올리기

```matlab
u = zeros(4001,20);
u(501:1200,1) = 0.010;
p = vms_fullcar("examples/full/rig.json",Mode=2,Input=u);
disp([p.time_s(501:502), p.observations(501:502,[4,8])])
```

`rig.json`은 정지 상태로 시작한다. 0.25 s에 명령한 높이는 0.2505 s의 관측 열 4에 나타난다. 열 8은 같은 바퀴의 수직하중이다. `mdlOutputs`는 현재 상태와 **직전 구간에 사용한 외부 입력**으로 관측값을 구한다. 시각 0에서 직전 외부 입력은 0이다. 현재 명령은 `mdlUpdate`에서 다음 구간 동안 유지한다. 피드백에 대수 루프가 생기지 않는다. 내부 공간 노면과 프로그램된 조향은 각 계산 시점에서 다시 평가한다.

### 전후륜 역위상 조향

```matlab
u = zeros(4801,20);
u(1001:end,5:8) = repmat([0.02 0.02 -0.01 -0.01],3801,1);
s = vms_fullcar("examples/full/advanced.json",Mode=1,Input=u);
yawRate = s.state(:,20);
normalLoad = s.observations(:,8:11);
```

### 차체 속도 피드백

[실행 코드](demo_vms.m)는 54 km/h(15 m/s), Ts = 0.5 ms, 2.4 s 동안 동일한 노면에서 기본 현가와 이상적인 액추에이터가 추가된 현가를 비교한다. 장착점의 상하 속도는 작은 각도에서 vᵢ = v_z + yᵢ p − xᵢ q 이다. p와 q는 롤각속도와 피치각속도다. 예제에서 xᵢ는 앞 1.2 m, 뒤 −1.6 m이고 yᵢ는 왼쪽 0.8 m, 오른쪽 −0.8 m이다. 형상을 바꿀 때 이득도 바꾼다.

각 바퀴의 피드백은 −1,100 vᵢ N이고 ±3,500 N으로 제한한다. 이 값에 열 17–20의 외부 명령을 합쳐 `r.force_n`에 기록한다. 합산 후 허용 범위 ±20,000 N을 넘으면 중단한다. `force_n(k,:)`는 구간 k에서 쓰는 제어 명령이다. 마지막 행 뒤의 구간은 계산하지 않는다. 액추에이터의 지연과 대역폭을 포함하려면 외부 제어기 모델에서 실제 힘을 계산해 보내고, 중복을 피하기 위해 기본 피드백 이득을 0으로 둔다.

![기본 현가와 속도 피드백의 차체 수직가속도 및 앞 왼쪽 제어 명령](demo.png)

## 재검증

```matlab
report = verify_vms;
disp(report.maxScaledError)
% 새 파일로 기록할 때는 위 두 줄 대신 아래 한 줄을 사용한다.
% report = verify_vms(fullfile(pwd,'simulink-check.json'));
```

[검사 코드](verify_vms.m)는 임시 폴더에서 같은 버전의 CLI를 호출한다. 검사용으로만 CLI를 별도 실행하며, S-Function은 스텝마다 프로세스를 만들지 않는다. 두 결과는 시간 이동과 보간 없이 같은 행에서 비교한다. 각 열의 최대 절대 차이를 해당 CLI 열의 최대 절댓값과 1 중 큰 값으로 나눈 뒤 전체 열의 최대값을 취한다. 기준은 10⁻¹⁰이다.

[Windows 0.6.0 시험 기록](../docs/benchmarks/simulink-0.6.0.json)에는 공기저항과 아이오닉 5 예제를 포함한 11개 실행, 총 55,111개 시각이 있다. 기본 예제는 71개 신호, 확장 예제는 상태 36개와 관측 43개를 비교했다. 최대 정규화 차이는 0이었다. 시각 [s], 각 바퀴 조향각 [rad]과 바퀴 토크 [N m]의 최대 절대 차이도 모두 0이었다. 입력 모드 4종, 잘못된 입력 5건, 오류 후 재실행과 별도의 실험 세션 입력 거부를 확인했다. 두 경로는 같은 물리 엔진을 공유한다. 이 비교는 연동과 수치 전달을 검증하며 실차 정확도를 평가하지 않는다.

모드 1에서 SUV 예제에 외부 조향과 토크를 모두 0으로 주면 5초 후 종방향 속도가 13.1573 m/s였다. 같은 상태에서 공기저항 계수만 0으로 바꾸면 13.4109 m/s였다. 이 두 감속 시험은 위 11개 실행의 표본 수에 포함하지 않았다. 실행 파일과 MEX, 모델 중 하나라도 변경하면 새 파일 이름으로 다시 검증한다.

ROS2-W에서 타이어 접촉의 분할 한계에 도달하면 블록이 실행당 한 번 경고한다. 더 짧은 시간 간격을 지정하고 같은 시간축으로 입력을 다시 만들어 비교한다. 불안정한 RK4 단계와 범위 밖 명령은 중단한다. 하드 실시간, 코드 생성, Accelerator, Fast Restart, 운영점 복원과 서브시스템 재초기화는 지원 범위 밖이다. 전차량 연동은 이 MEX를 사용한다. `exchange/`의 FMI 2.0 FMU는 1/4 차량 전용이다.

## 소스에서 빌드

Rust MSVC, Windows SDK, Microsoft Visual C++ 2022와 MATLAB용 C 컴파일러 구성이 필요하다. Cargo 의존성을 로컬에 준비하고 명령줄에서 `cargo build --release --locked --offline -j 2 -p vms-cli`를 먼저 실행한다. 소스 루트의 MATLAB에서 아래를 실행한다. 작업 중인 모델을 저장하고 닫은 상태에서 빌드한다.

```matlab
addpath(fullfile(pwd,'simulink'))
build_vms
verify_vms
```

`build_vms.m`은 배치 실행 기능을 끈 Rust 정적 라이브러리와 C 코드로 `target/vms06-mex/vms_vehicle_sfun.mexw64`를 만든다. 어댑터나 물리 모델 소스가 바뀌면 다시 빌드한다. [MathWorks의 입력 의존성 규칙](https://www.mathworks.com/help/simulink/sfg/sssetinputportdirectfeedthrough.html), [상태 갱신](https://www.mathworks.com/help/simulink/sfg/mdlupdate.html), [S-Function 경고](https://www.mathworks.com/help/simulink/sfg/sswarning.html)를 따른다.
