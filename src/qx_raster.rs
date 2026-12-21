use crate::qx_ui::{
    QxRenderBackend, QxRenderCommand, QxRenderFrame, QxRenderPrimitive, QxRect,
};

/// RGBA color used by Qorvexa's deterministic CPU renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QxColor {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
    pub alpha: u8,
}

impl QxColor {
    pub const fn rgb(red: u8, green: u8, blue: u8) -> Self {
        Self { red, green, blue, alpha: 255 }
    }
}

/// Small theme contract shared by the software renderer and future adapters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QxRasterTheme {
    pub background: QxColor,
    pub surface: QxColor,
    pub foreground: QxColor,
    pub muted: QxColor,
    pub accent: QxColor,
    pub border: QxColor,
}

impl Default for QxRasterTheme {
    fn default() -> Self {
        Self {
            background: QxColor::rgb(18, 20, 27),
            surface: QxColor::rgb(35, 39, 49),
            foreground: QxColor::rgb(245, 247, 250),
            muted: QxColor::rgb(155, 164, 178),
            accent: QxColor::rgb(67, 126, 245),
            border: QxColor::rgb(91, 101, 119),
        }
    }
}

/// Bounded RGBA software framebuffer. Coordinates are logical UI units rounded
/// to physical pixels; this first backend uses a 1:1 scale.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QxRasterImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl QxRasterImage {
    pub fn pixel(&self, x: u32, y: u32) -> Option<QxColor> {
        if x >= self.width || y >= self.height { return None; }
        let offset = ((y as usize * self.width as usize) + x as usize) * 4;
        Some(QxColor {
            red: self.pixels[offset],
            green: self.pixels[offset + 1],
            blue: self.pixels[offset + 2],
            alpha: self.pixels[offset + 3],
        })
    }
}

/// A real, dependency-free CPU renderer for Qorvexa semantic frames.
/// It draws control geometry and a compact built-in 5x7 bitmap font. Image
/// widgets currently render a labelled placeholder; decoding image formats
/// and GPU/native presentation are separate adapter milestones.
#[derive(Debug, Clone)]
pub struct QxRasterRenderer {
    pub theme: QxRasterTheme,
    image: Option<QxRasterImage>,
}

impl Default for QxRasterRenderer {
    fn default() -> Self { Self::new(QxRasterTheme::default()) }
}

impl QxRasterRenderer {
    pub fn new(theme: QxRasterTheme) -> Self { Self { theme, image: None } }

    pub fn image(&self) -> Option<&QxRasterImage> { self.image.as_ref() }

    fn render(&self, frame: &QxRenderFrame) -> Result<QxRasterImage, String> {
        let width = frame.viewport.width.ceil();
        let height = frame.viewport.height.ceil();
        if !width.is_finite() || !height.is_finite() || width < 1.0 || height < 1.0
            || width > 4096.0 || height > 4096.0
        {
            return Err("raster viewport must be between 1 and 4096 pixels per axis".into());
        }
        let width = width as u32;
        let height = height as u32;
        let byte_len = (width as usize).checked_mul(height as usize)
            .and_then(|size| size.checked_mul(4))
            .ok_or_else(|| "raster framebuffer size overflow".to_string())?;
        let mut image = QxRasterImage { width, height, pixels: vec![0; byte_len] };
        fill_rect(&mut image, frame.viewport, self.theme.background);
        for command in &frame.commands {
            let is_embedded_placeholder = command.primitive_is_text()
                && !command.path.is_empty()
                && frame.commands.iter().any(|parent| {
                    parent.path.as_slice() == &command.path[..command.path.len() - 1]
                        && matches!(&parent.primitive, QxRenderPrimitive::TextInput { .. })
                });
            if !is_embedded_placeholder {
                self.draw_command(&mut image, command);
            }
        }
        Ok(image)
    }

