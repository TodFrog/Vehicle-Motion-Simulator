use std::fmt::Display;

/// Checks one named value against an inclusive range; rejects NaN. The name
/// is written only into the message, so compose it with `format_args!`.
pub(crate) fn within(name: impl Display, value: f64, low: f64, high: f64) -> Result<(), String> {
    if (low..=high).contains(&value) {
        Ok(())
    } else {
        Err(format!(
            "{name} must be between {low} and {high}, got {value}"
        ))
    }
}
