//! JPEG 2000, which Lightkey keeps some pictures in and hardly any other
//! program reads.

use hayro_jpeg2000::{ColorSpace, DecodeSettings, DecoderContext, Image};

/// More would take gigabytes of memory.
const MOST: u64 = 100_000_000;

/// The same picture as a PNG.
pub fn to_png(data: &[u8]) -> Option<Vec<u8>> {
    let image = Image::new(data, &DecodeSettings::default()).ok()?;
    let (w, h, alpha) = (image.width(), image.height(), image.has_alpha());
    if w as u64 * h as u64 > MOST {
        return None;
    }
    let mut context = DecoderContext::default();
    let mut pixels = image.decode(&mut context).ok()?.data_u8().ok()?;
    let mut colors = image.color_space().num_channels();
    if matches!(image.color_space(), ColorSpace::CMYK) {
        let size = 4 + alpha as usize;
        pixels = pixels.chunks_exact(size).flat_map(|p| {
            let ink = |c: u8| ((255 - c) as u32 * (255 - p[3]) as u32 / 255) as u8;
            [ink(p[0]), ink(p[1]), ink(p[2])].into_iter().chain(p.get(4).copied())
        }).collect();
        colors = 3;
    }
    if alpha && already_dimmed(data) {
        for p in pixels.chunks_exact_mut(colors as usize + 1) {
            if let Some((a, c)) = p.split_last_mut().filter(|(a, _)| **a > 0) {
                c.iter_mut().for_each(|c| *c = ((*c as u32 * 255 + *a as u32 / 2) / *a as u32).min(255) as u8);
            }
        }
    }
    let kind = match (colors, alpha) {
        (1, false) => png::ColorType::Grayscale,
        (1, true) => png::ColorType::GrayscaleAlpha,
        (3, false) => png::ColorType::Rgb,
        (3, true) => png::ColorType::Rgba,
        _ => return None,
    };
    let mut out = vec![];
    let mut writer = png::Encoder::new(&mut out, w, h);
    writer.set_color(kind);
    writer.set_depth(png::BitDepth::Eight);
    let mut writer = writer.write_header().ok()?;
    writer.write_image_data(&pixels).ok()?;
    writer.finish().ok()?;
    Some(out)
}

/// Are the colours multiplied with how solid they are? A PNG has them as they
/// are, so soft edges would become too dark. The list of channels tells.
fn already_dimmed(data: &[u8]) -> bool {
    const SEE_THROUGH_DIMMED: [u8; 2] = [0, 2];
    let list = part(data, b"jp2h").and_then(|h| part(h, b"cdef")).and_then(|l| l.get(2..));
    list.is_some_and(|l| l.chunks_exact(6).any(|c| c[2..4] == SEE_THROUGH_DIMMED))
}

/// The contents of the first part with this name. Each begins with its length.
fn part<'a>(mut data: &'a [u8], name: &[u8; 4]) -> Option<&'a [u8]> {
    loop {
        let size = u32::from_be_bytes(data.get(..4)?.try_into().ok()?) as usize;
        let (from, size) = match size {
            0 => (8, data.len()),
            1 => (16, u64::from_be_bytes(data.get(8..16)?.try_into().ok()?).try_into().ok()?),
            n => (8, n),
        };
        let inside = data.get(from..size)?;
        if data[4..8] == *name {
            return Some(inside);
        }
        data = &data[size..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 64 by 32: red and green above blue and grey, each half solid, half not.
    const QUARTERS: &[u8] = include_bytes!("../tests/data/quarters.jp2");

    fn pixels(png: &[u8]) -> (u32, u32, Vec<[u8; 4]>) {
        let mut r = png::Decoder::new(std::io::Cursor::new(png)).read_info().unwrap();
        let mut all = vec![0; r.output_buffer_size().unwrap()];
        let i = r.next_frame(&mut all).unwrap();
        assert_eq!(i.color_type, png::ColorType::Rgba);
        (i.width, i.height, all.chunks_exact(4).map(|p| p.try_into().unwrap()).collect())
    }

    #[test]
    fn colours_and_see_through() {
        let (w, h, p) = pixels(&to_png(QUARTERS).unwrap());
        assert_eq!((w, h), (64, 32));
        let at = |x: usize, y: usize| p[y * 64 + x];
        assert_eq!([at(4, 4), at(24, 4), at(36, 4), at(4, 28)], [[255, 0, 0, 255], [255, 0, 0, 128], [0, 255, 0, 255], [0, 0, 255, 255]]);
        assert_eq!([at(36, 28), at(60, 28)], [[128, 128, 128, 255], [128, 128, 128, 128]]);
    }

    #[test]
    fn colours_that_are_dimmed_already() {
        let mut dimmed = QUARTERS.to_vec();
        let list = dimmed.windows(4).position(|w| w == b"cdef").unwrap() + 6;
        let see_through = (0..4).map(|i| list + i * 6 + 3).find(|i| dimmed[*i] == 1).unwrap();
        dimmed[see_through] = 2;
        let (_, _, p) = pixels(&to_png(&dimmed).unwrap());
        // What was half as bright is as bright as it can be again.
        assert_eq!((p[28 * 64 + 36], p[28 * 64 + 60]), ([128, 128, 128, 255], [255, 255, 255, 128]));
    }

    #[test]
    fn damaged_files_do_not_crash() {
        for n in (0..QUARTERS.len()).step_by(7) {
            to_png(&QUARTERS[..n]);
            for v in [0, 1, 255] {
                let mut bent = QUARTERS.to_vec();
                bent[n] = v;
                to_png(&bent);
            }
        }
    }
}
