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

#[test]
fn embedded_bgra_and_mask_strikes_render_without_glifo_format_support()
-> Result<(), Box<dyn std::error::Error>> {
    use skrifa::bitmap::{BitmapData, BitmapGlyph, MaskData, Origin};

    let font = FontData::new(
        Blob::from(caret_font_roles::default_math_font().to_vec()),
        0,
    );
    let face = skrifa::FontRef::from_index(font.data.as_ref(), 0)?;
    let options = GlyphRasterOptions {
        foreground: [255, 0, 0, 255],
        ..glyph_options()
    };
    let make_bitmap = |data| BitmapGlyph {
        data,
        bearing_x: 0.0,
        bearing_y: 0.0,
        inner_bearing_x: 0.0,
        inner_bearing_y: 0.0,
        ppem_x: options.pixels_per_em,
        ppem_y: options.pixels_per_em,
        advance: None,
        width: 2,
        height: 1,
        placement_origin: Origin::TopLeft,
    };

    let bgra = make_bitmap(BitmapData::Bgra(&[8, 16, 24, 128, 30, 20, 10, 255]));
    let image = super::rasterize_bitmap_glyph(&face, &bgra, options)
        .ok_or("expected a rendered BGRA strike")?;
    assert_eq!(
        (image.width, image.height, image.left, image.top),
        (2, 1, 0, 0)
    );
    assert_eq!(image.pixels, [24, 16, 8, 128, 10, 20, 30, 255]);

    let mask = make_bitmap(BitmapData::Mask(MaskData {
        bpp: 2,
        is_packed: false,
        data: &[0b01_10_00_00, 0], // 行范围只包含首字节。
    }));
    let image = super::rasterize_bitmap_glyph(&face, &mask, options)
        .ok_or("expected a rendered monochrome strike")?;
    assert_eq!(
        (image.width, image.height, image.left, image.top),
        (2, 1, 0, 0)
    );
    assert_eq!(image.pixels, [85, 0, 0, 85, 170, 0, 0, 170]);

    let truncated = make_bitmap(BitmapData::Bgra(&[8, 16, 24, 128]));
    assert!(super::rasterize_bitmap_glyph(&face, &truncated, options).is_none());
    Ok(())
}

#[test]
fn broken_colr_falls_back_to_png_and_broken_png_to_outline()
-> Result<(), Box<dyn std::error::Error>> {
    use skrifa::{MetadataProvider, raw::TableProvider};
    use vello_cpu::Pixmap;

    let bytes = caret_font_roles::default_math_font();
    let face = skrifa::FontRef::new(bytes)?;
    let glyph = face.charmap().map('I').ok_or("expected a fallback glyph")?;
    let glyph_index = u16::try_from(glyph.to_u32())?;
    let glyph_count = u32::from(face.maxp()?.num_glyphs());
    // COLRv0 查得到 base glyph，图层索引 1 超出单一 layer 的范围。
    let mut colr = vec![0, 0, 0, 1, 0, 0, 0, 14, 0, 0, 0, 20, 0, 1];
    colr.extend(glyph_index.to_be_bytes());
    colr.extend([0, 1, 0, 1]);
    colr.extend(glyph_index.to_be_bytes());
    colr.extend([0xff, 0xff]);

    let mut pixel = Pixmap::new(1, 1);
    pixel
        .data_as_u8_slice_mut()
        .copy_from_slice(&[0, 0, 255, 255]);
    let mut png = pixel.into_png()?;
    let png_len = u32::try_from(png.len())?;
    let mut rasterizer = GlyphRasterizer::default();
    let base_font = FontData::new(Blob::from(bytes.to_vec()), 0);
    let outline = rasterizer
        .rasterize(&base_font, glyph.to_u32(), glyph_options())
        .ok_or("expected the normal outline")?;
    for valid_png in [true, false] {
        // 一个 16 ppem 的 sbix strike，只有目标 glyph 具有 PNG 数据。
        let mut sbix = vec![0, 1, 0, 1, 0, 0, 0, 1, 0, 0, 0, 12, 0, 16, 0, 72];
        let glyph_data_offset = 4 + (glyph_count + 1) * 4;
        for index in 0..=glyph_count {
            let offset = if index > u32::from(glyph_index) {
                glyph_data_offset + 8 + png_len
            } else {
                glyph_data_offset
            };
            sbix.extend(offset.to_be_bytes());
        }
        sbix.extend([0, 2, 0, 3, b'p', b'n', b'g', b' ']);
        if !valid_png {
            png[0] = 0;
        }
        sbix.extend_from_slice(&png);
        let font = font_with_tables(&face, &[(b"sbix", &sbix), (b"COLR", &colr)])?;
        let face = skrifa::FontRef::new(font.data.as_ref())?;
        assert!(face.color_glyphs().get(glyph).is_some());
        assert!(
            face.bitmap_strikes()
                .glyph_for_size(skrifa::instance::Size::new(16.0), glyph)
                .is_some()
        );
        let rendered = rasterizer
            .rasterize(&font, glyph.to_u32(), glyph_options())
            .ok_or("expected a fallback raster")?;
        if valid_png {
            assert_eq!((rendered.left, rendered.top), (2, 4));
            assert_eq!(rendered.pixels, [0, 0, 255, 255]);
        } else {
            assert_eq!(rendered, outline);
        }
    }
    Ok(())
}

