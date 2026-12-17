//! 验证行高、基线和不同文字脚本的度量。

use super::{
    FontLineMetrics, InkBounds, InlineObjectMetrics, LineMetricsError, LineSpacing,
    calculate_content_line_metrics_with_grid, calculate_line_metrics,
    calculate_line_metrics_with_grid, row_spacing_for_content_line_spacing,
};
use std::ops::Range;

fn metrics(ascent_pt: f32, descent_pt: f32, leading_pt: f32) -> FontLineMetrics {
    FontLineMetrics {
        ascent_pt,
        descent_pt,
        leading_pt,
    }
}

fn object(height_pt: f32) -> InlineObjectMetrics {
    object_with_ascent_descent(height_pt * 0.8, height_pt * 0.2)
}

fn object_with_ascent_descent(ascent_pt: f32, descent_pt: f32) -> InlineObjectMetrics {
    InlineObjectMetrics {
        source_bytes: Range { start: 0, end: 1 },
        advance_pt: ascent_pt + descent_pt,
        ascent_pt,
        descent_pt,
        ink_bounds: InkBounds {
            left: 0.0,
            top: -ascent_pt,
            right: ascent_pt + descent_pt,
            bottom: descent_pt,
        },
    }
}

#[test]
fn natural_height_uses_max_font_metrics_and_centers_leading()
-> Result<(), Box<dyn std::error::Error>> {
    let result = calculate_line_metrics(
        &[metrics(8.0, 2.0, 2.0), metrics(7.0, 3.0, 1.0)],
        &[],
        metrics(8.0, 2.0, 0.0),
        LineSpacing::Natural,
    )?;

    assert_eq!(result.height_pt, 13.0);
    assert_eq!(result.baseline_pt, 9.0);
    assert!(!result.content_metrics_overflow_line_box);
    assert!(!result.clip_ink_to_line_height);
    Ok(())
}

#[test]
fn larger_font_content_is_a_floor_not_part_of_the_multiple_grid()
-> Result<(), Box<dyn std::error::Error>> {
    let result = calculate_line_metrics_with_grid(
        metrics(9.6, 2.4, 0.0),
        &[metrics(16.0, 4.0, 0.0)],
        &[],
        LineSpacing::Multiple { percent: 115 },
    )?;

    assert_eq!(result.height_pt, 20.0);
    assert_eq!(result.baseline_pt, 16.0);
    assert!(!result.content_metrics_overflow_line_box);
    Ok(())
}

#[test]
fn multiple_uses_combined_metrics_when_larger_font_ascent_and_descent_cross()
-> Result<(), Box<dyn std::error::Error>> {
    let result = calculate_line_metrics_with_grid(
        metrics(10.0, 4.0, 0.0),
        &[metrics(12.0, 1.0, 0.0)],
        &[],
        LineSpacing::Multiple { percent: 100 },
    )?;

    assert_eq!(result.height_pt, 16.0);
    assert_eq!(result.baseline_pt, 12.0);
    assert!(!result.content_metrics_overflow_line_box);
    Ok(())
}

#[test]
fn exactly_keeps_the_base_grid_baseline_when_larger_content_overflows()
-> Result<(), Box<dyn std::error::Error>> {
    let result = calculate_line_metrics_with_grid(
        metrics(9.6, 2.4, 0.0),
        &[metrics(16.0, 4.0, 0.0)],
        &[],
        LineSpacing::Exactly { centipoints: 1400 },
    )?;

    assert_eq!(result.height_pt, 14.0);
    assert!((result.baseline_pt - 10.6).abs() < 0.001);
    assert!(result.content_metrics_overflow_line_box);
    assert!(result.clip_ink_to_line_height);
    Ok(())
}

#[test]
fn exactly_content_line_spacing_does_not_require_a_nonnegative_body_baseline()
-> Result<(), LineMetricsError> {
    let spacing =
        row_spacing_for_content_line_spacing(LineSpacing::Exactly { centipoints: 100 }, 1.0, -0.5)?;

    assert_eq!(
        spacing,
        vibestem_grid_layout::RowSpacing::Exactly { height: 1.0 }
    );
    Ok(())
}

