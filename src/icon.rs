//! Each account's icon: Claude's logo with a dot in the account's colour.

use anyhow::{Context, Result};
use image::imageops::FilterType;
use image::{ImageFormat, Rgba, RgbaImage};
use std::io::{Cursor, Write};
use std::path::Path;

const SIZES: [u32; 6] = [256, 64, 48, 32, 24, 16];

/// Claude's logo with the account's dot; with no colour, Claude's logo as it is.
pub fn make(logo_png: &Path, rgb: Option<[u8; 3]>, out: &Path) -> Result<()> {
    let logo = image::open(logo_png)
        .with_context(|| format!("reading {}", logo_png.display()))?
        .to_rgba8();
    let mut entries = Vec::new();
    for s in SIZES {
        let mut img = image::imageops::resize(&logo, s, s, FilterType::Lanczos3);
        if let Some(rgb) = rgb {
            draw_dot(&mut img, rgb);
        }
        let mut png = Vec::new();
        img.write_to(&mut Cursor::new(&mut png), ImageFormat::Png)?;
        entries.push((s, png));
    }
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(out, ico_bytes(&entries)?).with_context(|| format!("writing {}", out.display()))?;
    Ok(())
}

/// A coloured dot with a dark ring, bottom-right, so accounts tell apart at a glance.
fn draw_dot(img: &mut RgbaImage, rgb: [u8; 3]) {
    let s = img.width() as f32;
    let d = (s * 0.42).max(6.0);
    let ring = (s * 0.05).max(1.0);
    let (outer, inner) = ((d + ring) / 2.0, (d - ring) / 2.0);
    let c = s - outer;
    for y in 0..img.height() {
        for x in 0..img.width() {
            let dist = ((x as f32 + 0.5 - c).powi(2) + (y as f32 + 0.5 - c).powi(2)).sqrt();
            let px = img.get_pixel_mut(x, y);
            blend(px, [32, 32, 32], (outer - dist + 0.5).clamp(0.0, 1.0));
            blend(px, rgb, (inner - dist + 0.5).clamp(0.0, 1.0));
        }
    }
}

fn blend(px: &mut Rgba<u8>, c: [u8; 3], a: f32) {
    if a <= 0.0 {
        return;
    }
    let da = px[3] as f32 / 255.0;
    let oa = a + da * (1.0 - a);
    for k in 0..3 {
        px[k] = ((c[k] as f32 * a + px[k] as f32 * da * (1.0 - a)) / oa).round() as u8;
    }
    px[3] = (oa * 255.0).round() as u8;
}

/// An .ico holding PNG images (supported since Windows Vista).
fn ico_bytes(entries: &[(u32, Vec<u8>)]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    out.write_all(&0u16.to_le_bytes())?;
    out.write_all(&1u16.to_le_bytes())?;
    out.write_all(&(entries.len() as u16).to_le_bytes())?;
    let mut offset = 6 + 16 * entries.len() as u32;
    for (size, png) in entries {
        let dim = if *size >= 256 { 0 } else { *size as u8 };
        out.write_all(&[dim, dim, 0, 0])?;
        out.write_all(&1u16.to_le_bytes())?;
        out.write_all(&32u16.to_le_bytes())?;
        out.write_all(&(png.len() as u32).to_le_bytes())?;
        out.write_all(&offset.to_le_bytes())?;
        offset += png.len() as u32;
    }
    for (_, png) in entries {
        out.write_all(png)?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_valid_ico() {
        let dir = std::env::temp_dir().join(format!("tandem-icon-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let logo = dir.join("logo.png");
        RgbaImage::from_pixel(256, 256, Rgba([200, 100, 80, 255]))
            .save(&logo)
            .unwrap();
        let ico = dir.join("t.ico");
        make(&logo, Some([245, 158, 11]), &ico).unwrap();
        let b = std::fs::read(&ico).unwrap();
        assert_eq!(&b[..6], &[0, 0, 1, 0, SIZES.len() as u8, 0]);
        // The first image is a PNG with the dot's colour in the bottom-right area.
        let off = u32::from_le_bytes(b[18..22].try_into().unwrap()) as usize;
        let len = u32::from_le_bytes(b[14..18].try_into().unwrap()) as usize;
        let img = image::load_from_memory(&b[off..off + len]).unwrap().to_rgba8();
        assert_eq!(img.get_pixel(200, 200).0, [245, 158, 11, 255]);
        assert_eq!(img.get_pixel(20, 20).0, [200, 100, 80, 255]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
