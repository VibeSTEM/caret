//! 验证轮廓、彩色/位图、缓存和设备像素相位。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use super::{
    Bounds, GlyphRasterOptions, GlyphRasterizer, RasterizedGlyphKey, checked_surface,
    colorize_alpha,
};
use linebender_resource_handle::Blob;
use parley::FontData;

#[test]
fn invalid_raster_requests_are_rejected_without_allocating_bitmap_storage() {
    let font = FontData::new(Blob::from(vec![0_u8]), 0);
    for size in [0.0, -1.0, f32::NAN, f32::INFINITY, 4097.0] {
        assert!(
            RasterizedGlyphKey::new(
                &font,
                1,
                GlyphRasterOptions {
                    pixels_per_em: size,
                    ..glyph_options()
                }
            )
            .is_none()
        );
    }
    for phase in [[-0.1, 0.0], [0.0, 1.0], [f32::NAN, 0.0]] {
        assert!(
            RasterizedGlyphKey::new(
                &font,
                1,
                GlyphRasterOptions {
                    pixel_phase: phase,
                    ..glyph_options()
                }
            )
            .is_none()
        );
    }
    assert!(RasterizedGlyphKey::new(&font, 65_536, glyph_options()).is_none());
    let mut rasterizer = GlyphRasterizer::default();
    assert!(rasterizer.rasterize(&font, 1, glyph_options()).is_none());
    assert_eq!(rasterizer.cache_bytes, 0);
    assert!(rasterizer.cache.is_empty());
}

#[test]
fn alpha_mask_is_tinted_into_premultiplied_rgba() -> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(
        colorize_alpha(&[255, 128, 0], [200, 100, 50, 128]).ok_or("tinting failed")?,
        [100, 50, 25, 128, 50, 25, 13, 64, 0, 0, 0, 0]
    );
    Ok(())
}

#[test]
fn checked_render_bounds_allow_negative_origins_and_reject_large_surfaces()
-> Result<(), Box<dyn std::error::Error>> {
    assert!(checked_surface(4096, 4096, 4).is_some());
    assert!(checked_surface(u32::MAX, 2, 4).is_none());
    assert!(checked_surface(4097, 4097, 4).is_none());
    let glyph = Bounds::new(-9000.0, -20.0, 12.0, 40.0).ok_or("valid glyph bounds")?;
    let clip = Bounds::new(-10.0, -5.0, 20.0, 10.0).ok_or("valid clip bounds")?;
    let clipped = glyph
        .intersect(clip)
        .ok_or("the clip intersects the glyph")?;
    assert_eq!(
        (clipped.min_x, clipped.min_y, clipped.max_x, clipped.max_y),
        (-10.0, -5.0, 12.0, 10.0)
    );
    Ok(())
}

#[test]
fn synthetic_bold_outline_has_more_ink_than_the_regular_face()
-> Result<(), Box<dyn std::error::Error>> {
    use fontique::{FontInfo, FontStyle, FontWeight, SourceId, SourceInfo, SourceKind};
    use skrifa::MetadataProvider;

    let font = FontData::new(
        Blob::from(caret_font_roles::default_math_font().to_vec()),
        0,
    );
    let face = skrifa::FontRef::from_index(font.data.as_ref(), 0)?;
    let glyph = face
        .charmap()
        .map('I')
        .ok_or("built-in math glyph is missing")?;
    let face_info = FontInfo::from_source(
        SourceInfo::new(SourceId::new(), SourceKind::Memory(font.data.clone())),
        0,
    )
    .ok_or("built-in font metadata is missing")?;
    let synthesis = face_info.synthesis(face_info.width(), FontStyle::Normal, FontWeight::BLACK);
    assert!(synthesis.embolden());

    let mut rasterizer = GlyphRasterizer::default();
    let normal = rasterizer
        .rasterize(&font, glyph.to_u32(), glyph_options())
        .ok_or("regular glyph has no raster")?;
    let bold = rasterizer
        .rasterize(
            &font,
            glyph.to_u32(),
            GlyphRasterOptions {
                synthesis,
                ..glyph_options()
            },
        )
        .ok_or("synthetic bold glyph has no raster")?;
    let alpha_sum = |glyph: &super::RasterizedGlyph| {
        glyph
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|pixel| u64::from(pixel[3]))
            .sum::<u64>()
    };
    assert!(alpha_sum(&bold) > alpha_sum(&normal));
    Ok(())
}

