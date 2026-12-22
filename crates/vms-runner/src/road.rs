//! Narrow exchange profile: one straight road and one full-width cosine bump.
//! No proprietary project or vehicle model is encoded in the .xodr file.
use super::{Error, Plan, Result, contract::Road, digest, write_new};
use serde_json::{Value, json};
use std::fmt::Write;
use std::path::Path;
const SEGMENTS: usize = 32;

fn segment(xml: &mut String, s: f64, [a, b, c, d]: [f64; 4]) {
    writeln!(
        xml,
        r#"      <elevation s="{s}" a="{a}" b="{b}" c="{c}" d="{d}"/>"#
    )
    .unwrap();
}

/// Piecewise cubic Hermite coefficients in the *local* distance from each knot.
fn cosine_segment(i: usize, h: f64, length: f64) -> [f64; 4] {
    let delta = length / (SEGMENTS as f64);
    let point = |k: usize| {
        if k == 0 || k == SEGMENTS {
            return (0.0, 0.0);
        }
        if k == SEGMENTS / 2 {
            return (h, 0.0);
        }
        let phi = std::f64::consts::TAU * k as f64 / SEGMENTS as f64;
        (
            0.5 * h * (1.0 - phi.cos()),
            std::f64::consts::PI * h / length * phi.sin(),
        )
    };
    let (a, b) = point(i);
    let (y, g) = point(i + 1);
    let secant = (y - a) / delta;
    [
        a,
        b,
        (3.0 * secant - 2.0 * b - g) / delta,
        (b + g - 2.0 * secant) / (delta * delta),
    ]
}

pub fn export_road(plan: &Plan, revision: &str, out: &Path) -> Result<Value> {
    let Road::RaisedCosine {
        front_distance_m: s0,
        height_m: h,
        length_m: length,
        speed_kmh: speed,
    } = plan.case.road
    else {
        return Err(Error::new(
            2,
            "ROAD_UNSUPPORTED",
            "export",
            "a time series does not define road distance or width",
        ));
    };
    let minor = match revision {
        "1.4" => 4,
        "1.6" => 6,
        _ => return Err(Error::invalid("/revision", "use 1.4 or 1.6")),
    };
    let travel = speed / 3.6 * plan.case.solver.duration_us as f64 / 1e6;
    let end = s0 + length;
    let total = (travel.max(end) + 20.0).max(100.0);
    if !(0.01..=10000.0).contains(&length) || !(1e-6..=10.0).contains(&h) || total > 1e6 {
        return Err(Error::new(
            2,
            "ROAD_OUT_OF_RANGE",
            "export",
            "outside the simple road profile bounds",
        ));
    }
    let mut xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<OpenDRIVE>
  <header revMajor="1" revMinor="{minor}" name="VMS bump" version="1.00" north="3.5" south="-3.5" east="{total}" west="0" vendor="VMS"/>
  <road name="Straight" length="{total}" id="1" junction="-1">
    <planView>
      <geometry s="0" x="0" y="0" hdg="0" length="{total}"><line/></geometry>
    </planView>
    <elevationProfile>
"#
    );
    if s0 > 0.0 {
        segment(&mut xml, 0.0, [0.0; 4]);
    }
    for i in 0..SEGMENTS {
        let s = s0 + length * (i as f64 / SEGMENTS as f64);
        segment(&mut xml, s, cosine_segment(i, h, length));
    }
    segment(&mut xml, end, [0.0; 4]);
    xml.push_str(
        r#"    </elevationProfile>
    <lanes>
      <laneSection s="0">
        <left>
          <lane id="1" type="driving" level="false">
            <width sOffset="0" a="3.5" b="0" c="0" d="0"/>
          </lane>
        </left>
        <center>
          <lane id="0" type="none" level="false"/>
        </center>
        <right>
          <lane id="-1" type="driving" level="false">
            <width sOffset="0" a="3.5" b="0" c="0" d="0"/>
          </lane>
        </right>
      </laneSection>
    </lanes>
  </road>
</OpenDRIVE>
"#,
    );
    write_new(out, xml.as_bytes())?;
    Ok(
        json!({"schema_version":"1.0","kind":"export-road","status":"exported","format":"OpenDRIVE",
        "revision":revision,"path":out.to_string_lossy(),"sha256":digest(xml.as_bytes()),
        "plan_hash":plan.hash(),"length_m":total,"bump_start_m":s0,"bump_length_m":length,
        "height_m":h,"segments":SEGMENTS,"lane_width_m":3.5,"vendor_import_verified":false}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn elevation_and_slope_meet_at_all_knots() {
        let length = 1.5;
        let h = 0.02;
        let dx = length / SEGMENTS as f64;
        let mut prev = (0.0f64, 0.0f64);
        for i in 0..SEGMENTS {
            let [a, b, c, d] = cosine_segment(i, h, length);
            assert!((a - prev.0).abs() < 1e-12 && (b - prev.1).abs() < 1e-12);
            let value = |s: f64| a + s * (b + s * (c + s * d));
            for j in 0..=32 {
                let ds = dx * (j as f64 / 32.);
                let expected =
                    h * 0.5 * (1.0 - ((i as f64 * dx + ds) * std::f64::consts::TAU / length).cos());
                assert!((value(ds) - expected).abs() < 4e-8);
            }
            prev = (value(dx), b + dx * (2. * c + 3. * dx * d));
        }
        assert!(prev.0.abs() < 1e-12 && prev.1.abs() < 1e-12);
    }
}
