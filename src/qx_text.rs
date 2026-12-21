//! Platform-neutral text layout primitives for Qorvexa controls.
//! Fixed-cell metrics are deterministic fallbacks; native font engines can
//! supply their own metrics without changing the byte-offset API.
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QxTextLayoutMetrics { pub glyph_advance: f32, pub line_height: f32, pub max_width: f32 }

#[derive(Debug, Clone, PartialEq)]
pub struct QxTextLine { pub byte_range: Range<usize>, pub caret_bytes: Vec<usize>, pub y: f32 }

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QxTextPoint { pub x: f32, pub y: f32 }

#[derive(Debug, Clone, PartialEq)]
pub struct QxTextLayout {
    pub text_bytes: usize, pub width: f32, pub height: f32,
    pub glyph_advance: f32, pub line_height: f32, pub lines: Vec<QxTextLine>,
}

impl QxTextLayout {
    pub fn new(text: &str, metrics: QxTextLayoutMetrics) -> Result<Self, String> {
        if !metrics.glyph_advance.is_finite() || metrics.glyph_advance <= 0.0
            || !metrics.line_height.is_finite() || metrics.line_height <= 0.0
            || !metrics.max_width.is_finite() || metrics.max_width <= 0.0 {
            return Err("text layout metrics must be finite and positive".into());
        }
        let max_columns = ((metrics.max_width / metrics.glyph_advance).floor() as usize).max(1);
        let mut lines = Vec::new();
        let mut line_start = 0usize;
        let mut caret_bytes = vec![0usize];
        let mut column = 0usize;
        for (byte, ch) in text.char_indices() {
            if ch == '\n' {
                lines.push(QxTextLine { byte_range: line_start..byte, caret_bytes, y: lines.len() as f32 * metrics.line_height });
                line_start = byte + 1;
                caret_bytes = vec![line_start];
                column = 0;
                continue;
            }
            if column == max_columns {
                lines.push(QxTextLine { byte_range: line_start..byte, caret_bytes, y: lines.len() as f32 * metrics.line_height });
                line_start = byte;
                caret_bytes = vec![byte];
                column = 0;
            }
            caret_bytes.push(byte + ch.len_utf8());
            column += 1;
        }
        lines.push(QxTextLine { byte_range: line_start..text.len(), caret_bytes, y: lines.len() as f32 * metrics.line_height });
        let widest = lines.iter().map(|line| line.caret_bytes.len().saturating_sub(1)).max().unwrap_or(0);
        Ok(Self {
            text_bytes: text.len(),
            width: (widest as f32 * metrics.glyph_advance).min(metrics.max_width),
            height: lines.len() as f32 * metrics.line_height,
            glyph_advance: metrics.glyph_advance, line_height: metrics.line_height, lines,
        })
    }

    pub fn caret_point(&self, byte_offset: usize) -> Option<QxTextPoint> {
        if byte_offset > self.text_bytes { return None; }
        let mut selected = None;
        for (index, line) in self.lines.iter().enumerate() {
            if let Some(column) = line.caret_bytes.iter().position(|byte| *byte == byte_offset) {
                selected = Some((index, column));
                if column == 0 { break; } // Prefer the next line at a soft-wrap boundary.
            }
        }
        let (line, column) = selected?;
        Some(QxTextPoint { x: column as f32 * self.glyph_advance, y: line as f32 * self.line_height })
    }

    pub fn hit_test(&self, x: f32, y: f32) -> Option<usize> {
        if !x.is_finite() || !y.is_finite() || self.lines.is_empty() { return None; }
        let line_index = (y.max(0.0) / self.line_height).floor() as usize;
        let line = self.lines.get(line_index.min(self.lines.len() - 1))?;
        let column = (x.max(0.0) / self.glyph_advance).round() as usize;
        line.caret_bytes.get(column.min(line.caret_bytes.len() - 1)).copied()
    }

    pub fn visible_line_range(&self, scroll_lines: usize, viewport_height: f32) -> Range<usize> {
        let count = if viewport_height.is_finite() && viewport_height > 0.0 {
            (viewport_height / self.line_height).ceil() as usize
        } else { 0 };
        let start = scroll_lines.min(self.lines.len());
        start..start.saturating_add(count).min(self.lines.len())
    }

    pub fn scroll_to_caret(&self, byte_offset: usize, current_scroll: usize, viewport_height: f32) -> usize {
        let Some(point) = self.caret_point(byte_offset) else {
            return current_scroll.min(self.lines.len().saturating_sub(1));
        };
        if !viewport_height.is_finite() || viewport_height <= 0.0 { return current_scroll; }
        let visible = (viewport_height / self.line_height).floor().max(1.0) as usize;
        let line = (point.y / self.line_height).floor() as usize;
        if line < current_scroll { line }
        else if line >= current_scroll.saturating_add(visible) { line + 1 - visible }
        else { current_scroll }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn metrics() -> QxTextLayoutMetrics { QxTextLayoutMetrics { glyph_advance: 6.0, line_height: 9.0, max_width: 12.0 } }

    #[test]
    fn wraps_text_and_maps_utf8_carets_to_visual_lines() {
        let layout = QxTextLayout::new("ab🙂cd", metrics()).unwrap();
        assert_eq!(layout.lines.len(), 3);
        assert_eq!(layout.lines[0].byte_range, 0..2);
        assert_eq!(layout.lines[1].byte_range, 2..7);
        assert_eq!(layout.lines[2].byte_range, 7..8);
        assert_eq!(layout.caret_point(2), Some(QxTextPoint { x: 0.0, y: 9.0 }));
        assert_eq!(layout.caret_point(6), Some(QxTextPoint { x: 6.0, y: 9.0 }));
        assert_eq!(layout.caret_point(3), None);
    }

    #[test]
    fn explicit_newlines_preserve_empty_visual_lines() {
        let layout = QxTextLayout::new("a\n\nb", metrics()).unwrap();
        assert_eq!(layout.lines.len(), 3);
        assert_eq!(layout.lines[0].byte_range, 0..1);
        assert_eq!(layout.lines[1].byte_range, 2..2);
        assert_eq!(layout.lines[2].byte_range, 3..4);
    }

    #[test]
    fn hit_testing_and_scroll_follow_visual_wrapping() {
        let layout = QxTextLayout::new("abcdef", metrics()).unwrap();
        assert_eq!(layout.hit_test(6.0, 9.0), Some(3));
        assert_eq!(layout.scroll_to_caret(6, 0, 9.0), 2);
        assert_eq!(layout.visible_line_range(1, 18.0), 1..3);
    }

    #[test]
    fn invalid_metrics_and_non_finite_pointer_positions_are_rejected() {
        assert!(QxTextLayout::new("x", QxTextLayoutMetrics { max_width: 0.0, ..metrics() }).is_err());
        let layout = QxTextLayout::new("x", metrics()).unwrap();
        assert_eq!(layout.hit_test(f32::NAN, 0.0), None);
    }
}
