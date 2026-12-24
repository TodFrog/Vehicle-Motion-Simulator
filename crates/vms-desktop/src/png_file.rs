//! Writes every PNG picture: the captured window, the photos of the garage and the pictures of the
//! tests.
use png::{BitDepth, ColorType, Encoder, EncodingError};
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};

/// `rgba` holds four bytes for each pixel, row by row from the top.
pub fn write(out: impl Write, [width, height]: [u32; 2], rgba: &[u8]) -> Result<(), EncodingError> {
    let mut encoder = Encoder::new(out, width, height);
    encoder.set_color(ColorType::Rgba);
    encoder.set_depth(BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(rgba)?;
    writer.finish()
}

/// An existing file is never replaced.
pub fn create(path: &Path, size: [u32; 2], rgba: &[u8]) -> Result<(), EncodingError> {
    write(BufWriter::new(File::create_new(path)?), size, rgba)
}