    fn draw_command(&self, image: &mut QxRasterImage, command: &QxRenderCommand) {
        let rect = command.bounds;
        match &command.primitive {
            QxRenderPrimitive::Surface => {
                fill_rect(image, rect, self.theme.background);
            }
            QxRenderPrimitive::Text { text } => {
                draw_text(image, rect, text, self.theme.foreground);
            }
            QxRenderPrimitive::Button { label } => {
                fill_rect(image, rect, self.theme.accent);
                draw_text(image, inset(rect, 8.0, 4.0), label, self.theme.foreground);
            }
            QxRenderPrimitive::Image { alt, .. } => {
                fill_rect(image, rect, self.theme.surface);
                stroke_rect(image, rect, self.theme.border);
                if !alt.is_empty() { draw_text(image, inset(rect, 4.0, 4.0), alt, self.theme.muted); }
            }
            QxRenderPrimitive::TextInput { value, label, placeholder } => {
                fill_rect(image, rect, self.theme.surface);
                stroke_rect(image, rect, self.theme.border);
                let content = if value.is_empty() {
                    placeholder.as_deref().unwrap_or(label)
                } else { value.as_str() };
                draw_text(image, inset(rect, 6.0, 4.0), content, if value.is_empty() { self.theme.muted } else { self.theme.foreground });
            }
            QxRenderPrimitive::Checkbox { checked, label } => {
                let side = rect.height.min(18.0).max(0.0);
                let square = QxRect { x: rect.x, y: rect.y + (rect.height - side) / 2.0, width: side, height: side };
                fill_rect(image, square, self.theme.surface);
                stroke_rect(image, square, self.theme.border);
                if *checked {
                    let mark = QxRect { x: square.x + 4.0, y: square.y + 4.0, width: (side - 8.0).max(0.0), height: (side - 8.0).max(0.0) };
                    fill_rect(image, mark, self.theme.accent);
                }
                let text_bounds = QxRect { x: rect.x + side + 6.0, y: rect.y, width: (rect.width - side - 6.0).max(0.0), height: rect.height };
                draw_text(image, text_bounds, label, self.theme.foreground);
            }
        }
    }
}

impl QxRenderBackend for QxRasterRenderer {
    fn submit_frame(&mut self, frame: &QxRenderFrame) -> Result<(), String> {
        self.image = Some(self.render(frame)?);
        Ok(())
    }
}

impl QxRenderCommand {
    fn primitive_is_text(&self) -> bool {
        matches!(&self.primitive, QxRenderPrimitive::Text { .. })
    }
}

fn inset(rect: QxRect, horizontal: f32, vertical: f32) -> QxRect {
    QxRect {
        x: rect.x + horizontal,
        y: rect.y + vertical,
        width: (rect.width - horizontal * 2.0).max(0.0),
        height: (rect.height - vertical * 2.0).max(0.0),
    }
}

fn clipped_bounds(image: &QxRasterImage, rect: QxRect) -> Option<(i32, i32, i32, i32)> {
    if !rect.x.is_finite() || !rect.y.is_finite() || !rect.width.is_finite()
        || !rect.height.is_finite() || rect.width <= 0.0 || rect.height <= 0.0
    { return None; }
    let left = rect.x.floor().max(0.0).min(image.width as f32) as i32;
    let top = rect.y.floor().max(0.0).min(image.height as f32) as i32;
    let right = (rect.x + rect.width).ceil().max(0.0).min(image.width as f32) as i32;
    let bottom = (rect.y + rect.height).ceil().max(0.0).min(image.height as f32) as i32;
    (right > left && bottom > top).then_some((left, top, right, bottom))
}

fn fill_rect(image: &mut QxRasterImage, rect: QxRect, color: QxColor) {
    let Some((left, top, right, bottom)) = clipped_bounds(image, rect) else { return; };
    for y in top..bottom {
        for x in left..right {
            let offset = ((y as usize * image.width as usize) + x as usize) * 4;
            image.pixels[offset] = color.red;
            image.pixels[offset + 1] = color.green;
            image.pixels[offset + 2] = color.blue;
            image.pixels[offset + 3] = color.alpha;
        }
    }
}

