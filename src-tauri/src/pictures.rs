//! Looks inside pictures, to draw each one at its best on a key.

use std::io::Cursor;

use anyhow::Result;
use png::{BitDepth, ColorType, Decoder, Encoder, Transformations};

use crate::model::ImageStyle;

/// Below this opacity, a pixel is empty.
const VISIBLE: u8 = 24;
/// Share of the picture that must be empty to see a drawing in it, and not a tile with round corners.
const EMPTY_SHARE: usize = 8;
/// How far colours may differ and still be one ink, edges included.
const SAME_COLOR: u8 = 28;

/// A tile fills the key, a cut-out is laid on it, and a drawing in one colour takes the ink of the key.
pub fn style(data: &[u8]) -> ImageStyle {
    let Some((pixels, width)) = decode(data) else { return ImageStyle::Tile };
    let height = pixels.len() / width.max(1);
    let corners = [0, width - 1, (height - 1) * width, pixels.len() - 1];
    let empty = pixels.iter().filter(|pixel| pixel[3] < VISIBLE).count();
    if corners.iter().filter(|index| pixels[**index][3] < VISIBLE).count() < 3 {
        return ImageStyle::Tile;
    }
    if empty * EMPTY_SHARE < pixels.len() {
        return ImageStyle::Cutout;
    }
    let mut solid = pixels.iter().filter(|pixel| pixel[3] > 200);
    let Some(first) = solid.next() else { return ImageStyle::Cutout };
    let is_one_ink = solid.all(|pixel| (0..3).all(|channel| pixel[channel].abs_diff(first[channel]) <= SAME_COLOR));
    if is_one_ink { ImageStyle::Ink } else { ImageStyle::Cutout }
}

/// Pixels and width of a PNG with transparency. None for anything else.
fn decode(data: &[u8]) -> Option<(Vec<[u8; 4]>, usize)> {
    let mut decoder = Decoder::new(Cursor::new(data));
    decoder.set_transformations(Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut buffer = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buffer).ok()?;
    let data = &buffer[..info.buffer_size()];
    let pixels: Vec<[u8; 4]> = match info.color_type {
        ColorType::Rgba => data.as_chunks::<4>().0.to_vec(),
        ColorType::GrayscaleAlpha => data.as_chunks::<2>().0.iter().map(|[gray, alpha]| [*gray, *gray, *gray, *alpha]).collect(),
        _ => return None,
    };
    (!pixels.is_empty()).then_some((pixels, info.width as usize))
}

pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    let mut encoder = Encoder::new(&mut data, width, height);
    encoder.set_color(ColorType::Rgba);
    encoder.set_depth(BitDepth::Eight);
    encoder.write_header()?.write_image_data(rgba)?;
    Ok(data)
}

/// The icon Windows shows for a program, a shortcut or any other file, as a PNG.
#[cfg(windows)]
pub fn program_icon(path: &str) -> Result<Vec<u8>> {
    let (mut pixels, mut width) = shell_icon(path, 256)?;
    if is_framed(&pixels, width) {
        (pixels, width) = shell_icon(path, 48)?;
    }
    let (pixels, width) = trim(&pixels, width);
    anyhow::ensure!(!pixels.is_empty(), "Ce fichier n’a pas d’icône.");
    encode_png(width as u32, (pixels.len() / width) as u32, pixels.as_flattened())
}

/// Windows puts an icon that is too small in the middle of a thin frame.
fn is_framed(pixels: &[[u8; 4]], width: usize) -> bool {
    const INSIDE: usize = 6;
    let height = pixels.len() / width;
    if width < 4 * INSIDE || height < 4 * INSIDE {
        return false;
    }
    let row = |y: usize, edge: usize| (edge..width - edge).map(move |x| pixels[y * width + x][3] > 0);
    row(0, INSIDE).all(|is_drawn| is_drawn) && row(height - 1, INSIDE).all(|is_drawn| is_drawn) && !row(INSIDE, INSIDE).any(|is_drawn| is_drawn)
}

