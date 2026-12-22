"""Calibrate steady pure slips on published test curves, never the red predictions.

Danhua Xia, Qianjin Liu & Dang Lu (2022), Machines 10, 791, Figs A1/A2.
https://doi.org/10.3390/machines10090791 (CC BY 4.0).
The blue traces are digitized, restricted to symmetric slip windows and
reduced to the centres of the visible bands. See docs/slip.md.
No images or extracted measurements are included. --download is opt-in.
"""
import argparse
import csv
from hashlib import sha256
from io import BytesIO
import json
import os
from pathlib import Path
import subprocess
from urllib.request import urlopen

import numpy as np
from PIL import Image
from scipy.optimize import least_squares

ROOT = Path(__file__).resolve().parents[1]
BASE = "https://mdpi-res.com/machines/machines-10-00791/article_deploy/html/images/machines-10-00791-g0A"
SHA = ("5ff11aa493b100a9efab3a76ad8f0f5cd96e26b8930ef57f4956cdc7580cb8a5",
       "b7727f74d25e95657b4de77ee5930e2322ac300bc96fe6732c0482665241691b")
# Zero-based plot box centres (left, right, top, bottom) and vertical axis endpoints in N.
# In all six panels the label at the left edge is -0.3 and the right edge +0.3.
PANELS = (
    ((179,1253.5,90.5,939,2500,-2500), (1647.5,2722,90.5,939,6000,-6000),
     (3121,4263,33.5,934,10000,-8000)),
    ((179,1254,50,898,2500,-2500), (1632.5,2707.5,50,898,5000,-5000),
     (3087,4161.5,50,898,8000,-8000)),
)
LOADS = np.array([1850.,4600.,7360.])
FIT = [0,2]
HOLD = 1
NOMINAL = LOADS[HOLD]
EDGES = [[0.,.02,.08,.29],[0.,.04,.12,.25]]
N = 10  # per band per sign. Same weights for each sign, load and band.
SPEED = 60/3.6  # bench setting to evaluate the near-zero velocity regularizer
SHRINK = SPEED / np.hypot(SPEED, .01)
LOW = [.1, 0., 1., 0., 1., -20.]
HIGH = [3., 2., 100., 5., 1.9, 1.]
DEFAULT = [[1.1,.1,22.,.05,1.6,0.], [1.05,.18,18.,.5,1.35,-.5]]
STARTS = [[1.,.1,25.,.1,1.1,-3.], [1.15,.3,18.,.5,1.35,-.5],
          [1.05,.15,30.,.05,1.6,0.], [1.2,.5,35.,1.,1.85,.85]]


def get_mask(axis, args):
    name = f"g0A{axis+1}.png"
    if args.download:
        with urlopen(f"{BASE}{axis+1}.png", timeout=60) as response:
            data = response.read(16*1024*1024)
    else:
        data = (args.source_dir/name).read_bytes()
    if sha256(data).hexdigest() != SHA[axis]:
        raise ValueError(f"Source changed. Check axis calibration for {name}.")
    rgb = np.asarray(Image.open(BytesIO(data)).convert("RGB"))
    # Do not take anything from the red prediction. Exclude the upper
    # right legend separately, also in A1(c) where it lies lower.
    mask = (rgb[:,:,2]>175) & (rgb[:,:,0]<90) & (rgb[:,:,1]<90)
    legends = (((945,1205,229,318), (2413,2674,229,318), (3935,4212,309,403)),
               ((945,1206,67,155), (2398,2659,67,155), (3851,4113,67,155)))
    for left, right, top, bottom in legends[axis]:
        mask[top:bottom,left:right] = False
    return mask


def figure_grid(axis):
    edges = EDGES[axis]
    magnitude = np.concatenate([a+(b-a)*(np.arange(N)+.5)/N
                                for a,b in zip(edges,edges[1:])])
    return np.concatenate([-magnitude,magnitude])


def read_curves(axis, mask, x_shift=0, y_shift=0):
    """Return midline and half-span in N, with one highlighted column per abscissa."""
    grid = figure_grid(axis)
    mid, spread = [], []
    for left, right, top, bottom, high, low in PANELS[axis]:
        columns = np.rint(left+(grid+.3)*(right-left)/.6).astype(int) + x_shift
        yy = np.arange(int(np.ceil(top)),int(np.floor(bottom))+1)
        row, half = [], []
        for x in columns:
            y = yy[mask[yy,x]]
            if len(y)==0:
                raise ValueError(f"No blue test pixels at x={x}. No interpolation is allowed.")
            a, b = y[0]+y_shift, y[-1]+y_shift
            scale = (high-low)/(bottom-top)
            row.append(high-(.5*(a+b)-top)*scale)
            # Includes line thickness, not a confidence interval or a repeat count.
            half.append(.5*(b-a)*scale)
        mid.append(row)
        spread.append(half)
    measured = np.array(mid)
    if not np.all(np.median(measured.reshape(3,2,-1),axis=2) * [-1,1] * (1-2*axis)>0):
        raise ValueError("Unexpected test orientation or missing legend mask")
    return measured, np.asarray(spread)