fn stroke_rect(image: &mut QxRasterImage, rect: QxRect, color: QxColor) {
    if rect.width <= 0.0 || rect.height <= 0.0 { return; }
    fill_rect(image, QxRect { x: rect.x, y: rect.y, width: rect.width, height: 1.0 }, color);
    fill_rect(image, QxRect { x: rect.x, y: rect.y + rect.height - 1.0, width: rect.width, height: 1.0 }, color);
    fill_rect(image, QxRect { x: rect.x, y: rect.y, width: 1.0, height: rect.height }, color);
    fill_rect(image, QxRect { x: rect.x + rect.width - 1.0, y: rect.y, width: 1.0, height: rect.height }, color);
}

fn draw_text(image: &mut QxRasterImage, rect: QxRect, text: &str, color: QxColor) {
    let mut x = rect.x.floor() as i32;
    let mut y = rect.y.floor() as i32;
    let start_x = x;
    let max_x = (rect.x + rect.width).floor() as i32;
    let max_y = (rect.y + rect.height).floor() as i32;
    for character in text.chars() {
        if character == '\n' {
            x = start_x;
            y += 9;
            continue;
        }
        if x + 5 > max_x {
            x = start_x;
            y += 9;
        }
        if y + 7 > max_y { break; }
        let rows = glyph(character);
        for (row, bits) in rows.iter().enumerate() {
            for column in 0..5 {
                if bits & (1 << (4 - column)) != 0 {
                    let px = x + column;
                    let py = y + row as i32;
                    let min_x = rect.x.ceil() as i32;
                    let min_y = rect.y.ceil() as i32;
                    if px >= min_x && py >= min_y && px < max_x
                        && py < max_y && px < image.width as i32 && py < image.height as i32
                    {
                        let offset = ((py as usize * image.width as usize) + px as usize) * 4;
                        image.pixels[offset] = color.red;
                        image.pixels[offset + 1] = color.green;
                        image.pixels[offset + 2] = color.blue;
                        image.pixels[offset + 3] = color.alpha;
                    }
                }
            }
        }
        x += 6;
    }
}

