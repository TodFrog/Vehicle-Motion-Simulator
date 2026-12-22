# 14-DOF hardware compute

The reference is [vms-vehicle](../vms-vehicle/MODEL.md). Each shader lane
advances one independent trajectory. Four-component vectors represent the
four wheels. The two-stage W-method and linearly implicit spin update use
the same equations as the CPU. The GPU returns the final state and reduces
heave, roll, pitch, body vertical acceleration and suspension compression by
absolute maximum, plus minimum normal load. These include the initial state
and every completed integration step. Intermediate stages are excluded.

Use the CPU reference for precise histories, long runs, very small time
steps and cases close to pass/fail thresholds. WGSL uses f32 throughout.
Accumulated position error shifts bump entry and exit. In sufficiently long
runs a small increment can round away entirely. Tire saturation, wheel lift
and brake transitions can amplify small differences. Drivers can differ in
trigonometric approximations and fused operations. Neither bitwise agreement
nor a global error bound is claimed.

The f32 backend deliberately limits a run to 100–1000 µs per tick, 40,000
ticks and 10 s. These are engineering limits on accumulated rounding, not
stability guarantees. At 10 s the time grid spacing in f32 is below 1 µs.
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
if hardware compute is unavailable. At most 8,192 vehicles occupy the device
buffers at once. Dispatches span at most 128 ticks and 262,144 vehicle-steps.
The worker waits for each submission, invokes the caller's progress callback
and yields. The callback can delay subsequent submissions or return false to
cancel. Progress counts dispatched work, including failed lanes. Errors,
out-of-range states and cancellation discard the entire result. These limits
bound submitted work, not wall time or GPU utilization.

From the repository root after loading the development environment:

```powershell
cargo test -j4 -p vms-gpu
cargo test -j4 -p vms-gpu -- --ignored --nocapture --test-threads=1
```

The second command includes CPU cross-checks and an illustrative timing
probe. Check the printed adapter name. Tests print a skip message when no
eligible hardware exists. Probe timings include uploads, synchronization
and readback, with device creation measured separately. Use repeated,
matched CPU and GPU workloads before choosing a crossover point.
