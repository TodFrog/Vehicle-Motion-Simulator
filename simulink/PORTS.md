# Full-car block for Simulink

The Level-2 C MEX S-function links the CPU/f64 Rust solver statically. Windows x64, MATLAB and Simulink R2024a, a configured Microsoft Visual C++ 2022 C compiler and Rust MSVC edition 2024 tooling are the target. The block is for normal desktop simulation. Its step is model time. There is no real-time deadline guarantee, GPU dispatch, code generation, accelerator, operating point restore, Fast Restart or enabled-subsystem reset support.

## Build and configure

From the repository root in MATLAB with the Rust toolchain and Cargo dependencies available to that process:

```matlab
root = pwd;
addpath(fullfile(root,'simulink'))
build_vms
addpath(fullfile(root,'target','vms06-mex'))
vms_case_json = fileread(fullfile(root,'examples','full','bump.json'));
vms_mode = 0;
cfg = jsondecode(vms_case_json);
Ts = cfg.solver.step_us * 1e-6;
Tend = cfg.solver.duration_us * 1e-6;
```

Stop simulations and clear the unloaded block's MEX with `clear vms_vehicle_sfun` before rebuilding. The build function only compiles. Use a standard S-Function block with FunctionName `vms_vehicle_sfun` and Parameters `vms_case_json, vms_mode`. Both parameters are nontunable. Supply a MATLAB char row of JSON text (UTF-8 encoding up to 8 MiB, no embedded NUL) and a real numeric scalar integer. The entire JSON must pass the same full-case parser as the CLI, including settings overridden at run time.

Use fixed-step discrete (no continuous states), single tasking, start 0, step Ts and stop Tend. Use real double, one-dimensional vectors. A width-20 Constant with value `zeros(1,20)` and vector interpretation enabled replays the case in mode 0. Check the first output at 0 and the last at Tend. Log without decimation.

For CLI CSV comparison use one row per sample, time in seconds in column vector `t`, state matrix `x` and observation matrix `y`. The extended format appends the eight new states after the observations.

| Model | Example | CSV column order |
|---|---|---|
| 1.0.0 | bump.json | `[t, x(:,1:28), y]` |
| 1.1.0 | advanced.json | `[t, x(:,1:28), y, x(:,29:36)]` |
| 1.2.0 | driving.json | `[t, x(:,1:28), y, x(:,29:36)]` |
| 1.3.0 | aero.json | `[t, x(:,1:28), y, x(:,29:36)]` |
| 1.4.0 | ioniq5.json | `[t, x(:,1:28), y, x(:,29:36)]` |

The input is a standalone `full-car-14` case. Drag in still air is enabled when the case contains `vehicle.aero`, which models 1.3.0 and 1.4.0 accept. It supplies `cd`, `front_area_m2` and `density_kg_m3`. Replacing the wheel commands does not disable drag. The block rejects a `vms-lab` session. It does not run the lab controller and sensors or replay stored frames. Keep the original JSON text for integer microseconds and seeds. MATLAB re-encoding can turn integers into exponential notation rejected by the strict integer parser.

## Input port (20)

All indices are one-based. Every quartet in this document follows front left, front right, rear left, rear right. Mode bit 1 (value 1) overrides the case steering and torques. Bit 2 (value 2) overrides the road. Mode 0 keeps both internal, 1 replaces commands, 2 replaces road, 3 replaces both. Actuator force is always active.

| Index | Signal | Unit and active range | Positive direction |
|---|---|---|---|
| 1–4 | road_m | m, ±0.3 | upward plate height |
| 5–8 | steer_rad | rad, ±π/4 | wheel turns left |
| 9–12 | drive_nm | N m, ±10000 | drives forward |
| 13–16 | brake_nm | N m, 0 to 20000 | magnitude opposing wheel rotation |
| 17–20 | actuator_n | N, ±20000 | ideal force upward on body and downward on wheel |

External heights represent independent flat plates with zero spatial slope. For a spatial road evaluated at wheel positions, use the JSON profile and mode 0 or 1. An external road jump can produce a contact force jump. No interpolation, actuator dynamics, travel protection or command saturation is added by the bridge.

## Output port 1 (36 states)

| Index | Quantity in order | Unit |
|---|---|---|
| 1–3 | global X, global Y, body heave from static equilibrium | m |
| 4–6 | roll (left side up), pitch (nose down), unwrapped yaw (left turn) | rad |
| 7–10 | wheel centre heave from equilibrium | m |
| 11–14 | accumulated wheel rotation | rad |
| 15–17 | body velocity in heading frame, forward, left, up | m/s |
| 18–20 | roll, pitch, yaw angle rates | rad/s |
| 21–24 | wheel vertical velocity | m/s |
| 25–28 | spin, positive rolling forward | rad/s |
| 29–32 | contact deflection along wheel | m |
| 33–36 | contact deflection left of wheel | m |

The last eight states remain zero for the baseline tire.

## Output port 2 (43 observations)

| Index | Quantity in order | Unit |
|---|---|---|
| 1–3 | sprung centre inertial acceleration in heading frame, forward, left, up | m/s² |
| 4–7 | road height | m |
| 8–11 | normal contact load | N |
| 12–15 | longitudinal tire force along wheel | N |
| 16–19 | lateral tire force left of wheel | N |
| 20–23 | slip ratio, positive driving | 1 |
| 24–27 | slip angle, positive for leftward force in steady slip | rad |
| 28–31 | suspension compression from equilibrium | m |
| 32–35 | total suspension force on body, positive up | N |
| 36–39 | net drive and brake torque | N m |
| 40–43 | wheel steering angle | rad |

## Causality and failures

At time k Ts, mdlOutputs returns x[k] and observations evaluated at x[k] with external values from the preceding interval. At k = 0 these external values are zero. Internal road and command ramp are evaluated at the current state and time. There is no direct feedthrough. For example, steering applied at 0 in mode 1 first appears on output 2 channels 40–43 at Ts. The controller can use both outputs to compute the next input without an algebraic loop.

mdlUpdate checks all 20 values for finiteness, even unused channels. It validates active bounds and solver constraints including brake stability. It holds the new external values through all stages of one interval [k Ts, (k+1) Ts). At the configured final tick an update, if called, validates inputs and does no integration. Time mismatch above 1e-10 s, invalid case, input, numerical state, nonfinite observations or invalid instance stops simulation. Correct the source and rerun from zero. A failed state check leaves the preceding state intact. Each block owns independent state until termination. Calls are serialized within the MEX. A trapped Rust panic can poison the registry and require unloading the MEX after stopping all instances.

The C ABI is internal. The caller supplies live, correctly sized, aligned and disjoint buffers. Null pointers, wrong counts, detectable overlap, stale keys and misalignment are rejected. Foreign allocation validity cannot be proven by the callee.

MathWorks API references for [direct feedthrough](https://www.mathworks.com/help/simulink/sfg/sssetinputportdirectfeedthrough.html), [discrete updates](https://www.mathworks.com/help/simulink/sfg/mdlupdate.html), [termination](https://www.mathworks.com/help/simulink/sfg/ss_option_call_terminate_on_exit.html) and [operating point restrictions](https://www.mathworks.com/help/simulink/sfg/sssetoperatingpointcompliance.html).
