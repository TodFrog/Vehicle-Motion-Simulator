//! The shader of the scene. Its parts are files in `shader/` that use each other's functions, so they
//! are joined to one text.

macro_rules! join {
    ($first:literal $(, $part:literal)* $(,)?) => {
        concat!(
            include_str!(concat!("shader/", $first, ".wgsl"))
            $(, "\n", include_str!(concat!("shader/", $part, ".wgsl")))*
        )
    };
}

pub const SCENE: &str = join!(
    "globals", "vertex", "noise", "shapes", "sky", "light", "car", "road", "weather", "mirror",
    "ground", "main", "map", "track", "fall", "sensor",
);