def slips(axis, wheel_denominator=False):
    t = figure_grid(axis)
    if axis == 1:
        return -np.tan(t)
    # Kappa on the graph vs Sx in Eq. 5. Evaluate both conventions.
    return t/(1-t) if wheel_denominator else t


def force(coef, slip, loads=LOADS, nominal=NOMINAL):
    """Independent formula for fast fitting. Acceptance uses the Rust implementation."""
    f = loads[:, None]
    m, q, k, e, c, curvature = coef
    peak = f*m*(1+q)/(1+q*f/nominal)
    stiffness = f*k*(1+e)/(1+e*f/nominal)
    z = SHRINK * slip * stiffness / (c*peak)
    return peak*np.sin(c*np.arctan((1-curvature)*z + curvature*np.arctan(z)))


def fit(slip, measurements):
    train_loads = LOADS[FIT]
    def residual(p):
        return ((force(p,slip,train_loads)-measurements)/train_loads[:,None]).ravel()
    # Fixed start order, first minimum on ties. No hold-out values in the objective.
    trials = [least_squares(residual, initial, bounds=(LOW,HIGH), x_scale='jac',
                           max_nfev=1000, ftol=1e-11, xtol=1e-11, gtol=1e-11)
              for initial in STARTS]
    good = [r for r in trials if r.success and np.isfinite(r.cost)]
    if not good:
        raise ValueError("Pure slip fit failed")
    best = min(good, key=lambda r:r.cost)
    return best.x, dict(active_bounds=best.active_mask.tolist(),
                        converged_starts=len(good),
                        train_rmse_per_load=float(np.sqrt(2*best.cost/best.fun.size)))


def as_tire(axis, values):
    end = "xy"[axis]
    names = [f"peak_{end}", f"peak_load_{end}", f"stiffness_{end}",
             f"stiffness_load_{end}", f"shape_{end}", f"curvature_{end}"]
    return dict(nominal_load_n=NOMINAL, **dict(zip(names,values,strict=True)))


