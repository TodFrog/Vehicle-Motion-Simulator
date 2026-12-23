//! Kinds of things that exist in several variants, each listed in one table.

/// An enum with one entry per kind: its variant, its name in files and
/// commands, its Korean name for display and the data that `row()` returns.
macro_rules! kinds {
    ($(#[$meta:meta])* $name:ident: $row:ty {
        $($(#[$doc:meta])* $variant:ident = $id:literal, $label:literal => $data:expr),+ $(,)?
    }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
        pub enum $name { $($(#[$doc])* #[serde(rename = $id)] $variant),+ }

        impl $name {
            pub const ALL: [Self; [$($id),+].len()] = [$(Self::$variant),+];

            /// As in files and commands.
            pub const fn id(self) -> &'static str {
                match self { $(Self::$variant => $id),+ }
            }

            /// Korean, for display.
            pub const fn name(self) -> &'static str {
                match self { $(Self::$variant => $label),+ }
            }

            const fn row(self) -> &'static $row {
                match self {
                    $(Self::$variant => {
                        const ROW: $row = $data;
                        &ROW
                    })+
                }
            }
        }
    };
}
pub(crate) use kinds;

/// The kind with this name. The error lists the names of all.
pub(crate) fn parse<T: Copy>(
    what: &str,
    text: &str,
    all: &[T],
    id: fn(T) -> &'static str,
) -> Result<T, String> {
    let found = all.iter().copied().find(|&x| id(x) == text);
    found.ok_or_else(|| {
        let known: Vec<_> = all.iter().map(|&x| id(x)).collect();
        format!("unknown {what} {text:?}, use one of: {}", known.join(", "))
    })
}

#[cfg(test)]
mod tests {
    use crate::{map::ObstacleKind, world::SensorKind};
    use serde_json::json;

    /// Files keep these names. Their order is the one that commands list.
    #[test]
    fn the_names_in_files_stay() {
        let sensors = json!(["radar", "camera", "lidar", "ultrasonic"]);
        assert_eq!(json!(SensorKind::ALL), sensors);
        assert_eq!(json!(SensorKind::ALL.map(SensorKind::id)), sensors);
        let obstacles = json!(["box", "cone", "barrier", "car", "pedestrian"]);
        assert_eq!(json!(ObstacleKind::ALL), obstacles);
        assert_eq!(json!(ObstacleKind::ALL.map(ObstacleKind::id)), obstacles);
    }
}