#[test]
fn multiple_keeps_combined_text_and_object_metrics_from_overlapping()
-> Result<(), Box<dyn std::error::Error>> {
    let result = calculate_line_metrics(
        &[metrics(8.0, 2.0, 0.0)],
        &[object(20.0)],
        metrics(8.0, 2.0, 0.0),
        LineSpacing::Multiple { percent: 50 },
    )?;

    assert_eq!(result.height_pt, 20.0);
    assert_eq!(result.baseline_pt, 16.0);
    assert!(!result.content_metrics_overflow_line_box);
    Ok(())
}

#[test]
fn multiple_keeps_text_descenders_below_a_tall_inline_object()
-> Result<(), Box<dyn std::error::Error>> {
    let result = calculate_line_metrics(
        &[metrics(8.0, 5.0, 0.0)],
        &[object_with_ascent_descent(20.0, 0.0)],
        metrics(8.0, 5.0, 0.0),
        LineSpacing::Multiple { percent: 115 },
    )?;

    assert!((result.height_pt - 25.975).abs() < 0.001);
    assert_eq!(result.baseline_pt, 20.0);
    assert!(!result.content_metrics_overflow_line_box);
    Ok(())
}

#[test]
fn multiple_scales_text_and_reports_metrics_overflow_below_natural_height()
-> Result<(), Box<dyn std::error::Error>> {
    let result = calculate_line_metrics(
        &[metrics(8.0, 2.0, 0.0)],
        &[],
        metrics(8.0, 2.0, 0.0),
        LineSpacing::Multiple { percent: 50 },
    )?;

    assert_eq!(result.height_pt, 5.0);
    assert_eq!(result.baseline_pt, 8.0);
    assert!(result.content_metrics_overflow_line_box);
    Ok(())
}

#[test]
fn at_least_uses_the_largest_of_content_objects_and_requested_minimum()
-> Result<(), Box<dyn std::error::Error>> {
    let result = calculate_line_metrics(
        &[metrics(8.0, 2.0, 1.0)],
        &[object(20.0)],
        metrics(8.0, 2.0, 0.0),
        LineSpacing::AtLeast {
            min_centipoints: 2500,
        },
    )?;

    assert_eq!(result.height_pt, 25.5);
    assert_eq!(result.baseline_pt, 16.0);
    assert!(!result.content_metrics_overflow_line_box);
    assert!(!result.clip_ink_to_line_height);
    Ok(())
}

#[test]
fn natural_line_height_rejects_zero_or_non_finite_sums() {
    assert_eq!(
        calculate_line_metrics(
            &[metrics(0.0, 0.0, 0.0)],
            &[],
            metrics(0.0, 0.0, 0.0),
            LineSpacing::Natural,
        ),
        Err(LineMetricsError::InvalidFontMetrics)
    );
    assert_eq!(
        calculate_line_metrics(
            &[metrics(f32::MAX, f32::MAX, 0.0)],
            &[],
            metrics(8.0, 2.0, 0.0),
            LineSpacing::Natural,
        ),
        Err(LineMetricsError::InvalidFontMetrics)
    );
}

#[test]
fn exactly_keeps_fixed_height_and_reports_ink_overflow() -> Result<(), Box<dyn std::error::Error>> {
    let result = calculate_line_metrics(
        &[metrics(10.0, 4.0, 1.0)],
        &[],
        metrics(10.0, 4.0, 0.0),
        LineSpacing::Exactly { centipoints: 500 },
    )?;

    assert_eq!(result.height_pt, 5.0);
    assert_eq!(result.baseline_pt, 1.0);
    assert!(result.content_metrics_overflow_line_box);
    assert!(result.clip_ink_to_line_height);
    Ok(())
}

#[test]
fn exactly_centers_content_when_fixed_line_box_exceeds_content()
-> Result<(), Box<dyn std::error::Error>> {
    let result = calculate_line_metrics(
        &[metrics(8.0, 2.0, 0.0)],
        &[],
        metrics(8.0, 2.0, 0.0),
        LineSpacing::Exactly { centipoints: 1600 },
    )?;

    assert_eq!(result.height_pt, 16.0);
    assert_eq!(result.baseline_pt, 11.0);
    assert!(!result.content_metrics_overflow_line_box);
    assert!(result.clip_ink_to_line_height);
    Ok(())
}