#[cfg(windows)]
fn shell_icon(path: &str, side: i32) -> Result<(Vec<[u8; 4]>, usize)> {
    use anyhow::{Context, ensure};
    use windows::{
        Win32::{
            Foundation::SIZE,
            Graphics::Gdi::{BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC},
            System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize},
            UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY},
        },
        core::HSTRING,
    };

    // SAFETY: COM is started and stopped on this thread, and every handle is released below.
    let (mut pixels, width) = unsafe {
        let started = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();
        let bitmap = SHCreateItemFromParsingName::<_, _, IShellItemImageFactory>(&HSTRING::from(path), None)
            .and_then(|item| item.GetImage(SIZE { cx: side, cy: side }, SIIGBF_ICONONLY));
        if started {
            CoUninitialize();
        }
        let bitmap = bitmap.context("Icône introuvable.")?;
        let mut size = BITMAP::default();
        GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some((&raw mut size).cast()));
        let mut pixels = vec![[0_u8; 4]; (size.bmWidth.max(0) * size.bmHeight.max(0)) as usize];
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.bmWidth,
                biHeight: -size.bmHeight, // from top to bottom
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let screen = GetDC(None);
        let lines = GetDIBits(screen, bitmap, 0, size.bmHeight as u32, Some(pixels.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, screen);
        let _ = DeleteObject(bitmap.into());
        ensure!(lines > 0 && !pixels.is_empty(), "Icône illisible.");
        (pixels, size.bmWidth as usize)
    };

    for pixel in &mut pixels {
        // Windows gives blue first, already multiplied by the opacity.
        let [blue, green, red, alpha] = *pixel;
        let plain = |channel: u8| if alpha == 0 { 0 } else { (u32::from(channel) * 255 / u32::from(alpha)).min(255) as u8 };
        *pixel = [plain(red), plain(green), plain(blue), alpha];
    }
    Ok((pixels, width))
}

#[cfg(not(windows))]
pub fn program_icon(_: &str) -> Result<Vec<u8>> {
    anyhow::bail!("Disponible sous Windows seulement.")
}

/// Removes the empty border, so that every icon has the same size on its key. The result is a square.
fn trim(pixels: &[[u8; 4]], width: usize) -> (Vec<[u8; 4]>, usize) {
    let is_visible = |(_, pixel): &(usize, &[u8; 4])| pixel[3] >= VISIBLE;
    let places = || pixels.iter().enumerate().filter(is_visible).map(|(index, _)| (index % width, index / width));
    let (Some(left), Some(right)) = (places().map(|(x, _)| x).min(), places().map(|(x, _)| x).max()) else { return (Vec::new(), 1) };
    let (Some(top), Some(bottom)) = (places().map(|(_, y)| y).min(), places().map(|(_, y)| y).max()) else { return (Vec::new(), 1) };
    let side = (right - left).max(bottom - top) + 1;
    let (offset_x, offset_y) = ((side - (right - left + 1)) / 2, (side - (bottom - top + 1)) / 2);
    let mut square = vec![[0; 4]; side * side];
    for y in top..=bottom {
        for x in left..=right {
            square[(y - top + offset_y) * side + x - left + offset_x] = pixels[y * width + x];
        }
    }
    (square, side)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EMPTY: [u8; 4] = [0; 4];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    const RED: [u8; 4] = [255, 0, 0, 255];

    #[test]
    fn recognises_each_style() {
        let style_of = |pixels: [[u8; 4]; 4]| style(&encode_png(2, 2, pixels.as_flattened()).unwrap());
        assert_eq!(style_of([BLUE, RED, BLUE, RED]), ImageStyle::Tile);
        assert_eq!(style_of([EMPTY, EMPTY, EMPTY, BLUE]), ImageStyle::Ink);
        let three = [EMPTY, EMPTY, EMPTY, BLUE, RED, BLUE, EMPTY, EMPTY, EMPTY];
        assert_eq!(style(&encode_png(3, 3, three.as_flattened()).unwrap()), ImageStyle::Cutout);
        assert_eq!(style(b"<svg/>"), ImageStyle::Tile);
    }

    #[test]
    fn trims_to_a_square() {
        let pixels = [EMPTY, EMPTY, EMPTY, EMPTY, EMPTY, BLUE, RED, EMPTY, EMPTY, EMPTY, EMPTY, EMPTY];
        assert_eq!(trim(&pixels, 4), (vec![BLUE, RED, EMPTY, EMPTY], 2));
        assert!(trim(&[EMPTY; 4], 2).0.is_empty());
    }

    #[test]
    fn notices_the_frame_around_small_icons() {
        let side = 40;
        let picture = |is_drawn: fn(usize, usize) -> bool| {
            (0..side * side).map(|index| if is_drawn(index % side, index / side) { BLUE } else { EMPTY }).collect::<Vec<_>>()
        };
        assert!(is_framed(&picture(|x, y| x == 0 || y == 0 || x == 39 || y == 39 || ((15..25).contains(&x) && (15..25).contains(&y))), side));
        assert!(!is_framed(&picture(|x, y| (15..25).contains(&x) && (15..25).contains(&y)), side));
        assert!(!is_framed(&picture(|_, _| true), side));
    }

    #[cfg(windows)]
    #[test]
    fn reads_the_icon_of_a_program() {
        let icon = program_icon(r"C:\Windows\explorer.exe").unwrap();
        assert_ne!(style(&icon), ImageStyle::Tile);
        assert!(program_icon(r"C:\nothing\here.exe").is_err());
    }
}
