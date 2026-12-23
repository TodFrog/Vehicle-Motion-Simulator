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

/// Checks the numbers of a struct in the order listed and names them after
/// the prefix. The pattern has no `..`, so a new field does not compile until
/// it has a range or follows `skip`.
macro_rules! check_ranges {
    ($of:expr, $prefix:expr, $type:ident {
        $($field:ident: $low:literal..=$high:literal),+ $(,)?
        $(; skip $($other:ident),+)?
    }) => {{
        let $type { $($field,)+ $($($other: _,)+)? } = *$of;
        [$((stringify!($field), $field, $low, $high)),+]
            .into_iter()
            .try_for_each(|(name, value, low, high)| {
                $crate::range::within(format_args!("{}{name}", $prefix), value, low, high)
            })
    }};
}
pub(crate) use check_ranges;
