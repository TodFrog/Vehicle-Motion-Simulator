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
    use crate::{
        map::ObstacleKind,
        world::{Sensor, SensorKind},
    };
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

    /// The manuals name the kinds by hand, each of them all on one line.
    #[test]
    fn the_manuals_name_every_kind() {
        let manual = |name: &str| {
            let path = format!("{}/../../docs/{name}", env!("CARGO_MANIFEST_DIR"));
            std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
        };
        let obstacles = ObstacleKind::ALL.map(ObstacleKind::id);
        let sensors = SensorKind::ALL.map(SensorKind::id);
        for (name, kinds) in [
            ("map-cli.md", &obstacles[..]),
            ("map-format.md", &obstacles),
            ("sensor-cli.md", &sensors),
        ] {
            let all = |line: &str| kinds.iter().all(|id| line.contains(&format!("`{id}`")));
            let named = manual(name).lines().any(all);
            assert!(named, "docs/{name} has no line with all of {kinds:?}");
        }
        // A row for each: what it measures, its longest range, its period and its delay.
        let text = manual("virtual-sensors.md");
        for kind in SensorKind::ALL {
            let (usual, measures) = (Sensor::new("", kind, [0.; 3], 0.), kind.measures());
            let ms = |us: u32| us / 1000;
            let start = format!("| {} | O", kind.name());
            let mut end = String::from("|");
            for yes in [measures.azimuth, measures.elevation, measures.range_rate] {
                end += if yes { " O |" } else { " |" };
            }
            end += &format!(" {} m |", usual.range_m);
            end += &format!(" {} / {} ms |", ms(usual.period_us), ms(usual.delay_us));
            let row = text.lines().find(|line| line.starts_with(&start));
            assert!(
                row.is_some_and(|row| row.ends_with(&end)),
                "docs/virtual-sensors.md needs the row {start} {end}, it has {row:?}"
            );
        }
    }
}
