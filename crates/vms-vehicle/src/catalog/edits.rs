//! Edits of the parameters that survive another choice.

use crate::{Aero, Params, Suspension, Tire};

// Both macros destructure without `..`, so a new model field that is missing
// here does not compile.
macro_rules! axle_fields {
    ($merge:ident, $edited:ident, $ty:ident, $prefix:literal, [$($f:ident),+ $(,)?]) => {
        fn $merge(old: &$ty, edited: &$ty, new: &$ty) -> $ty {
            let $ty { $($f: _),+ } = *new;
            $ty { $($f: pick(&old.$f, &edited.$f, &new.$f)),+ }
        }

        fn $edited(base: &[$ty; 2], edited: &[$ty; 2], out: &mut Vec<&'static str>) {
            $(if base[0].$f != edited[0].$f {
                out.push(concat!($prefix, "/0/", stringify!($f)));
            })+
            $(if base[1].$f != edited[1].$f {
                out.push(concat!($prefix, "/1/", stringify!($f)));
            })+
        }
    };
}
macro_rules! car_fields {
    ($($f:ident),+ $(,)?) => {
        /// Moves edits to another choice: a value that differs from `old` is
        /// kept, any other value comes from `new`. `old` must be the
        /// parameters that `edited` started from.
        pub fn rebase(old: &Params, edited: &Params, new: &Params) -> Params {
            let Params { design, aero: _, tire: _, suspension: _, $($f: _),+ } = *new;
            Params {
                design,
                aero: match (old.aero, edited.aero, new.aero) {
                    (Some(o), Some(e), Some(n)) => Some(Aero {
                        cd: pick(&o.cd, &e.cd, &n.cd),
                        front_area_m2: pick(&o.front_area_m2, &e.front_area_m2, &n.front_area_m2),
                        density_kg_m3: pick(&o.density_kg_m3, &e.density_kg_m3, &n.density_kg_m3),
                    }),
                    _ => pick(&old.aero, &edited.aero, &new.aero),
                },
                tire: axles(&old.tire, &edited.tire, &new.tire, merge_tire),
                suspension: axles(
                    &old.suspension, &edited.suspension, &new.suspension, merge_suspension,
                ),
                $($f: pick(&old.$f, &edited.$f, &new.$f)),+
            }
        }

        /// Paths of the edited values, relative to `/vehicle/` in a case file.
        /// A model that was switched on or off counts as one edit.
        pub fn edited_fields(base: &Params, edited: &Params) -> Vec<&'static str> {
            let Params { design: _, aero, tire, suspension, $($f),+ } = base;
            let mut out = Vec::new();
            $(if *$f != edited.$f {
                out.push(stringify!($f));
            })+
            match (aero, edited.aero) {
                (Some(a), Some(b)) => {
                    if a.cd != b.cd { out.push("aero/cd"); }
                    if a.front_area_m2 != b.front_area_m2 { out.push("aero/front_area_m2"); }
                    if a.density_kg_m3 != b.density_kg_m3 { out.push("aero/density_kg_m3"); }
                }
                (None, None) => {}
                _ => out.push("aero"),
            }
            match (tire, &edited.tire) {
                (Some(a), Some(b)) => edited_tire(a, b, &mut out),
                (None, None) => {}
                _ => out.push("tire"),
            }
            match (suspension, &edited.suspension) {
                (Some(a), Some(b)) => edited_suspension(a, b, &mut out),
                (None, None) => {}
                _ => out.push("suspension"),
            }
            out
        }
    };
}

fn pick<T: PartialEq + Copy>(old: &T, edited: &T, new: &T) -> T {
    if old == edited { *new } else { *edited }
}

fn axles<T: PartialEq + Copy>(
    old: &Option<[T; 2]>,
    edited: &Option<[T; 2]>,
    new: &Option<[T; 2]>,
    merge: fn(&T, &T, &T) -> T,
) -> Option<[T; 2]> {
    match (old, edited, new) {
        (Some(o), Some(e), Some(n)) => Some(std::array::from_fn(|i| merge(&o[i], &e[i], &n[i]))),
        _ => pick(old, edited, new),
    }
}

axle_fields!(
    merge_tire,
    edited_tire,
    Tire,
    "tire",
    [
        nominal_load_n,
        peak_x,
        peak_y,
        peak_load_x,
        peak_load_y,
        stiffness_x,
        stiffness_y,
        stiffness_load_x,
        stiffness_load_y,
        shape_x,
        shape_y,
        curvature_x,
        curvature_y,
        carcass_x_n_per_m,
        carcass_y_n_per_m,
        damping_x_n_s_per_m,
        damping_y_n_s_per_m,
        relaxation_speed_y_s_per_m,
        relaxation_cap_mps,
        rolling_constant,
        rolling_linear_s_per_m,
        rolling_quartic_s4_per_m4,
        low_speed_mps,
    ]
);
axle_fields!(
    merge_suspension,
    edited_suspension,
    Suspension,
    "suspension",
    [
        spring_n_per_m,
        compression_low_n_s_per_m,
        compression_high_n_s_per_m,
        compression_knee_mps,
        rebound_low_n_s_per_m,
        rebound_high_n_s_per_m,
        rebound_knee_mps,
        bump_gap_m,
        rebound_gap_m,
        bump_stop_n_per_m,
        rebound_stop_n_per_m,
        stop_blend_m,
        stop_damping_s_per_m,
        anti_roll_n_per_m,
    ]
);
car_fields!(
    a_m,
    b_m,
    track_m,
    cg_height_m,
    sprung_mass_kg,
    unsprung_mass_kg,
    roll_inertia_kg_m2,
    pitch_inertia_kg_m2,
    yaw_inertia_kg_m2,
    wheel_spin_inertia_kg_m2,
    wheel_radius_m,
    spring_n_per_m,
    damper_n_s_per_m,
    tire_n_per_m,
    mu,
    longitudinal_stiffness_per_load,
    front_cornering_stiffness_per_load,
    rear_cornering_stiffness_per_load,
    slip_speed_mps,
);
