use serde::{Deserialize, Deserializer};

/// For optional model parts: absence selects the original behaviour, while an
/// explicit null usually means missing data and must not do the same.
pub(crate) fn provided<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}
