//! Reduced copies of the image wallpapers.
//!
//! The only place that produces them, so that a cache on disk (issue #14) and
//! video thumbnails (issue #15) can be added without changing the views.

use std::io::{BufReader, ErrorKind};
use std::path::Path;

use image::{DynamicImage, ImageDecoder, ImageError, ImageReader};

use crate::error::{Error, Result};

/// Pixels as four bytes each: red, green, blue, alpha.
pub(crate) struct Thumbnail {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pixels: Vec<u8>,
}

/// An image no larger than `size` in either direction.
pub(crate) fn thumbnail(path: &Path, size: u32) -> Result<Thumbnail> {
    let failed = |source| unreadable(path, source);
    let mut decoder = decoder(path)?;
    let orientation = decoder.orientation().map_err(failed)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(failed)?;
    // Photos are often stored sideways, with a note on how to turn them.
    image.apply_orientation(orientation);
    if image.width() > size || image.height() > size {
        image = image.thumbnail(size, size);
    }
    let image = image.into_rgba8();
    Ok(Thumbnail {
        width: image.width(),
        height: image.height(),
        pixels: image.into_raw(),
    })
}

/// The width and height as displayed, read without decoding the pixels.
pub(super) fn dimensions(path: &Path) -> Result<(u32, u32)> {
    use image::metadata::Orientation;

    let mut decoder = decoder(path)?;
    let (width, height) = decoder.dimensions();
    let orientation = decoder
        .orientation()
        .map_err(|source| unreadable(path, source))?;
    Ok(match orientation {
        Orientation::Rotate90
        | Orientation::Rotate270
        | Orientation::Rotate90FlipH
        | Orientation::Rotate270FlipH => (height, width),
        _ => (width, height),
    })
}

fn decoder(path: &Path) -> Result<impl ImageDecoder> {
    let io = |source: std::io::Error| unreadable(path, ImageError::IoError(source));
    // A pipe named like an image would block the reader forever.
    if !std::fs::metadata(path).map_err(io)?.is_file() {
        return Err(io(ErrorKind::InvalidInput.into()));
    }
    let reader: ImageReader<BufReader<_>> = ImageReader::open(path)
        // By content, so that a misnamed image still gets its thumbnail.
        .and_then(ImageReader::with_guessed_format)
        .map_err(io)?;
    reader
        .into_decoder()
        .map_err(|source| unreadable(path, source))
}

fn unreadable(path: &Path, source: ImageError) -> Error {
    Error::UnreadableImage {
        path: path.display().to_string(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn a_large_image_is_reduced_and_keeps_its_shape() {
        let dir = tempfile::tempdir().unwrap();
        // Misnamed on purpose.
        let path = dir.path().join("wide.jpg");
        image::RgbImage::new(400, 100)
            .save_with_format(&path, image::ImageFormat::Png)
            .unwrap();

        let thumbnail = thumbnail(&path, 200).unwrap();

        assert_eq!((thumbnail.width, thumbnail.height), (200, 50));
        assert_eq!(thumbnail.pixels.len(), 200 * 50 * 4);
        assert_eq!(dimensions(&path).unwrap(), (400, 100));
    }

    #[test]
    fn a_damaged_image_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("broken.png");
        std::fs::write(&path, b"nothing").unwrap();

        assert!(matches!(
            thumbnail(&path, 200),
            Err(Error::UnreadableImage { .. })
        ));
    }
}