#[test]
fn object_ink_bounds_are_reported_separately_from_font_metrics()
-> Result<(), Box<dyn std::error::Error>> {
    let result = calculate_line_metrics(
        &[metrics(8.0, 2.0, 0.0)],
        &[object(20.0)],
        metrics(8.0, 2.0, 0.0),
        LineSpacing::Exactly { centipoints: 500 },
    )?;

    assert!(result.content_metrics_overflow_line_box);
    assert!(result.object_ink_overflows_line_box);
    assert!(result.clip_ink_to_line_height);
    Ok(())
}

#[test]
fn empty_line_uses_measured_paragraph_mark_metrics() -> Result<(), Box<dyn std::error::Error>> {
    let result = calculate_line_metrics(&[], &[], metrics(9.0, 3.0, 1.0), LineSpacing::Natural)?;

    assert_eq!(result.height_pt, 13.0);
    assert_eq!(result.baseline_pt, 9.5);
    Ok(())
}

#[test]
fn rejects_zero_multiple_and_non_finite_font_metrics() {
    assert_eq!(
        calculate_line_metrics(
            &[metrics(f32::NAN, 2.0, 0.0)],
            &[],
            metrics(8.0, 2.0, 0.0),
            LineSpacing::Natural,
        ),
        Err(LineMetricsError::InvalidFontMetrics)
    );
    assert_eq!(
        calculate_line_metrics(
            &[metrics(8.0, 2.0, 0.0)],
            &[],
            metrics(8.0, 2.0, 0.0),
            LineSpacing::Multiple { percent: 0 },
        ),
        Err(LineMetricsError::InvalidLineSpacing)
    );
}

#[test]
fn malformed_inline_object_geometry_is_rejected_before_line_layout() {
    let mut invalid_range = object(10.0);
    invalid_range.source_bytes = 2..2;
    let mut invalid_advance = object(10.0);
    invalid_advance.advance_pt = f32::INFINITY;
    let mut inverted_ink = object(10.0);
    inverted_ink.ink_bounds.left = inverted_ink.ink_bounds.right + 1.0;
    let mut non_finite_ink = object(10.0);
    non_finite_ink.ink_bounds.top = f32::NAN;

    for invalid in [invalid_range, invalid_advance, inverted_ink, non_finite_ink] {
        let Err(error) = calculate_line_metrics(
            &[metrics(8.0, 2.0, 0.0)],
            &[invalid],
            metrics(8.0, 2.0, 0.0),
            LineSpacing::Natural,
        ) else {
            panic!("invalid object must not produce a line box");
        };
        assert_eq!(error, LineMetricsError::InvalidObjectMetrics);
        assert_eq!(error.to_string(), "layout.invalid_object_metrics");
    }
}

#[test]
fn content_line_metrics_reuse_grid_row_spacing_semantics() -> Result<(), Box<dyn std::error::Error>>
{
    let line_grid = metrics(8.0, 2.0, 1.0);

    // ExpandToFit：保留正文基线，只补足内容越出基础行框的上下边缘。
    let natural =
        calculate_content_line_metrics_with_grid(line_grid, 5.0, 3.0, LineSpacing::Natural)?;
    assert_eq!(natural.height_pt, 11.5);
    assert_eq!(natural.baseline_pt, 8.5);
    assert!(!natural.content_metrics_overflow_line_box);
    assert!(!natural.object_ink_overflows_line_box);
    assert!(!natural.clip_ink_to_line_height);

    // 内容 descent 恰好等于行框基线下方距离时不算 ink 溢出。
    let descending =
        calculate_content_line_metrics_with_grid(line_grid, 5.0, 30.0, LineSpacing::Natural)?;
    assert_eq!(descending.height_pt, 38.5);
    assert_eq!(descending.baseline_pt, 8.5);
    assert!(!descending.object_ink_overflows_line_box);

    // 有符号内容度量先夹到 0：负 ascent/descent 不收缩正文行框。
    let negative =
        calculate_content_line_metrics_with_grid(line_grid, -5.0, -4.0, LineSpacing::Natural)?;
    assert_eq!(negative.height_pt, 11.0);
    assert_eq!(negative.baseline_pt, 8.5);
    assert!(!negative.content_metrics_overflow_line_box);
    assert!(!negative.object_ink_overflows_line_box);

    // AtLeast 先解析正文基础行框，再由 ExpandToFit 扩展内容边缘。
    let at_least = calculate_content_line_metrics_with_grid(
        line_grid,
        100.0,
        0.0,
        LineSpacing::AtLeast {
            min_centipoints: 1400,
        },
    )?;
    assert_eq!(at_least.height_pt, 104.0);
    assert_eq!(at_least.baseline_pt, 100.0);
    assert!(!at_least.content_metrics_overflow_line_box);
    assert!(!at_least.clip_ink_to_line_height);
    Ok(())
}

