use super::DRIVER_LIMIT;
use crate::control::driver::{Wrong, check_rows};
use crate::experiment::{Driver, MAX_DRIVER_SAMPLES, Pedals};
use std::path::Path;

const HEADER: &str = "time_s,steering,throttle,brake";

fn validate(samples: &[Pedals]) -> Result<(), String> {
    if !(2..=MAX_DRIVER_SAMPLES).contains(&samples.len()) {
        return Err(format!("driver CSV requires 2..={MAX_DRIVER_SAMPLES} rows"));
    }
    // The first row of the file holds the names.
    check_rows(samples).map_err(|(i, wrong)| match wrong {
        Wrong::Time => format!(
            "driver CSV row {}: time_s must start at 0 and increase strictly",
            i + 2
        ),
        Wrong::Share { name, low } => {
            format!("driver CSV row {}: {name} must be in [{low},1]", i + 2)
        }
    })
}

/// Numeric CSV only. Quoted, blank, extra and missing cells are errors.
pub fn read_driver(path: &Path) -> Result<Driver, String> {
    let data = vms_runner::read_file(path, DRIVER_LIMIT).map_err(|e| e.to_string())?;
    let raw = std::str::from_utf8(&data).map_err(|e| e.to_string())?;
    let mut lines = raw.trim_start_matches('\u{feff}').lines();
    if lines.next() != Some(HEADER) {
        return Err(format!("expected driver CSV header {HEADER}"));
    }
    let mut driver = Driver::default();
    for (i, row) in lines.enumerate() {
        if i >= MAX_DRIVER_SAMPLES {
            return Err(format!("more than {MAX_DRIVER_SAMPLES} driver rows"));
        }
        let mut fields = row.split(',');
        let mut values = [0.; 4];
        for (j, x) in values.iter_mut().enumerate() {
            *x = fields
                .next()
                .and_then(|v| v.parse::<f64>().ok())
                .ok_or_else(|| {
                    format!("driver CSV row {} column {}: expected number", i + 2, j + 1)
                })?;
        }
        if fields.next().is_some() {
            return Err(format!("driver CSV row {}: extra field", i + 2));
        }
        let [time_s, steering, throttle, brake] = values;
        driver.samples.push(Pedals {
            time_s,
            steering,
            throttle,
            brake,
        });
    }
    validate(&driver.samples)?;
    Ok(driver)
}

/// Only normalized samples travel in CSV. Scaling belongs to the session.
pub fn write_driver(path: &Path, driver: &Driver) -> Result<(), String> {
    validate(&driver.samples)?;
    let mut writer = csv::Writer::from_writer(Vec::new());
    for row in &driver.samples {
        writer.serialize(row).map_err(|e| e.to_string())?;
    }
    let bytes = writer.into_inner().map_err(|e| e.to_string())?;
    if bytes.len() as u64 > DRIVER_LIMIT {
        return Err("driver CSV exceeds 8 MiB".into());
    }
    vms_runner::write_new(path, &bytes).map_err(|e| e.to_string())
}
