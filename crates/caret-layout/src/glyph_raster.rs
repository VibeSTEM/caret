//! 使用 Parley 已解析的字体面和 glyph ID 栅格化单个字形。
//
// SPDX-License-Identifier: Apache-2.0
// 署名：Yuki Lu

use parley::FontData;
use skrifa::{
    FontRef, GlyphId, MetadataProvider,
    bitmap::{BitmapData, BitmapFormat, BitmapGlyph, MaskData, Origin},
    color::{Brush, ColorGlyph, ColorPainter, CompositeMode, Transform},
    instance::{LocationRef, NormalizedCoord, Size},
    outline::{DrawSettings, OutlinePen, pen::ControlBoundsPen},
    raw::TableProvider,
    string::StringId,
};
use std::{
    collections::{HashMap, VecDeque},
    io::Cursor,
    sync::Arc,
};
use vello_cpu::{
    Glyph, Image, ImageSource, Pixmap, RenderContext, Resources,
    color::{AlphaColor, Srgb},
    kurbo::{Affine, Rect},
};
use zeno::{
    Angle, Command, Mask, Origin as MaskOrigin, PathBuilder, Transform as ZenoTransform, Vector,
};

/// 已栅格化字形；位置是相对基线的像素偏移，像素大小由请求方决定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RasterizedGlyph {
    pub width: u32,
    pub height: u32,
    pub left: i32,
    pub top: i32,
    /// true 表示小数相位已经进入像素，绘制方不可再次平移。
    pub pixel_phase_applied: bool,
    pub pixels: Vec<u8>,
}

/// 一次字形栅格化的像素尺寸、亚像素相位、字体实例和前景色。
#[derive(Debug, Clone, Copy)]
pub struct GlyphRasterOptions<'a> {
    pub pixels_per_em: f32,
    pub pixel_phase: [f32; 2],
    pub normalized_coords: &'a [i16],
    pub synthesis: fontique::Synthesis,
    pub foreground: [u8; 4],
}

#[derive(Default)]
pub struct GlyphRasterizer {
    cache: HashMap<GlyphRasterKey, CachedGlyph>,
    insertion_order: VecDeque<GlyphRasterKey>,
    cache_bytes: usize,
}

