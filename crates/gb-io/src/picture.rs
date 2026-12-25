//! Pictures, reduced to the grey values the geometry needs.

use gb_core::{GbError, Result};

/// Grey values row by row from the top, 0 black to 1 white.
#[derive(Clone, Debug)]
pub struct Picture {
    pub columns: usize,
    pub values: Vec<f64>,
}

/// Reads PNG, JPEG or BMP, at most `longest` pixels along the longer side.
pub fn read_picture(bytes: &[u8], longest: u32) -> Result<Picture> {
    let mut image = image::load_from_memory(bytes)
        .map_err(|error| GbError::Format(format!("unreadable picture: {error}")))?;
    if image.width().max(image.height()) > longest {
        image = image.resize(longest, longest, image::imageops::FilterType::Triangle);
    }
    let rgba = image.to_rgba8();
    let values = rgba
        .pixels()
        .map(|pixel| {
            let [r, g, b, a] = pixel.0.map(|channel| f64::from(channel) / 255.0);
            let grey = 0.299 * r + 0.587 * g + 0.114 * b;
            // Laid on white paper.
            grey * a + (1.0 - a)
        })
        .collect();
    Ok(Picture {
        columns: rgba.width() as usize,
        values,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let image = image::RgbaImage::from_fn(width, height, |x, y| image::Rgba(pixel(x, y)));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image
            .write_to(&mut bytes, image::ImageFormat::Png)
            .expect("png");
        bytes.into_inner()
    }

    #[test]
    fn transparent_areas_count_as_white() {
        let bytes = png(2, 1, |x, _| [0, 0, 0, if x == 0 { 255 } else { 0 }]);
        let picture = read_picture(&bytes, 100).expect("read");
        assert_eq!(picture.columns, 2);
        assert!(picture.values[0] < 0.01 && picture.values[1] > 0.99);
    }

    #[test]
    fn large_pictures_are_scaled_down() {
        let bytes = png(400, 100, |_, _| [255, 255, 255, 255]);
        let picture = read_picture(&bytes, 100).expect("read");
        assert_eq!((picture.columns, picture.values.len()), (100, 100 * 25));
    }

    #[test]
    fn other_files_are_refused() {
        assert!(read_picture(b"not a picture", 100).is_err());
    }
}