#[test]
fn vello_render_keeps_both_edges_of_a_large_synthetic_oblique_glyph()
-> Result<(), Box<dyn std::error::Error>> {
    use fontique::{FontInfo, FontStyle, SourceId, SourceInfo, SourceKind};
    use skrifa::{MetadataProvider, instance::LocationRef};

    let font = FontData::new(
        Blob::from(caret_font_roles::default_math_font().to_vec()),
        0,
    );
    let face = skrifa::FontRef::from_index(font.data.as_ref(), 0)?;
    let glyph = face
        .charmap()
        .map('I')
        .ok_or("built-in math glyph is missing")?;
    let face_info = FontInfo::from_source(
        SourceInfo::new(SourceId::new(), SourceKind::Memory(font.data.clone())),
        0,
    )
    .ok_or("built-in font metadata is missing")?;
    let pixels_per_em = 256.0;
    let bounds = super::outline_bounds(&face, glyph, LocationRef::default(), pixels_per_em)
        .ok_or("expected real outline bounds")?;
    for angle in [-24.0, 24.0] {
        let synthesis = face_info.synthesis(
            face_info.width(),
            FontStyle::Oblique(Some(angle)),
            face_info.weight(),
        );
        assert_eq!(synthesis.skew(), Some(angle));
        let actual = super::render_vello(
            &font,
            glyph,
            bounds,
            GlyphRasterOptions {
                pixels_per_em,
                synthesis,
                ..glyph_options()
            },
        )
        .ok_or("synthetic italic glyph has no raster")?;
        assert!(actual.width as f32 > bounds.max_x - bounds.min_x + 20.0);
    }
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn ttc_faces_do_not_share_raster_cache_entries() -> Result<(), Box<dyn std::error::Error>> {
    use skrifa::MetadataProvider;
    let bytes = std::fs::read("/System/Library/Fonts/AppleSDGothicNeo.ttc")?;
    let data = Blob::from(bytes);
    let first = FontData::new(data.clone(), 0);
    let second = FontData::new(data, 1);
    let f1 = skrifa::FontRef::from_index(first.data.as_ref(), first.index)?;
    let f2 = skrifa::FontRef::from_index(second.data.as_ref(), second.index)?;
    let g1 = f1
        .charmap()
        .map('A')
        .ok_or("the face has a Latin glyph")?
        .to_u32();
    let g2 = f2
        .charmap()
        .map('A')
        .ok_or("the face has a Latin glyph")?
        .to_u32();
    let mut reused = GlyphRasterizer::default();
    let _ = reused
        .rasterize(&first, g1, glyph_options())
        .ok_or("expected a raster result")?;
    let reused_second = reused
        .rasterize(&second, g2, glyph_options())
        .ok_or("expected a raster result")?;
    let fresh = GlyphRasterizer::default()
        .rasterize(&second, g2, glyph_options())
        .ok_or("expected a raster result")?;
    assert_eq!(reused_second, fresh);
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn embedded_sbix_bitmap_rasterizes_and_bakes_fractional_phase()
-> Result<(), Box<dyn std::error::Error>> {
    use skrifa::MetadataProvider;
    let bytes = std::fs::read("/System/Library/Fonts/Apple Color Emoji.ttc")?;
    let font = FontData::new(Blob::from(bytes), 0);
    let face = skrifa::FontRef::from_index(font.data.as_ref(), 0)?;
    let gid = face
        .charmap()
        .map('😀')
        .ok_or("the face has an emoji glyph")?
        .to_u32();
    let mut rasterizer = GlyphRasterizer::default();
    let integer = rasterizer
        .rasterize(&font, gid, glyph_options())
        .ok_or("expected a raster result")?;
    let fractional = rasterizer
        .rasterize(
            &font,
            gid,
            GlyphRasterOptions {
                pixel_phase: [0.5, 0.5],
                ..glyph_options()
            },
        )
        .ok_or("expected a raster result")?;
    assert!(integer.pixel_phase_applied && fractional.pixel_phase_applied);
    assert!(!integer.pixels.is_empty());
    assert_ne!(integer.pixels, fractional.pixels);
    Ok(())
}

#[cfg(target_os = "macos")]
#[test]
fn outline_phase_changes_pixels_and_whitespace_stays_empty()
-> Result<(), Box<dyn std::error::Error>> {
    use skrifa::MetadataProvider;
    let bytes = std::fs::read("/System/Library/Fonts/Apple Symbols.ttf")?;
    let font = FontData::new(Blob::from(bytes), 0);
    let face = skrifa::FontRef::from_index(font.data.as_ref(), 0)?;
    let mut rasterizer = GlyphRasterizer::default();
    let h = face
        .charmap()
        .map('H')
        .ok_or("the face has an outline glyph")?
        .to_u32();
    let base = rasterizer
        .rasterize(&font, h, glyph_options())
        .ok_or("expected a raster result")?;
    let phase = rasterizer
        .rasterize(
            &font,
            h,
            GlyphRasterOptions {
                pixel_phase: [0.0, 0.25],
                ..glyph_options()
            },
        )
        .ok_or("expected a raster result")?;
    assert!(base.pixel_phase_applied && phase.pixel_phase_applied);
    assert_ne!(base.pixels, phase.pixels);
    let space = face
        .charmap()
        .map(' ')
        .ok_or("the face has a space glyph")?
        .to_u32();
    let empty = rasterizer
        .rasterize(&font, space, glyph_options())
        .ok_or("expected a raster result")?;
    assert_eq!((empty.width, empty.height), (0, 0));
    assert!(empty.pixels.is_empty());
    Ok(())
}

fn glyph_options() -> GlyphRasterOptions<'static> {
    GlyphRasterOptions {
        pixels_per_em: 16.0,
        pixel_phase: [0.0, 0.0],
        normalized_coords: &[],
        synthesis: Default::default(),
        foreground: [0, 0, 0, 255],
    }
}