#[test]
fn colr_composite_keeps_translated_layers_inside_the_clip_box()
-> Result<(), Box<dyn std::error::Error>> {
    use skrifa::{MetadataProvider, raw::TableProvider};

    let face = skrifa::FontRef::new(caret_font_roles::default_math_font())?;
    let glyph = face.charmap().map('I').ok_or("expected a layer glyph")?;
    let glyph_bytes = u16::try_from(glyph.to_u32())?.to_be_bytes();
    assert_eq!(face.head()?.units_per_em(), 1000);

    let mut colr = vec![0, 1];
    colr.extend([0; 12]); // Empty COLRv0 fields.
    colr.extend([0, 0, 0, 34, 0, 0, 0, 0, 0, 0, 0, 82]); // BaseGlyphList, LayerList, ClipList.
    colr.extend([0; 8]); // No variation index map or item data.
    colr.extend([0, 0, 0, 1]);
    colr.extend(glyph_bytes);
    colr.extend([0, 0, 0, 10]); // Root paint at the end of the single base record.
    colr.extend([32, 0, 0, 8, 3, 0, 0, 27]); // PaintComposite, source-over.
    colr.extend([14, 0, 0, 8, 1, 244, 0, 100]); // PaintTranslate by (500, 100).
    for palette_index in [1, 0] {
        colr.extend([10, 0, 0, 6]); // PaintGlyph.
        colr.extend(glyph_bytes);
        colr.extend([2, 0, palette_index, 64, 0]); // Opaque PaintSolid.
    }
    assert_eq!(colr.len(), 82);
    colr.extend([1, 0, 0, 0, 1]); // ClipList, one record.
    colr.extend(glyph_bytes);
    colr.extend(glyph_bytes);
    colr.extend([0, 0, 12, 1]); // Offset, then ClipBox format.
    for edge in [0_i16, 0, 700, 625] {
        colr.extend(edge.to_be_bytes());
    }
    let cpal = [
        0, 0, 0, 2, 0, 1, 0, 2, 0, 0, 0, 14, 0, 0, // Header and first palette index.
        0, 0, 255, 255, 255, 0, 0, 255, // Red and blue.
    ];
    let font = font_with_tables(&face, &[(b"COLR", &colr), (b"CPAL", &cpal)])?;
    let image = GlyphRasterizer::default()
        .rasterize(
            &font,
            glyph.to_u32(),
            GlyphRasterOptions {
                pixels_per_em: 100.0,
                ..glyph_options()
            },
        )
        .ok_or("expected a rendered color glyph")?;
    let (pixels, _) = image.pixels.as_chunks::<4>();
    assert!(pixels.contains(&[255, 0, 0, 255]));
    assert!(pixels.contains(&[0, 0, 255, 255]));
    assert_eq!(image.left + i32::try_from(image.width)?, 70);
    assert!(image.top <= 63);
    Ok(())
}

fn font_with_tables(
    face: &skrifa::FontRef<'_>,
    added: &[(&[u8; 4], &[u8])],
) -> Result<FontData, Box<dyn std::error::Error>> {
    use skrifa::raw::types::Tag;

    let mut tables: Vec<_> = face
        .table_directory()
        .table_records()
        .iter()
        .filter_map(|record| {
            let tag = record.tag();
            Some((tag, face.table_data(tag)?.as_bytes()))
        })
        .collect();
    tables.extend(added.iter().map(|(tag, bytes)| (Tag::new(tag), *bytes)));
    tables.sort_unstable_by_key(|(tag, _)| *tag);
    let header = face
        .data()
        .as_bytes()
        .get(..4)
        .ok_or("invalid font header")?;
    let mut font = header.to_vec();
    font.extend(u16::try_from(tables.len())?.to_be_bytes());
    font.extend([0; 6]);
    let mut contents = Vec::new();
    let table_start = 12 + tables.len() * 16;
    for (tag, data) in tables {
        font.extend(tag.to_be_bytes());
        font.extend([0; 4]); // 读取器不校验测试表的 checksum。
        font.extend(u32::try_from(table_start + contents.len())?.to_be_bytes());
        font.extend(u32::try_from(data.len())?.to_be_bytes());
        contents.extend_from_slice(data);
        contents.resize(contents.len().next_multiple_of(4), 0);
    }
    font.extend(contents);
    Ok(FontData::new(Blob::from(font), 0))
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