#[test]
fn content_line_metrics_keep_fixed_spacing_clipping_and_ink_flags()
-> Result<(), Box<dyn std::error::Error>> {
    let exactly = calculate_content_line_metrics_with_grid(
        metrics(8.0, 2.0, 1.0),
        20.0,
        10.0,
        LineSpacing::Exactly { centipoints: 1200 },
    )?;
    assert_eq!(exactly.height_pt, 12.0);
    assert_eq!(exactly.baseline_pt, 9.5);
    assert!(exactly.content_metrics_overflow_line_box);
    assert!(exactly.object_ink_overflows_line_box);
    assert!(exactly.clip_ink_to_line_height);

    // 固定行距允许基线与行框为负；ink 溢出只按原 signed 内容度量报告。
    let negative_baseline = calculate_content_line_metrics_with_grid(
        metrics(10.0, 10.0, 0.0),
        -20.0,
        -20.0,
        LineSpacing::Exactly { centipoints: 100 },
    )?;
    assert_eq!(negative_baseline.height_pt, 1.0);
    assert_eq!(negative_baseline.baseline_pt, -9.0);
    assert!(negative_baseline.content_metrics_overflow_line_box);
    assert!(!negative_baseline.object_ink_overflows_line_box);
    assert!(negative_baseline.clip_ink_to_line_height);
    Ok(())
}

#[test]
fn content_line_metrics_preserve_invalid_input_error_paths() {
    // Multiple 缩小的行框低于正文基线时，共享网格拒绝越界的 ExpandToFit 基础行框。
    assert_eq!(
        calculate_content_line_metrics_with_grid(
            metrics(10.0, 0.0, 0.0),
            0.0,
            0.0,
            LineSpacing::Multiple { percent: 50 },
        ),
        Err(LineMetricsError::InvalidObjectMetrics)
    );
    // 内容度量在进入行距解析前即被拒绝。
    assert_eq!(
        calculate_content_line_metrics_with_grid(
            metrics(8.0, 2.0, 1.0),
            f32::NAN,
            0.0,
            LineSpacing::Natural,
        ),
        Err(LineMetricsError::InvalidObjectMetrics)
    );
    // 字体度量、行距与行框求和非有限值仍走正文行框入口。
    assert_eq!(
        calculate_content_line_metrics_with_grid(
            metrics(f32::NAN, 2.0, 1.0),
            0.0,
            0.0,
            LineSpacing::Natural,
        ),
        Err(LineMetricsError::InvalidFontMetrics)
    );
    assert_eq!(
        calculate_content_line_metrics_with_grid(
            metrics(f32::MAX, f32::MAX, 0.0),
            0.0,
            0.0,
            LineSpacing::Natural,
        ),
        Err(LineMetricsError::InvalidFontMetrics)
    );
    assert_eq!(
        calculate_content_line_metrics_with_grid(
            metrics(8.0, 2.0, 1.0),
            0.0,
            0.0,
            LineSpacing::Exactly { centipoints: 0 },
        ),
        Err(LineMetricsError::InvalidLineSpacing)
    );
}