/// Compact 5x7 glyphs. Lowercase is intentionally rendered as uppercase in
/// this starter bitmap face; unsupported Unicode is shown as a replacement box.
fn glyph(character: char) -> [u8; 7] {
    match character.to_ascii_uppercase() {
        'A' => [14,17,17,31,17,17,17], 'B' => [30,17,17,30,17,17,30],
        'C' => [14,17,16,16,16,17,14], 'D' => [30,17,17,17,17,17,30],
        'E' => [31,16,16,30,16,16,31], 'F' => [31,16,16,30,16,16,16],
        'G' => [14,17,16,23,17,17,15], 'H' => [17,17,17,31,17,17,17],
        'I' => [14,4,4,4,4,4,14], 'J' => [7,2,2,2,18,18,12],
        'K' => [17,18,20,24,20,18,17], 'L' => [16,16,16,16,16,16,31],
        'M' => [17,27,21,21,17,17,17], 'N' => [17,25,21,19,17,17,17],
        'O' => [14,17,17,17,17,17,14], 'P' => [30,17,17,30,16,16,16],
        'Q' => [14,17,17,17,21,18,13], 'R' => [30,17,17,30,20,18,17],
        'S' => [15,16,16,14,1,1,30], 'T' => [31,4,4,4,4,4,4],
        'U' => [17,17,17,17,17,17,14], 'V' => [17,17,17,17,17,10,4],
        'W' => [17,17,17,21,21,21,10], 'X' => [17,17,10,4,10,17,17],
        'Y' => [17,17,10,4,4,4,4], 'Z' => [31,1,2,4,8,16,31],
        '0' => [14,17,19,21,25,17,14], '1' => [4,12,4,4,4,4,14],
        '2' => [14,17,1,2,4,8,31], '3' => [30,1,1,14,1,1,30],
        '4' => [2,6,10,18,31,2,2], '5' => [31,16,16,30,1,1,30],
        '6' => [14,16,16,30,17,17,14], '7' => [31,1,2,4,8,8,8],
        '8' => [14,17,17,14,17,17,14], '9' => [14,17,17,15,1,1,14],
        ' ' => [0;7], '.' => [0,0,0,0,0,12,12], ',' => [0,0,0,0,4,4,8],
        ':' => [0,4,4,0,4,4,0], ';' => [0,4,4,0,4,4,8],
        '-' => [0,0,0,31,0,0,0], '_' => [0,0,0,0,0,0,31],
        '!' => [4,4,4,4,4,0,4], '?' => [14,17,1,2,4,0,4],
        '/' => [1,2,2,4,8,8,16], '@' => [14,17,23,21,23,16,14],
        '#' => [10,31,10,10,31,10,0], '(' => [2,4,8,8,8,4,2],
        ')' => [8,4,2,2,2,4,8], '+' => [0,4,4,31,4,4,0],
        '=' => [0,31,0,31,0,0,0], '\'' => [4,4,8,0,0,0,0],
        '"' => [10,10,20,0,0,0,0], '%' => [17,2,4,8,17,0,0],
        _ => [31,17,21,21,21,17,31],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qx_ui::{
        build_render_frame, layout_document, lower_component, QxRect, QxUiRuntime,
    };
    use crate::ui_dsl::parse_component_source;

    #[test]
    fn raster_renderer_produces_rgba_framebuffer_for_ui() {
        let source = r#"
            component RasterDemo {
                state ready: boolean = false
                text("QORVEXA")
                button("START")
                checkbox("READY", ready)
            }
        "#;
        let document = lower_component(&parse_component_source(source).unwrap());
        let runtime = QxUiRuntime::new(document).unwrap();
        let resolved = runtime.resolved_document().unwrap();
        let layout = layout_document(&resolved, QxRect {
            x: 0.0, y: 0.0, width: 240.0, height: 160.0,
        }).unwrap();
        let frame = build_render_frame(&resolved, &layout).unwrap();
        let mut renderer = QxRasterRenderer::default();
        renderer.submit_frame(&frame).unwrap();
        let image = renderer.image().unwrap();
        assert_eq!((image.width, image.height), (240, 160));
        assert_eq!(image.pixels.len(), 240 * 160 * 4);
        assert_eq!(image.pixel(0, 0), Some(renderer.theme.background));
        assert!(image.pixels.chunks_exact(4).any(|pixel| {
            pixel[0] == renderer.theme.accent.red
                && pixel[1] == renderer.theme.accent.green
                && pixel[2] == renderer.theme.accent.blue
        }));
        assert!(image.pixels.chunks_exact(4).any(|pixel| {
            pixel[0] == renderer.theme.foreground.red
                && pixel[1] == renderer.theme.foreground.green
                && pixel[2] == renderer.theme.foreground.blue
        }));
    }

    #[test]
    fn raster_renderer_rejects_oversized_and_empty_viewports() {
        let mut renderer = QxRasterRenderer::default();
        let frame = QxRenderFrame {
            component_name: "invalid".into(),
            viewport: QxRect { x: 0.0, y: 0.0, width: 0.0, height: 10.0 },
            commands: Vec::new(),
        };
        assert!(renderer.submit_frame(&frame).is_err());
        let too_large = QxRenderFrame {
            viewport: QxRect { x: 0.0, y: 0.0, width: 4097.0, height: 10.0 },
            ..frame
        };
        assert!(renderer.submit_frame(&too_large).is_err());
        assert!(renderer.image().is_none());
    }

    #[test]
    fn raster_renderer_clips_drawing_to_framebuffer() {
        let mut renderer = QxRasterRenderer::default();
        let frame = QxRenderFrame {
            component_name: "clip".into(),
            viewport: QxRect { x: 0.0, y: 0.0, width: 16.0, height: 16.0 },
            commands: Vec::new(),
        };
        renderer.submit_frame(&frame).unwrap();
        let image = renderer.image().unwrap();
        assert_eq!(image.pixel(16, 0), None);
        assert_eq!(image.pixel(0, 16), None);
    }
}
