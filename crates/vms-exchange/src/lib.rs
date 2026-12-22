//! Strict import of one quarter-car trace from a user-mapped text table.
//! No inference of channels, coordinate systems, offsets, or sampling rates.

use serde::Deserialize;
use std::collections::HashSet;
use std::fmt;

pub const MAX_SAMPLES: usize = 200_001;
const MAX_BYTES: usize = 32 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Trace {
    pub step_us: u64,
    pub samples: Vec<Sample>,
    pub source_tool: String,
    pub source_version: String,
    pub force_observation: Option<String>,
}

/// Up-positive SI values at time index * step_us. The normal force includes
/// static load. Body acceleration is inertial, without a gravity offset.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub road_z_m: f64,
    pub body_az_mps2: Option<f64>,
    pub tire_fz_n: Option<f64>,
}

#[derive(Debug)]
pub struct Error {
    code: &'static str,
    message: String,
}

impl Error {
    pub fn code(&self) -> &'static str {
        self.code
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

fn error(code: &'static str, message: impl Into<String>) -> Error {
    Error {
        code,
        message: message.into(),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mapping {
    schema_version: u32,
    source_tool: String,
    source_version: String,
    delimiter: Delimiter,
    skip_rows: usize,
    #[serde(default)]
    units_row: bool,
    step_us: u64,
    time: Time,
    road_z: Channel,
    #[serde(default, deserialize_with = "present")]
    body_az: Option<Channel>,
    #[serde(default, deserialize_with = "present")]
    tire_fz: Option<Channel>,
    #[serde(default, deserialize_with = "present")]
    force_observation: Option<String>,
}

// Explicit null is ambiguous; optional fields must be omitted or valid.
fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum Delimiter {
    Comma,
    Tab,
    Semicolon,
    Whitespace,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Time {
    column: String,
    unit: String,
    reference: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Channel {
    column: String,
    unit: String,
    direction: Direction,
    reference: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Direction {
    Up,
    Down,
}

fn text<'a>(bytes: &'a [u8], name: &str) -> Result<&'a str, Error> {
    if bytes.len() > MAX_BYTES {
        return Err(error("input_too_large", format!("{name} exceeds 32 MiB")));
    }
    let s =
        std::str::from_utf8(bytes).map_err(|e| error("invalid_text", format!("{name}: {e}")))?;
    let s = s.strip_prefix('\u{feff}').unwrap_or(s);
    if let Some((offset, _)) = s
        .char_indices()
        .find(|&(_, c)| (c.is_control() && !matches!(c, '\r' | '\n' | '\t')) || c == '\u{feff}')
    {
        return Err(error(
            "invalid_text",
            format!("{name}: unexpected control or BOM at byte {offset}"),
        ));
    }
    Ok(s)
}

// Physical lines are records. Quoted fields may contain separators or escaped
// quotes. Reject broken quoting instead of silently swallowing subsequent rows.
fn fields(
    mut line: &str,
    delimiter: Delimiter,
    row: usize,
) -> Result<Vec<std::borrow::Cow<'_, str>>, Error> {
    use std::borrow::Cow;
    let split = |c: char| match delimiter {
        Delimiter::Comma => c == ',',
        Delimiter::Tab => c == '\t',
        Delimiter::Semicolon => c == ';',
        Delimiter::Whitespace => c.is_ascii_whitespace(),
    };
    let whitespace = matches!(delimiter, Delimiter::Whitespace);
    let invalid = || error("invalid_row", format!("row {row}: malformed quoted field"));
    if line.trim().is_empty() || line.contains('\r') {
        return Err(error(
            "invalid_row",
            format!("row {row}: blank line or embedded carriage return"),
        ));
    }
    if whitespace {
        line = line.trim_matches(split);
    }
    let mut result = Vec::new();
    loop {
        // Bound allocation for separator-only input.
        if result.len() == 65_536 {
            return Err(error(
                "invalid_row",
                format!("row {row}: more than 65536 columns"),
            ));
        }
        line = line.trim_start_matches(' ');
        if let Some(start) = line.strip_prefix('"') {
            let mut rest = start;
            loop {
                let (_, after) = rest.split_once('"').ok_or_else(invalid)?;
                if let Some(next) = after.strip_prefix('"') {
                    rest = next;
                } else {
                    let raw = &start[..start.len() - after.len() - 1];
                    result.push(if raw.contains('"') {
                        Cow::Owned(raw.replace("\"\"", "\""))
                    } else {
                        Cow::Borrowed(raw)
                    });
                    line = if whitespace {
                        after
                    } else {
                        after.trim_start_matches(' ')
                    };
                    if !line.is_empty() && !line.starts_with(split) {
                        return Err(invalid());
                    }
                    break;
                }
            }
        } else {
            let end = line.find(split).unwrap_or(line.len());
            let raw = line[..end].trim();
            if raw.contains('"') {
                return Err(invalid());
            }
            result.push(Cow::Borrowed(raw));
            line = &line[end..];
        }
        if line.is_empty() {
            break;
        }
        line = if whitespace {
            line.trim_start_matches(split)
        } else {
            &line[1..]
        };
    }
    Ok(result)
}

#[derive(Clone, Copy)]
enum Quantity {
    Time,
    Road,
    Body,
    Tire,
}

impl Quantity {
    fn reference(self) -> &'static str {
        match self {
            Self::Time => "simulation_start",
            Self::Road => "wheel_road_input",
            Self::Body => "sprung_mass_inertial",
            Self::Tire => "road_on_tire_total",
        }
    }

    fn scale(self, unit: &str) -> Option<f64> {
        match (self, unit) {
            (Self::Time, "s")
            | (Self::Road, "m")
            | (Self::Body, "m/s²" | "m/s^2" | "m/s2")
            | (Self::Tire, "N") => Some(1.0),
            (Self::Time, "ms") | (Self::Road, "mm") => Some(0.001),
            (Self::Body, "g") => Some(9.80665),
            (Self::Tire, "kN") => Some(1000.0),
            _ => None,
        }
    }
}

struct Bound {
    index: usize,
    scale: f64,
}

impl Bound {
    fn read(&self, fields: &[std::borrow::Cow<'_, str>], row: usize) -> Result<f64, Error> {
        let err = || {
            error(
                "invalid_value",
                format!(
                    "row {row}, column {}: expected finite numeric value after SI conversion",
                    self.index + 1
                ),
            )
        };
        let value = fields[self.index]
            .trim()
            .parse::<f64>()
            .map_err(|_| err())?
            * self.scale;
        if value.is_finite() {
            Ok(value)
        } else {
            Err(err())
        }
    }
}

struct Header {
    columns: Vec<(String, Option<String>)>,
    units_row: bool,
    used: HashSet<usize>,
    row: usize,
}

/// Return column names and optional separate-row units without exposing samples.
/// A unit suffix in a name stays part of that name. No mapping is inferred.
pub fn columns(
    source: &[u8],
    delimiter: &str,
    skip_rows: usize,
    units_row: bool,
) -> Result<Vec<(String, Option<String>)>, Error> {
    let delimiter = Delimiter::deserialize(serde::de::value::StrDeserializer::<
        serde::de::value::Error,
    >::new(delimiter))
    .map_err(|e| error("invalid_mapping", e.to_string()))?;
    let mut lines = text(source, "source")?.lines().enumerate();
    Ok(Header::parse(&mut lines, delimiter, skip_rows, units_row)?.columns)
}

impl Header {
    fn parse(
        lines: &mut std::iter::Enumerate<std::str::Lines<'_>>,
        delimiter: Delimiter,
        skip_rows: usize,
        units_row: bool,
    ) -> Result<Self, Error> {
        let (i, line) = lines
            .nth(skip_rows)
            .ok_or_else(|| error("invalid_header", "no header after skip_rows"))?;
        let row = i + 1;
        let names = fields(line, delimiter, row)?;
        let mut seen = HashSet::new();
        for name in &names {
            if name.trim().is_empty() || !seen.insert(name.trim()) {
                return Err(error(
                    "invalid_header",
                    format!("row {row}: empty or duplicate column {name:?}"),
                ));
            }
        }
        let mut columns: Vec<_> = names
            .into_iter()
            .map(|name| (name.into_owned(), None))
            .collect();
        if units_row {
            let (j, units_line) = lines.next().ok_or_else(|| {
                error(
                    "invalid_unit",
                    format!("row {}: missing units row", row + 1),
                )
            })?;
            let units = fields(units_line, delimiter, j + 1)?;
            if units.len() != columns.len() {
                return Err(error(
                    "invalid_unit",
                    format!(
                        "row {}: expected {} units, got {}",
                        j + 1,
                        columns.len(),
                        units.len()
                    ),
                ));
            }
            for ((name, unit), cell) in columns.iter_mut().zip(units) {
                let raw = cell.trim();
                let inner = match raw.as_bytes().first() {
                    Some(b'[') => raw.strip_prefix('[').and_then(|s| s.strip_suffix(']')),
                    Some(b'(') => raw.strip_prefix('(').and_then(|s| s.strip_suffix(')')),
                    _ => Some(raw),
                }
                .ok_or_else(|| {
                    error(
                        "invalid_unit",
                        format!("row {}: malformed unit for {name:?}", j + 1),
                    )
                })?
                .trim();
                if !inner.is_empty() {
                    *unit = Some(inner.to_string());
                }
            }
        }
        Ok(Self {
            columns,
            units_row,
            used: HashSet::new(),
            row,
        })
    }

    fn bind(
        &mut self,
        kind: Quantity,
        name: &str,
        unit: &str,
        reference: &str,
    ) -> Result<Bound, Error> {
        let expected = kind.reference();
        if reference != expected {
            return Err(error(
                "invalid_reference",
                format!("{name:?}: expected reference {expected}"),
            ));
        }
        let scale = kind.scale(unit).ok_or_else(|| {
            error(
                "invalid_unit",
                format!("{name:?}: unsupported unit {unit:?}"),
            )
        })?;
        let index = self
            .columns
            .iter()
            .position(|(x, _)| x == name)
            .ok_or_else(|| {
                error(
                    "invalid_header",
                    format!("row {}: missing column {name:?}", self.row),
                )
            })?;
        if !self.used.insert(index) {
            return Err(error(
                "invalid_mapping",
                format!("{name:?}: column mapped more than once"),
            ));
        }
        if self.units_row
            && self.columns[index].1.as_deref().and_then(|s| kind.scale(s)) != Some(scale)
        {
            return Err(error(
                "invalid_unit",
                format!(
                    "row {}: expected {unit:?} for {name:?}, found {:?}",
                    self.row + 1,
                    self.columns[index].1
                ),
            ));
        }
        // A terminal bracketed suffix is an explicit declaration of units.
        for (open, close) in [('[', ']'), ('(', ')')] {
            if let Some((_, suffix)) = name.strip_suffix(close).and_then(|s| s.rsplit_once(open))
                && kind.scale(suffix.trim()) != Some(scale)
            {
                return Err(error(
                    "invalid_unit",
                    format!(
                        "row {}: header {name:?} conflicts with mapped unit {unit:?}",
                        self.row
                    ),
                ));
            }
        }
        Ok(Bound { index, scale })
    }

    fn channel(&mut self, kind: Quantity, channel: &Channel) -> Result<Bound, Error> {
        let mut bound = self.bind(kind, &channel.column, &channel.unit, &channel.reference)?;
        if matches!(channel.direction, Direction::Down) {
            bound.scale *= -1.0;
        }
        Ok(bound)
    }
}

/// Read a UTF-8 table and version-1 JSON mapping. Time is validated against
/// each absolute grid point; no filtering, alignment or interpolation occurs.
pub fn normalize(source: &[u8], mapping: &[u8]) -> Result<Trace, Error> {
    let map: Mapping = serde_json::from_str(text(mapping, "mapping")?)
        .map_err(|e| error("invalid_mapping", e.to_string()))?;
    if map.schema_version != 1 {
        return Err(error("invalid_mapping", "schema_version must be 1"));
    }
    if !(1..=10_000_000).contains(&map.step_us) {
        return Err(error("invalid_mapping", "step_us must be in 1..=10000000"));
    }
    if !matches!(
        (map.tire_fz.is_some(), map.force_observation.as_deref()),
        (false, None) | (true, Some("at_grid_time" | "before_input_change"))
    ) {
        return Err(error(
            "invalid_mapping",
            "force_observation must be at_grid_time or before_input_change when tire_fz is mapped, and omitted otherwise",
        ));
    }
    for (name, value) in [
        ("source_tool", &map.source_tool),
        ("source_version", &map.source_version),
    ] {
        if value.len() > 256 || value.trim().is_empty() || value.contains(char::is_control) {
            return Err(error(
                "invalid_mapping",
                format!("{name} must be a nonempty single line of at most 256 UTF-8 bytes"),
            ));
        }
    }
    let mut lines = text(source, "source")?.lines().enumerate();
    let mut header = Header::parse(&mut lines, map.delimiter, map.skip_rows, map.units_row)?;
    let mut time = header.bind(
        Quantity::Time,
        &map.time.column,
        &map.time.unit,
        &map.time.reference,
    )?;
    // Compare to integer-nanosecond bounds expressed in the source unit.
    // Subtracting converted seconds can reject a point exactly 1 ns away.
    let ns_per_unit = if map.time.unit == "ms" {
        1_000_000.0
    } else {
        1_000_000_000.0
    };
    time.scale = 1.0;
    let road = header.channel(Quantity::Road, &map.road_z)?;
    let body = map
        .body_az
        .as_ref()
        .map(|c| header.channel(Quantity::Body, c))
        .transpose()?;
    let tire = map
        .tire_fz
        .as_ref()
        .map(|c| header.channel(Quantity::Tire, c))
        .transpose()?;
    let mut samples = Vec::new();
    let mut previous = None;
    for (i, line) in lines {
        let row = i + 1;
        if samples.len() >= MAX_SAMPLES {
            return Err(error(
                "too_many_samples",
                format!("row {row}: exceeds {MAX_SAMPLES} samples"),
            ));
        }
        let values = fields(line, map.delimiter, row)?;
        if values.len() != header.columns.len() {
            return Err(error(
                "invalid_row",
                format!(
                    "row {row}: expected {} columns, got {}",
                    header.columns.len(),
                    values.len()
                ),
            ));
        }
        let actual = time.read(&values, row)?;
        if previous.is_some_and(|last| actual <= last) {
            return Err(error(
                "invalid_time",
                format!(
                    "row {row}: duplicate or decreasing time {actual} {}",
                    map.time.unit
                ),
            ));
        }
        // Even the final upper bound (2e15 + 1 ns) fits exactly in binary64.
        let ns = (map.step_us * samples.len() as u64 * 1000) as i64;
        let lower = (ns - 1) as f64 / ns_per_unit;
        let upper = (ns + 1) as f64 / ns_per_unit;
        if !(lower..=upper).contains(&actual) {
            let expected = ns as f64 / ns_per_unit;
            return Err(error(
                "invalid_time",
                format!(
                    "row {row}: expected {expected} {} +/- 1 ns, got {actual} {}",
                    map.time.unit, map.time.unit
                ),
            ));
        }
        previous = Some(actual);
        let sample = Sample {
            road_z_m: road.read(&values, row)?,
            body_az_mps2: body.as_ref().map(|c| c.read(&values, row)).transpose()?,
            tire_fz_n: tire.as_ref().map(|c| c.read(&values, row)).transpose()?,
        };
        if sample.tire_fz_n.is_some_and(|n| n < 0.0) {
            return Err(error(
                "invalid_value",
                format!(
                    "row {row}: negative total tire load after conversion; check direction and reference"
                ),
            ));
        }
        samples.push(sample);
    }
    if samples.len() < 2 {
        return Err(error(
            "invalid_time",
            "at least two samples required to verify step_us",
        ));
    }
    Ok(Trace {
        step_us: map.step_us,
        samples,
        source_tool: map.source_tool,
        source_version: map.source_version,
        force_observation: map.force_observation,
    })
}
