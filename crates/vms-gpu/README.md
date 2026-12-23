# 14-DOF hardware compute

The reference is [vms-vehicle](../vms-vehicle/MODEL.md). Each shader lane
advances one independent trajectory. Four-component vectors represent the
four wheels. The two-stage W-method and linearly implicit spin update use
the same equations as the CPU. The GPU returns the final state and reduces
heave, roll, pitch, body vertical acceleration and suspension compression by
absolute maximum, plus minimum normal load. These include the initial state
and every completed integration step. Intermediate stages are excluded.

The last component of the packet's `enabled` vector stores the optional
still-air drag factor ρ Cd A / 2 in kg/m. It is zero for legacy inputs.
At each integration stage the shader subtracts this factor times vx |vx|
from the longitudinal force at the sprung CG, including in reverse.

Each case selects its front/rear tires and suspensions independently.
The transient tire adds eight contact deflections (m), all zero for the
brush model. Its W-method solves one 2×2 system per wheel for spin and
longitudinal deflection, and one scalar equation for lateral deflection.
The force ellipse uses the actual normal load even when relaxation uses
its load floor. Rolling resistance acts on the wheel. Suspension forces
include the paired left/right anti-roll term. The optional speed correction
uses each axle's capped wheel-frame speed in the lateral decay, elastic
force, viscous force and slip input.

Transient tires use the same dyadic contact refinement as `integrate` in
the CPU model. At most 64 accepted substeps and 63 rejected predictors
fit one tick. A rejected predictor updates neither state nor compensated
sums. Only the outer clock contributes to the reported peaks. Precision
can change an individual split decision near a threshold.

If a predictor still requests a split at 1/64 of a tick, the solver accepts
that trial and flags its outer interval. `intervals_at_limit` counts these
intervals once each, even across dispatches. Zero is omitted from serialized
case metrics. A warning preserves the result and calls for a smaller step
and a convergence check. It is independent of CPU/GPU tolerance and range
failures. Benchmark `refinement_warnings` identifies affected case indices
and the maximum count for each backend across cold and repeated runs.
It is omitted when neither backend encountered the limit.

`Gpu::run_with` and `vms_compute::Cases::Profiled` share a single read-only
uniformly spaced Hermite table across all cases and tiles. Each stage
samples elevation and slope at each wheel's global X minus a. Side follows
wheel identity. This replaces the raised cosine. The batch API handles
open-loop inputs only. Use CPU for external feedback and RK4.

At each accepted state including both endpoints, each wheel's instantaneous
global X velocity times the integration step must fit one profile interval
in magnitude. An active damped bump or rebound stop may penetrate at most
0.10 m past its gap. The shader allows a relative rounding margin of 1e-6
on these comparisons. The CPU uses 1e-9 for road travel and no margin for
stop depth. Near either boundary, verify the full batch on CPU. GPU runs
through 10 s normally recheck only a sample. Both W-method implementations check
accepted internal states using the outer step for the profile guard.
Rounding and split decisions can differ near either boundary.

The compute dispatcher checks all 36 final channels and six reductions on
audited trajectories. The benchmark compares every case. Final XY uses
a 0.01 m Euclidean limit. Other endpoints use an absolute allowance plus
0.005 times the absolute CPU value. The allowances are 0.0001 m for heaves,
0.0001 rad for body angles, 0.01 rad for wheel angles, 0.002 m/s for linear
velocities, 0.002 rad/s for roll and pitch rates, 0.0002 rad/s for yaw rate,
0.02 rad/s for spins and 0.00001 m for contact deflections. These checks
cover endpoints and reductions only. Auto mode recomputes on CPU after a
failed audit. Explicit GPU mode returns an error.

Use the CPU reference for precise histories, long runs, very small time
steps and cases close to pass/fail thresholds. WGSL uses f32 throughout.
Accumulated position error shifts bump entry and exit. In sufficiently long
runs a small increment can round away entirely. Tire saturation, wheel lift
and brake transitions can amplify small differences. Drivers can differ in
trigonometric approximations and fused operations. Neither bitwise agreement
nor a global error bound is claimed.

The f32 full-car backend limits a run to 100–1000 µs per tick, 40,000
ticks and 15 s. These engineering limits control accumulated rounding.
They do not guarantee stability. Through 15 s the spacing of adjacent f32
times remains below 1 µs. It doubles at 16 s. A 13 s run needs a step
of at least 325 µs to fit the tick limit, and 15 s needs at least 375 µs.

For full-car batches longer than 10 s, automatic dispatch goes directly to
CPU f64. Explicit GPU dispatch checks every result against CPU f64 before
ranking. An incomplete or out-of-tolerance batch fails. Benchmark mode compares
every case on every pass, reporting discrepancies for diagnosis. Its speed
ratios compare separate backend passes and exclude the compulsory CPU pass
in an explicit GPU run. Use the dispatcher's elapsed time for end-to-end cost.
The low-level shader API returns unaudited trajectories. User-facing callers
must use the compute dispatcher. Quarter-car limits are separate.

The kernel carries a small residual across ticks and dispatches for X, Y,
horizontal velocities and wheel angles. The coarse and residual parts are
recombined at each evaluation. The binary carry grids (1/32 m, 1/32 m/s
and 1/8 rad) do not quantize the reported motion to these intervals.

The ratio of total unsprung mass to sprung mass is capped at 15. Thus
1 − m4/M ≥ 1/16 for the elimination in the body acceleration solves,
limiting cancellation in those subtractions to four bits. All CPU model
checks still apply. Use CPU f64 outside these GPU limits. GPU integration
implements the default W-method only.

Run on a worker thread. Adapter selection prefers discrete hardware then
integrated hardware, with Vulkan preferred within a class. Use the CPU path
if hardware compute is unavailable. The wgpu instances live as long as the
process, because the NVIDIA Vulkan driver can crash when the last instance is
destroyed on a busy CPU. Devices are created and dropped per batch. At most 8,192 vehicles occupy the device
buffers at once. Dispatches span at most 128 ticks and 262,144 vehicle-steps
(131,072 with nonlinear suspensions). Batches with any transient tire
are limited to 32 ticks and 16,384 vehicle-steps per dispatch to leave
room for simultaneous contact transitions.
The worker waits for each submission, invokes the caller's progress callback
and yields. The callback can delay subsequent submissions or return false to
cancel. Progress counts dispatched work, including failed lanes. Errors,
out-of-range states and cancellation discard the entire result. These limits
bound submitted work, not wall time or GPU utilization.

From the repository root after loading the development environment:

```powershell
cargo test --offline -j4 -p vms-gpu -p vms-compute
cargo test --offline -j4 --release -p vms-gpu -p vms-compute -- --ignored --nocapture --test-threads=1
```

The second command includes CPU cross-checks and an illustrative timing
probe. Check the printed adapter name. Tests print a skip message when no
eligible hardware exists. Probe timings include uploads, synchronization
and readback, with device creation measured separately. The pipeline
specialized for brush and linear suspension or the more general pipeline
is compiled during device setup for the selected batch. Use repeated,
matched CPU and GPU workloads before choosing a crossover point.