def evaluate_rust(exe, tire, axis, slip):
    grid = dict(speed_mps=SPEED, friction=1.,loads_n=LOADS.tolist(),
                slip_ratios=slip.tolist() if not axis else [0.],
                slip_angles_rad=np.arctan(slip).tolist() if axis else [0.])
    req = json.dumps(dict(tire=tire,tire_grid=grid))
    p = subprocess.run([exe,"-"],input=req,text=True,capture_output=True,timeout=120)
    if p.returncode:
        raise RuntimeError(f"bench failed: {p.stderr} {p.stdout[:700]}")
    bench = json.loads(p.stdout)
    if not bench["passed"] or len(bench["tire"]) != len(slip)*len(LOADS):
        raise ValueError("Rust tire bench failed")
    points = bench["tire"]
    for k,row in enumerate(points):
        if row["load_n"] != LOADS[k//len(slip)]:
            raise ValueError("Load order mismatch")
        v = np.tan(row["slip_angle_rad"]) if axis else row["slip_ratio"]
        if abs(v-slip[k%len(slip)])>1e-12:
            raise ValueError("Slip order mismatch")
    return np.array([p["steady_force_n"][axis] for p in points]).reshape(len(LOADS),-1)


def scores(errors):
    return dict(rmse_n=float(np.sqrt(np.mean(errors**2))),
                bias_n=float(np.mean(errors)),
                max_abs_n=float(np.max(np.abs(errors))),
                rmse_over_load=float(np.sqrt(np.mean(errors**2))/NOMINAL))


def compare(exe, axis, mask, wheel_denominator=False):
    slip = slips(axis, wheel_denominator)
    mid, spread = read_curves(axis,mask)
    # Synthetic recovery, with a known tyre chosen before the real fit.
    exact = force(DEFAULT[axis],slip)
    recovered,_ = fit(slip,exact[FIT])
    synthetic_error = np.max(np.abs(force(recovered,slip)-exact))
    if synthetic_error>1e-3:
        raise ValueError(f"Synthetic calibration regression {synthetic_error} N")
    params, info = fit(slip,mid[FIT])
    tire = as_tire(axis,params)
    predicted = evaluate_rust(exe,tire,axis,slip)
    max_solver_error = np.max(np.abs(predicted-force(params,slip)))
    if max_solver_error > 1e-6:
        raise ValueError(f"Optimizer formula differs from the Rust solver by {max_solver_error} N")
    baseline = evaluate_rust(exe,{},axis,slip)
    if np.max(np.abs(baseline-force(DEFAULT[axis],slip,nominal=4000.))) > 1e-6:
        raise ValueError("Default coefficient mismatch")
    fraction = (NOMINAL-LOADS[0])/(LOADS[2]-LOADS[0])
    interpolant = NOMINAL*((1-fraction)*mid[0]/LOADS[0] + fraction*mid[2]/LOADS[2])
    error = predicted[HOLD]-mid[HOLD]
    groups = error.reshape(2,3,N)
    checks = dict(fitted=scores(error), standard=scores(baseline[HOLD]-mid[HOLD]),
                  interpolated=scores(interpolant-mid[HOLD]),
                  negative_plot_slip=scores(groups[0]), positive_plot_slip=scores(groups[1]),
                  bands=[scores(groups[:,k,:]) for k in range(3)])
    if not wheel_denominator:
        checks['odd_model_rmse_floor_n'] = np.sqrt(np.mean(mid[HOLD].reshape(2,-1).mean(axis=0)**2))
    sensitivity = {}
    for case, dx, dy, sign in (('left',-1,0,0), ('right',1,0,0),
                                ('up',0,-1,0), ('down',0,1,0),
                                ('lower_edge',0,0,-1), ('upper_edge',0,0,1)):
        moved, width = read_curves(axis, mask, dx, dy)
        alt, _ = fit(slip, (moved+sign*width)[FIT])
        sensitivity[case] = dict(parameters=as_tire(axis,alt),
                                 rmse_to_original_centre_n=scores(
                                     force(alt,slip)[HOLD]-mid[HOLD])["rmse_n"])
    return dict(parameters=tire, fit=info, holdout=checks,
                force_peak_abs_n_by_load=np.max(np.abs(predicted),axis=1).tolist(),
                max_test_band_half_width_n_by_load=np.max(spread,axis=1).tolist(),
                synthetic_recovery_max_abs_n=synthetic_error,
                rust_max_abs_n=max_solver_error, digitization_sensitivity=sensitivity)


def write_table(path, x, y):
    """Optional local CC BY adaptation in the same convention as fit_tire.py."""
    with path.open("x", encoding="utf-8", newline="") as out:
        writer = csv.writer(out)
        writer.writerow(["split", "axis", "fz_n", "kappa", "alpha_rad", "force_n"])
        for axis, mask in enumerate((x, y)):
            centre, _ = read_curves(axis, mask)
            for i, load in enumerate(LOADS):
                split = "validation" if i == HOLD else "calibration"
                for s, f in zip(figure_grid(axis), centre[i], strict=True):
                    writer.writerow([split, "xy"[axis], load, s if not axis else 0.,
                                     -s if axis else 0., f])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--download",action="store_true")
    source.add_argument("--source-dir",type=Path,help="folder containing g0A1.png and g0A2.png")
    parser.add_argument("--bench",type=Path,default=ROOT/"target/release/examples"/
                        ("bench.exe" if os.name=="nt" else "bench"))
    parser.add_argument("--out",type=Path,help="new local JSON report, otherwise stdout")
    parser.add_argument("--out-csv", type=Path, help="optional local test table for fit_tire.py (CC BY 4.0)")
    args = parser.parse_args()
    if args.out and args.out.exists():
        parser.error("output already exists")
    if args.out_csv and (args.out_csv.exists() or
                         (args.out and args.out_csv.resolve() == args.out.resolve())):
        parser.error("choose a separate new CSV path")
    x,y = [get_mask(i,args) for i in range(2)]
    exe = args.bench.resolve()
    result = dict(source="D. Xia, Q. Liu and D. Lu (2022), Machines 10, 791, Figs A1/A2",
                  doi="https://doi.org/10.3390/machines10090791",
                  license="https://creativecommons.org/licenses/by/4.0/",
                  method="Blue Test pixel-band midlines, fixed grid and equal signed slip-band weights",
                  image_sha256=SHA, bands=EDGES, points_per_band_per_sign=N,
                  training_n=LOADS[FIT].tolist(), comparison_n=NOMINAL,
                  x=compare(exe,0,x), y=compare(exe,1,y),
                  x_if_figure_uses_eq5=compare(exe,0,x,True))
    text = json.dumps(result,indent=2,allow_nan=False)
    if args.out_csv:
        write_table(args.out_csv, x, y)
    if args.out:
        with args.out.open("x",encoding="utf-8") as output:
            output.write(text+"\n")
    else:
        print(text)


if __name__ == "__main__":
    main()