const MAX_GLYPH_CACHE_BYTES: usize = 16 * 1024 * 1024;
const MAX_GLYPH_CACHE_ENTRIES: usize = 8192;
const MAX_PIXELS_PER_EM: f32 = 4096.0;
const MAX_RENDER_PIXELS: usize = 16 * 1024 * 1024;
const RENDER_PADDING: i64 = 2;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct GlyphRasterKey {
    font_resource_id: u64,
    font_index: u32,
    glyph_id: u16,
    pixels_per_em: u32,
    pixel_phase: [u32; 2],
    normalized_coords: Vec<i16>,
    foreground: [u8; 4],
    embolden: bool,
    skew_degrees: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RasterizedGlyphKey(GlyphRasterKey);

impl RasterizedGlyphKey {
    pub fn new(font: &FontData, glyph_id: u32, options: GlyphRasterOptions<'_>) -> Option<Self> {
        if !options.pixels_per_em.is_finite()
            || options.pixels_per_em <= 0.0
            || options.pixels_per_em > MAX_PIXELS_PER_EM
            || options
                .pixel_phase
                .iter()
                .any(|p| !p.is_finite() || !(0.0..1.0).contains(p))
        {
            return None;
        }
        Some(Self(GlyphRasterKey {
            font_resource_id: font.data.id(),
            font_index: font.index,
            glyph_id: u16::try_from(glyph_id).ok()?,
            pixels_per_em: options.pixels_per_em.to_bits(),
            pixel_phase: options.pixel_phase.map(f32::to_bits),
            normalized_coords: options.normalized_coords.to_vec(),
            foreground: options.foreground,
            embolden: options.synthesis.embolden(),
            skew_degrees: options.synthesis.skew().map(f32::to_bits),
        }))
    }
}

struct CachedGlyph {
    image: Arc<RasterizedGlyph>,
}

impl GlyphRasterizer {
    pub fn rasterize(
        &mut self,
        font: &FontData,
        glyph_id: u32,
        options: GlyphRasterOptions<'_>,
    ) -> Option<Arc<RasterizedGlyph>> {
        self.rasterize_with_key(font, glyph_id, options)
            .map(|(_, image)| image)
    }

    pub fn rasterize_with_key(
        &mut self,
        font: &FontData,
        glyph_id: u32,
        options: GlyphRasterOptions<'_>,
    ) -> Option<(RasterizedGlyphKey, Arc<RasterizedGlyph>)> {
        let key = RasterizedGlyphKey::new(font, glyph_id, options)?;
        if let Some(cached) = self.cache.get(&key.0) {
            return Some((key, Arc::clone(&cached.image)));
        }
        let face = FontRef::from_index(font.data.as_ref(), font.index).ok()?;
        let glyph = GlyphId::new(u32::from(key.0.glyph_id));
        let coords: Vec<_> = options
            .normalized_coords
            .iter()
            .copied()
            .map(NormalizedCoord::from_bits)
            .collect();
        let location = LocationRef::new(&coords);
        let image = rasterize_glyph(font, &face, glyph, location, options)?;
        let image = Arc::new(image);
        if image.pixels.len() <= MAX_GLYPH_CACHE_BYTES {
            while self.cache_bytes.saturating_add(image.pixels.len()) > MAX_GLYPH_CACHE_BYTES
                || self.cache.len() >= MAX_GLYPH_CACHE_ENTRIES
            {
                let Some(oldest) = self.insertion_order.pop_front() else {
                    break;
                };
                if let Some(removed) = self.cache.remove(&oldest) {
                    self.cache_bytes = self.cache_bytes.saturating_sub(removed.image.pixels.len());
                }
            }
            self.cache_bytes += image.pixels.len();
            self.insertion_order.push_back(key.0.clone());
            self.cache.insert(
                key.0.clone(),
                CachedGlyph {
                    image: Arc::clone(&image),
                },
            );
        }
        Some((key, image))
    }
}

fn rasterize_glyph(
    font: &FontData,
    face: &FontRef<'_>,
    glyph: GlyphId,
    location: LocationRef<'_>,
    options: GlyphRasterOptions<'_>,
) -> Option<RasterizedGlyph> {
    if let Some(color) = face.color_glyphs().get(glyph)
        && let Some(image) = rasterize_color_glyph(font, face, color, glyph, location, options)
    {
        return Some(image);
    }
    let bitmap = face
        .bitmap_strikes()
        .glyph_for_size(Size::new(options.pixels_per_em), glyph);
    if let Some(color) = bitmap
        .as_ref()
        .filter(|glyph| !matches!(glyph.data, BitmapData::Mask(_)))
        && let Some(image) = rasterize_bitmap_glyph(face, color, options)
    {
        return Some(image);
    }
    let outline = rasterize_outline_glyph(font, face, glyph, location, options);
    if outline
        .as_ref()
        .is_some_and(|image| !image.pixels.is_empty())
    {
        return outline;
    }
    bitmap
        .as_ref()
        .filter(|glyph| matches!(glyph.data, BitmapData::Mask(_)))
        .and_then(|bitmap| rasterize_bitmap_glyph(face, bitmap, options))
        .or(outline)
}

#[derive(Clone, Copy, Debug)]
struct Bounds {
    min_x: f32,
    min_y: f32,
    max_x: f32,
    max_y: f32,
}

impl Bounds {
    fn new(min_x: f32, min_y: f32, max_x: f32, max_y: f32) -> Option<Self> {
        (min_x.is_finite()
            && min_y.is_finite()
            && max_x.is_finite()
            && max_y.is_finite()
            && max_x > min_x
            && max_y > min_y)
            .then_some(Self {
                min_x,
                min_y,
                max_x,
                max_y,
            })
    }
    fn union(self, other: Self) -> Self {
        Self {
            min_x: self.min_x.min(other.min_x),
            min_y: self.min_y.min(other.min_y),
            max_x: self.max_x.max(other.max_x),
            max_y: self.max_y.max(other.max_y),
        }
    }
    fn intersect(self, other: Self) -> Option<Self> {
        Self::new(
            self.min_x.max(other.min_x),
            self.min_y.max(other.min_y),
            self.max_x.min(other.max_x),
            self.max_y.min(other.max_y),
        )
    }
    fn skew_horizontally(self, shear: f32) -> Option<Self> {
        let x_at_min_y = shear * self.min_y;
        let x_at_max_y = shear * self.max_y;
        Self::new(
            self.min_x + x_at_min_y.min(x_at_max_y),
            self.min_y,
            self.max_x + x_at_min_y.max(x_at_max_y),
            self.max_y,
        )
    }

    fn transform(self, t: Transform) -> Option<Self> {
        let points = [
            t.transform(self.min_x, self.min_y),
            t.transform(self.min_x, self.max_y),
            t.transform(self.max_x, self.min_y),
            t.transform(self.max_x, self.max_y),
        ];
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for (x, y) in points {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
        Self::new(min_x, min_y, max_x, max_y)
    }
}

struct ColorBounds<'a> {
    font: &'a FontRef<'a>,
    location: LocationRef<'a>,
    transforms: Vec<Transform>,
    clips: Vec<Option<Bounds>>,
    bounds: Option<Bounds>,
}
impl<'a> ColorBounds<'a> {
    fn new(font: &'a FontRef<'a>, location: LocationRef<'a>) -> Self {
        Self {
            font,
            location,
            transforms: vec![Transform::IDENTITY],
            clips: Vec::new(),
            bounds: None,
        }
    }
    fn transform(&self) -> Transform {
        self.transforms
            .last()
            .copied()
            .unwrap_or(Transform::IDENTITY)
    }
    fn push_clip(&mut self, clip: Option<Bounds>) {
        let clipped = match (self.clips.last().copied(), clip) {
            (Some(Some(parent)), Some(child)) => parent.intersect(child),
            (Some(Some(parent)), None) => Some(parent),
            (Some(None), _) => None,
            (None, child) => child,
        };
        if let Some(b) = clipped {
            self.bounds = Some(self.bounds.map_or(b, |old| old.union(b)));
        }
        self.clips.push(clipped);
    }
}
impl ColorPainter for ColorBounds<'_> {
    fn push_transform(&mut self, t: Transform) {
        self.transforms.push(self.transform() * t);
    }
    fn pop_transform(&mut self) {
        if self.transforms.len() > 1 {
            self.transforms.pop();
        }
    }
    fn push_clip_glyph(&mut self, id: GlyphId) {
        let b = self.font.outline_glyphs().get(id).and_then(|glyph| {
            let mut pen = ControlBoundsPen::new();
            glyph
                .draw(
                    DrawSettings::unhinted(Size::unscaled(), self.location),
                    &mut pen,
                )
                .ok()?;
            let b = pen.bounding_box()?;
            Bounds::new(b.x_min, b.y_min, b.x_max, b.y_max)?.transform(self.transform())
        });
        self.push_clip(b);
    }
    fn push_clip_box(&mut self, b: skrifa::raw::types::BoundingBox<f32>) {
        self.push_clip(
            Bounds::new(b.x_min, b.y_min, b.x_max, b.y_max)
                .and_then(|b| b.transform(self.transform())),
        );
    }
    fn pop_clip(&mut self) {
        self.clips.pop();
    }
    fn fill(&mut self, _brush: Brush<'_>) {}
    fn push_layer(&mut self, _mode: CompositeMode) {}
}

fn rasterize_color_glyph(
    font: &FontData,
    face: &FontRef<'_>,
    color: ColorGlyph<'_>,
    gid: GlyphId,
    location: LocationRef<'_>,
    options: GlyphRasterOptions<'_>,
) -> Option<RasterizedGlyph> {
    let mut bounds = ColorBounds::new(face, location);
    color.paint(location, &mut bounds).ok()?;
    let bounds = bounds
        .bounds
        .or_else(|| outline_bounds(face, gid, location, 1.0))?;
    let upem = f32::from(face.head().ok()?.units_per_em());
    render_vello(
        font,
        gid,
        scale_bounds(bounds, options.pixels_per_em / upem)?,
        options,
    )
}

fn rasterize_bitmap_glyph(
    face: &FontRef<'_>,
    bitmap: &BitmapGlyph<'_>,
    options: GlyphRasterOptions<'_>,
) -> Option<RasterizedGlyph> {
    let source = decode_bitmap(bitmap, options.foreground)?;
    let upem = f32::from(face.head().ok()?.units_per_em());
    let x_scale = options.pixels_per_em / bitmap.ppem_x;
    let y_scale = options.pixels_per_em / bitmap.ppem_y;
    let apple_emoji = matches!(bitmap.data, BitmapData::Png(_))
        && face.bitmap_strikes().format() == Some(BitmapFormat::Sbix)
        && face
            .localized_strings(StringId::POSTSCRIPT_NAME)
            .any(|name| name.chars().eq("AppleColorEmoji".chars()));
    // Apple Color Emoji 的 sbix 使用固定基线偏移，沿用字体渲染器的度量约定。
    let (outer_x, outer_y) = if apple_emoji {
        (0.0, options.pixels_per_em / 8.0)
    } else {
        let font_scale = options.pixels_per_em / upem;
        (
            bitmap.bearing_x * font_scale,
            -bitmap.bearing_y * font_scale,
        )
    };
    let origin_y = match bitmap.placement_origin {
        Origin::TopLeft => 0.0,
        Origin::BottomLeft => -f32::from(source.height()),
    };
    let min_x = outer_x + x_scale * bitmap.inner_bearing_x;
    let max_x = min_x + x_scale * f32::from(source.width());
    let min_y_down = outer_y + y_scale * (-bitmap.inner_bearing_y + origin_y);
    let max_y_down = min_y_down + y_scale * f32::from(source.height());
    let bounds = Bounds::new(min_x, -max_y_down, max_x, -min_y_down)?;
    let rect = Rect::new(
        0.0,
        0.0,
        f64::from(source.width()),
        f64::from(source.height()),
    );
    let image = Image {
        image: ImageSource::Pixmap(Arc::new(source)),
        sampler: Default::default(),
    };
    let location = Affine::translate((f64::from(min_x), f64::from(min_y_down)))
        * Affine::scale_non_uniform(f64::from(x_scale), f64::from(y_scale));
    render_surface(bounds, options, |context, _, (baseline_x, baseline_y)| {
        let baseline = Affine::translate((
            baseline_x as f64 + f64::from(options.pixel_phase[0]),
            baseline_y as f64 + f64::from(options.pixel_phase[1]),
        ));
        context
            .set_transform(baseline * device_skew(options).unwrap_or(Affine::IDENTITY) * location);
        context.set_paint(image);
        context.fill_rect(&rect);
        Some(())
    })
}

fn decode_bitmap(bitmap: &BitmapGlyph<'_>, foreground: [u8; 4]) -> Option<Pixmap> {
    if let BitmapData::Png(data) = bitmap.data {
        // IHDR 中的真实尺寸可能与 strike 元数据不同，先限制解码分配。
        let width = u32::from_be_bytes(data.get(16..20)?.try_into().ok()?);
        let height = u32::from_be_bytes(data.get(20..24)?.try_into().ok()?);
        checked_surface(width, height, 4)?;
        return Pixmap::from_png(Cursor::new(data)).ok();
    }
    let width = u16::try_from(bitmap.width).ok()?;
    let height = u16::try_from(bitmap.height).ok()?;
    checked_surface(bitmap.width, bitmap.height, 4)?;
    let mut target = Pixmap::new(width, height);
    match &bitmap.data {
        BitmapData::Bgra(data) => {
            let length = pixel_len(bitmap.width, bitmap.height, 4)?;
            let pixels = data.get(..length)?.as_chunks::<4>().0;
            let rgba = target.data_as_u8_slice_mut().as_chunks_mut::<4>().0;
            for (output, &[b, g, r, a]) in rgba.iter_mut().zip(pixels) {
                *output = [r, g, b, a];
            }
        }
        BitmapData::Mask(mask) => {
            let bits = usize::from(mask.bpp);
            let pixels = pixel_len(bitmap.width, bitmap.height, 1)?;
            let length = if mask.is_packed {
                (pixels * bits).div_ceil(8)
            } else {
                (usize::from(width) * bits).div_ceil(8) * usize::from(height)
            };
            let data = MaskData {
                data: mask.data.get(..length)?,
                ..mask.clone()
            };
            let mut coverage = vec![0; pixels];
            data.decode_to_slice(bitmap.width, bitmap.height, &mut coverage)
                .ok()?;
            target
                .data_as_u8_slice_mut()
                .copy_from_slice(&colorize_alpha(&coverage, foreground)?);
        }
        BitmapData::Png(_) => return None,
    }
    Some(target)
}

fn rasterize_outline_glyph(
    font: &FontData,
    face: &FontRef<'_>,
    gid: GlyphId,
    location: LocationRef<'_>,
    options: GlyphRasterOptions<'_>,
) -> Option<RasterizedGlyph> {
    if options.synthesis.embolden()
        && let Some(bounds) = outline_bounds(face, gid, location, options.pixels_per_em)
        && let Some(bold) = render_vello(font, gid, bounds, options)
        && !bold.pixels.is_empty()
    {
        return Some(bold);
    }
    let Some(outline) = face.outline_glyphs().get(gid) else {
        let ink = face
            .glyph_metrics(Size::new(options.pixels_per_em), location)
            .bounds(gid)
            .is_some_and(|b| b.x_max > b.x_min && b.y_max > b.y_min);
        return (!ink).then(empty_glyph);
    };
    let mut path = Vec::<Command>::new();
    outline
        .draw(
            DrawSettings::unhinted(Size::new(options.pixels_per_em), location),
            &mut ZenoPath(&mut path),
        )
        .ok()?;
    if path.is_empty() {
        return Some(empty_glyph());
    }
    let skew = options.synthesis.skew().unwrap_or(0.0);
    let t = synthesis_skew(skew);
    let offset = Vector::new(options.pixel_phase[0], -options.pixel_phase[1]);
    let mut mask = Mask::new(path.as_slice());
    mask.origin(MaskOrigin::BottomLeft)
        .transform(Some(t))
        .offset(offset);
    let mut coverage_len = None;
    mask.inspect(|_, width, height| {
        coverage_len = checked_surface(width, height, 4).and_then(|()| pixel_len(width, height, 1));
    });
    let mut coverage = vec![0; coverage_len?];
    let placement = mask.render_into(&mut coverage, None);
    let pixels = colorize_alpha(&coverage, options.foreground)?;
    Some(RasterizedGlyph {
        width: placement.width,
        height: placement.height,
        left: placement.left,
        top: placement.top,
        pixel_phase_applied: true,
        pixels,
    })
}

struct ZenoPath<'a>(&'a mut Vec<Command>);
impl OutlinePen for ZenoPath<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to([x, y]);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to([x, y]);
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.0.quad_to([cx, cy], [x, y]);
    }
    fn curve_to(&mut self, cx: f32, cy: f32, c0: f32, c1: f32, x: f32, y: f32) {
        self.0.curve_to([cx, cy], [c0, c1], [x, y]);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

fn render_vello(
    font: &FontData,
    gid: GlyphId,
    bounds: Bounds,
    options: GlyphRasterOptions<'_>,
) -> Option<RasterizedGlyph> {
    render_surface(
        bounds,
        options,
        |context, resources, (baseline_x, baseline_y)| {
            context.set_paint(AlphaColor::<Srgb>::from_rgba8(
                options.foreground[0],
                options.foreground[1],
                options.foreground[2],
                options.foreground[3],
            ));
            let glyph = Glyph {
                id: gid.to_u32(),
                x: baseline_x as f32 + options.pixel_phase[0],
                y: baseline_y as f32 + options.pixel_phase[1],
            };
            let mut run = context
                .glyph_run(resources, font)
                .font_size(options.pixels_per_em)
                .normalized_coords(options.normalized_coords)
                .hint(false);
            if let Some(skew) = device_skew(options) {
                run = run.glyph_transform(skew);
            }
            if options.synthesis.embolden() {
                run =
                    run.font_embolden(glifo::FontEmbolden::new(vello_cpu::kurbo::Diagonal2::new(
                        f64::from(options.pixels_per_em * 0.03),
                        f64::from(options.pixels_per_em * 0.03),
                    )));
            }
            run.fill_glyphs([glyph].into_iter()).ok()
        },
    )
}

fn device_skew(options: GlyphRasterOptions<'_>) -> Option<Affine> {
    // 字体的 Y 向上，Vello 的设备坐标 Y 向下。
    options
        .synthesis
        .skew()
        .map(|skew| Affine::skew(-f64::from(skew.to_radians()), 0.0))
}

fn render_surface(
    mut bounds: Bounds,
    options: GlyphRasterOptions<'_>,
    draw: impl FnOnce(&mut RenderContext, &mut Resources, (i64, i64)) -> Option<()>,
) -> Option<RasterizedGlyph> {
    if options.synthesis.embolden() {
        let padding = options.pixels_per_em * 0.03;
        bounds = Bounds::new(
            bounds.min_x - padding,
            bounds.min_y - padding,
            bounds.max_x + padding,
            bounds.max_y + padding,
        )?;
    }
    if let Some(skew) = options.synthesis.skew() {
        bounds = bounds.skew_horizontally(skew.to_radians().tan())?;
    }
    let min_x = f64::from(bounds.min_x).floor() as i64;
    let max_x = f64::from(bounds.max_x).ceil() as i64;
    let min_y = f64::from(bounds.min_y).floor() as i64;
    let max_y = f64::from(bounds.max_y).ceil() as i64;
    let w = u32::try_from(max_x.checked_sub(min_x)?.checked_add(2 * RENDER_PADDING)?).ok()?;
    let h = u32::try_from(max_y.checked_sub(min_y)?.checked_add(2 * RENDER_PADDING)?).ok()?;
    checked_surface(w, h, 4)?;
    let baseline_x = RENDER_PADDING.checked_sub(min_x)?;
    let baseline_y = RENDER_PADDING.checked_add(max_y)?;
    let width = u16::try_from(w).ok()?;
    let height = u16::try_from(h).ok()?;
    let mut context = RenderContext::new(width, height);
    let mut resources = Resources::new();
    draw(&mut context, &mut resources, (baseline_x, baseline_y))?;
    context.flush();
    let mut target = Pixmap::new(width, height);
    context.render(&mut target, &mut resources);
    crop_pixmap(target, baseline_x, baseline_y)
}

fn crop_pixmap(target: Pixmap, baseline_x: i64, baseline_y: i64) -> Option<RasterizedGlyph> {
    let width = usize::from(target.width());
    let height = usize::from(target.height());
    let (mut x0, mut y0, mut x1, mut y1) = (width, height, 0usize, 0usize);
    let mut found = false;
    for (i, p) in target.data().iter().enumerate() {
        if p.a > 0 {
            let x = i % width;
            let y = i / width;
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
            found = true;
        }
    }
    if !found {
        return Some(empty_glyph());
    }
    let w = u32::try_from(x1.checked_sub(x0)?.checked_add(1)?).ok()?;
    let h = u32::try_from(y1.checked_sub(y0)?.checked_add(1)?).ok()?;
    checked_surface(w, h, 4)?;
    let mut pixels = Vec::with_capacity(pixel_len(w, h, 4)?);
    for y in y0..=y1 {
        for x in x0..=x1 {
            let p = target.data().get(y.checked_mul(width)?.checked_add(x)?)?;
            pixels.extend_from_slice(&[p.r, p.g, p.b, p.a]);
        }
    }
    Some(RasterizedGlyph {
        width: w,
        height: h,
        left: i32::try_from(i64::try_from(x0).ok()?.checked_sub(baseline_x)?).ok()?,
        top: i32::try_from(baseline_y.checked_sub(i64::try_from(y0).ok()?)?).ok()?,
        pixel_phase_applied: true,
        pixels,
    })
}

fn outline_bounds(
    face: &FontRef<'_>,
    gid: GlyphId,
    location: LocationRef<'_>,
    size: f32,
) -> Option<Bounds> {
    let b = face.glyph_metrics(Size::new(size), location).bounds(gid)?;
    Bounds::new(b.x_min, b.y_min, b.x_max, b.y_max)
}
fn scale_bounds(b: Bounds, s: f32) -> Option<Bounds> {
    Bounds::new(b.min_x * s, b.min_y * s, b.max_x * s, b.max_y * s)
}
fn checked_surface(w: u32, h: u32, c: usize) -> Option<()> {
    let n = pixel_len(w, h, 1)?;
    (n <= MAX_RENDER_PIXELS && pixel_len(w, h, c)? <= MAX_RENDER_PIXELS * 4).then_some(())
}
fn pixel_len(w: u32, h: u32, c: usize) -> Option<usize> {
    usize::try_from(w)
        .ok()?
        .checked_mul(usize::try_from(h).ok()?)?
        .checked_mul(c)
}
fn empty_glyph() -> RasterizedGlyph {
    RasterizedGlyph {
        width: 0,
        height: 0,
        left: 0,
        top: 0,
        pixel_phase_applied: true,
        pixels: Vec::new(),
    }
}
fn colorize_alpha(a: &[u8], fg: [u8; 4]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(a.len().checked_mul(4)?);
    for v in a {
        let alpha = (u16::from(*v) * u16::from(fg[3]) + 127) / 255;
        for c in &fg[..3] {
            out.push(u8::try_from((u16::from(*c) * alpha + 127) / 255).ok()?);
        }
        out.push(alpha as u8);
    }
    Some(out)
}
fn synthesis_skew(degrees: f32) -> ZenoTransform {
    ZenoTransform::skew(Angle::from_degrees(degrees), Angle::ZERO)
}

#[cfg(test)]
mod tests;
