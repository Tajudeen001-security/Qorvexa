use crate::qx_ui::{
    QxRenderBackend, QxRenderCommand, QxRenderFrame, QxRenderPrimitive, QxRect,
};
use std::collections::HashMap;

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
    /// Decode a bounded Netpbm P3 (ASCII) or P6 (binary) RGB image.
    /// Dimensions are limited to 4096x4096 and samples to 8 bits.
    pub fn from_ppm(bytes: &[u8]) -> Result<Self, String> {
        let mut cursor = 0usize;
        let magic = ppm_token(bytes, &mut cursor)?;
        if magic != b"P3" && magic != b"P6" {
            return Err("unsupported image format; expected PPM P3 or P6".into());
        }
        let width = ppm_number(bytes, &mut cursor, "width")?;
        let height = ppm_number(bytes, &mut cursor, "height")?;
        let max_value = ppm_number(bytes, &mut cursor, "maximum sample")?;
        if width == 0 || height == 0 || width > 4096 || height > 4096 {
            return Err("PPM dimensions must be between 1 and 4096 pixels".into());
        }
        if max_value == 0 || max_value > 255 {
            return Err("PPM maximum sample must be between 1 and 255".into());
        }
        let width_usize = usize::try_from(width)
            .map_err(|_| "PPM width does not fit this platform".to_string())?;
        let height_usize = usize::try_from(height)
            .map_err(|_| "PPM height does not fit this platform".to_string())?;
        let pixel_count = width_usize.checked_mul(height_usize)
            .ok_or_else(|| "PPM pixel count overflow".to_string())?;
        let rgb_len = pixel_count.checked_mul(3)
            .ok_or_else(|| "PPM RGB buffer size overflow".to_string())?;
        let rgba_len = pixel_count.checked_mul(4)
            .ok_or_else(|| "PPM RGBA buffer size overflow".to_string())?;
        let mut pixels = Vec::with_capacity(rgba_len);
        if magic == b"P3" {
            for index in 0..rgb_len {
                let sample = ppm_number(bytes, &mut cursor, "color sample")?;
                if sample > max_value {
                    return Err("PPM color sample exceeds declared maximum".into());
                }
                pixels.push(((sample * 255 + max_value / 2) / max_value) as u8);
                if index % 3 == 2 {
                    pixels.push(255);
                }
            }
            ppm_skip_space_and_comments(bytes, &mut cursor);
            if cursor != bytes.len() {
                return Err("PPM P3 contains trailing data after its declared samples".into());
            }
        } else {
            if cursor >= bytes.len() || !bytes[cursor].is_ascii_whitespace() {
                return Err("PPM P6 header must end with whitespace".into());
            }
            if bytes[cursor] == b'\r' && bytes.get(cursor + 1) == Some(&b'\n') {
                cursor += 2;
            } else {
                cursor += 1;
            }
            let data = bytes.get(cursor..).ok_or_else(|| "invalid PPM pixel data".to_string())?;
            if data.len() != rgb_len {
                return Err("PPM P6 pixel data length does not match its dimensions".into());
            }
            if data.iter().any(|sample| *sample as u32 > max_value) {
                return Err("PPM color sample exceeds declared maximum".into());
            }
            for (index, sample) in data.iter().enumerate() {
                pixels.push(((*sample as u16 * 255 + max_value as u16 / 2) / max_value as u16) as u8);
                if index % 3 == 2 {
                    pixels.push(255);
                }
            }
        }
        Ok(Self { width, height, pixels })
    }

    /// Encode the framebuffer as a binary PPM P6 image (alpha is discarded).
    pub fn to_ppm(&self) -> Result<Vec<u8>, String> {
        validate_raster_image(self)?;
        let rgb_len = (self.width as usize).checked_mul(self.height as usize)
            .and_then(|count| count.checked_mul(3))
            .ok_or_else(|| "PPM output size overflow".to_string())?;
        let mut output = format!("P6\n{} {}\n255\n", self.width, self.height).into_bytes();
        output.reserve(rgb_len);
        for rgba in self.pixels.chunks_exact(4) {
            output.extend_from_slice(&rgba[..3]);
        }
        Ok(output)
    }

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
    assets: HashMap<String, QxRasterImage>,
}

impl Default for QxRasterRenderer {
    fn default() -> Self { Self::new(QxRasterTheme::default()) }
}

impl QxRasterRenderer {
    pub fn new(theme: QxRasterTheme) -> Self {
        Self { theme, image: None, assets: HashMap::new() }
    }

    /// Register an image asset under the exact source string used by an Image widget.
    pub fn register_image(&mut self, source: impl Into<String>, image: QxRasterImage) -> Result<(), String> {
        validate_raster_image(&image)?;
        self.assets.insert(source.into(), image);
        Ok(())
    }

    /// Decode and register a PPM P3/P6 image for Image widgets.
    pub fn register_image_ppm(&mut self, source: impl Into<String>, bytes: &[u8]) -> Result<(), String> {
        self.register_image(source, QxRasterImage::from_ppm(bytes)?)
    }

    pub fn remove_image(&mut self, source: &str) -> bool {
        self.assets.remove(source).is_some()
    }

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
                if frame.focused_path.as_ref() == Some(&command.path) {
                    if let QxRenderPrimitive::TextInput { value, label, placeholder } = &command.primitive {
                        self.draw_focused_text_input(
                            &mut image, command.bounds, value, label, placeholder.as_deref(),
                            frame.selection.as_ref(), frame.cursor_byte, frame.text_scroll_lines,
                        );
                    } else {
                        self.draw_command(&mut image, command);
                    }
                } else {
                    self.draw_command(&mut image, command);
                }
            }
        }
        Ok(image)
    }

    fn draw_focused_text_input(
        &self, image: &mut QxRasterImage, rect: QxRect, value: &str,
        label: &str, placeholder: Option<&str>,
        selection: Option<&std::ops::Range<usize>>, cursor: Option<usize>,
        scroll_lines: usize,
    ) {
        fill_rect(image, rect, self.theme.surface);
        stroke_rect(image, rect, self.theme.accent);
        let content = inset(rect, 6.0, 4.0);
        let scroll_pixels = (scroll_lines as f32 * 9.0).min(1_000_000.0);
        if !value.is_empty() {
            draw_text_selection_viewport(image, content, value, selection, self.theme.accent, scroll_pixels);
        }
        let displayed = if value.is_empty() { placeholder.unwrap_or(label) } else { value };
        draw_text_viewport(
            image, content, displayed,
            if value.is_empty() { self.theme.muted } else { self.theme.foreground },
            scroll_pixels,
        );
        if !value.is_empty() {
            if let Some(cursor) = cursor {
                draw_text_cursor_viewport(image, content, value, cursor, self.theme.foreground, scroll_pixels);
            }
        } else if cursor == Some(0) {
            fill_rect_clipped(image, QxRect {
                x: content.x, y: content.y, width: 1.0, height: 9.0,
            }, self.theme.foreground, content);
        }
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
            QxRenderPrimitive::Image { source, alt } => {
                if let Some(asset) = self.assets.get(source) {
                    draw_image_scaled(image, rect, asset);
                } else {
                    fill_rect(image, rect, self.theme.surface);
                    stroke_rect(image, rect, self.theme.border);
                    if !alt.is_empty() { draw_text(image, inset(rect, 4.0, 4.0), alt, self.theme.muted); }
                }
            }
            QxRenderPrimitive::TextInput { value, label, placeholder } => {
                fill_rect(image, rect, self.theme.surface);
                let focused = false;
                stroke_rect(image, rect, if focused { self.theme.accent } else { self.theme.border });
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
            QxRenderPrimitive::Badge { label } => {
                fill_rect(image, rect, self.theme.surface);
                stroke_rect(image, rect, self.theme.accent);
                draw_text(image, inset(rect, 4.0, 3.0), label, self.theme.accent);
            }
            QxRenderPrimitive::Avatar { source, label } => {
                if let Some(source) = source {
                    if let Some(asset) = self.assets.get(source) {
                        draw_image_scaled(image, rect, asset);
                    } else {
                        fill_rect(image, rect, self.theme.surface);
                        stroke_rect(image, rect, self.theme.border);
                        draw_text(image, inset(rect, 3.0, 3.0), label, self.theme.muted);
                    }
                } else {
                    fill_rect(image, rect, self.theme.accent);
                    draw_text(image, inset(rect, 3.0, 3.0), label, self.theme.foreground);
                }
            }
            QxRenderPrimitive::Divider => {
                fill_rect(image, QxRect { x: rect.x, y: rect.y + (rect.height / 2.0), width: rect.width, height: 1.0 }, self.theme.border);
            }
            QxRenderPrimitive::Link { label, .. } => {
                draw_text(image, rect, label, self.theme.accent);
                fill_rect(image, QxRect { x: rect.x, y: rect.y + 9.0, width: (label.chars().count() as f32 * 6.0).min(rect.width), height: 1.0 }, self.theme.accent);
            }
            QxRenderPrimitive::Progress { value } => {
                fill_rect(image, rect, self.theme.surface);
                stroke_rect(image, rect, self.theme.border);
                fill_rect(image, QxRect { x: rect.x, y: rect.y, width: rect.width * (*value as f32 / 100.0), height: rect.height }, self.theme.accent);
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

fn validate_raster_image(image: &QxRasterImage) -> Result<(), String> {
    if image.width == 0 || image.height == 0 || image.width > 4096 || image.height > 4096 {
        return Err("registered image dimensions must be between 1 and 4096 pixels".into());
    }
    let expected = (image.width as usize).checked_mul(image.height as usize)
        .and_then(|count| count.checked_mul(4))
        .ok_or_else(|| "registered image size overflow".to_string())?;
    if image.pixels.len() != expected {
        return Err("registered RGBA image buffer has an invalid length".into());
    }
    Ok(())
}

fn ppm_skip_space_and_comments(bytes: &[u8], cursor: &mut usize) {
    loop {
        while *cursor < bytes.len() && bytes[*cursor].is_ascii_whitespace() {
            *cursor += 1;
        }
        if bytes.get(*cursor) != Some(&b'#') { break; }
        while *cursor < bytes.len() && bytes[*cursor] != b'\n' {
            *cursor += 1;
        }
    }
}

fn ppm_token<'a>(bytes: &'a [u8], cursor: &mut usize) -> Result<&'a [u8], String> {
    ppm_skip_space_and_comments(bytes, cursor);
    let start = *cursor;
    while *cursor < bytes.len()
        && !bytes[*cursor].is_ascii_whitespace()
        && bytes[*cursor] != b'#'
    {
        *cursor += 1;
    }
    if start == *cursor {
        return Err("unexpected end of PPM header or pixel data".into());
    }
    Ok(&bytes[start..*cursor])
}

fn ppm_number(bytes: &[u8], cursor: &mut usize, field: &str) -> Result<u32, String> {
    let token = ppm_token(bytes, cursor)?;
    let text = std::str::from_utf8(token)
        .map_err(|_| format!("PPM {field} is not ASCII"))?;
    text.parse::<u32>().map_err(|_| format!("PPM {field} is not a valid unsigned integer"))
}

fn draw_image_scaled(target: &mut QxRasterImage, rect: QxRect, source: &QxRasterImage) {
    let Some((left, top, right, bottom)) = clipped_bounds(target, rect) else { return; };
    for y in top..bottom {
        let relative_y = ((y as f32 - rect.y) / rect.height).clamp(0.0, 0.999_999);
        let source_y = (relative_y * source.height as f32) as u32;
        for x in left..right {
            let relative_x = ((x as f32 - rect.x) / rect.width).clamp(0.0, 0.999_999);
            let source_x = (relative_x * source.width as f32) as u32;
            let source_offset = ((source_y as usize * source.width as usize) + source_x as usize) * 4;
            let target_offset = ((y as usize * target.width as usize) + x as usize) * 4;
            target.pixels[target_offset..target_offset + 4]
                .copy_from_slice(&source.pixels[source_offset..source_offset + 4]);
        }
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

fn text_cursor_position(rect: QxRect, text: &str, cursor: usize) -> Option<(i32, i32)> {
    if cursor > text.len() || !text.is_char_boundary(cursor) { return None; }
    let content = inset(rect, 6.0, 4.0);
    let mut x = content.x.floor() as i32;
    let mut y = content.y.floor() as i32;
    let start_x = x;
    let max_x = (content.x + content.width).floor() as i32;
    let max_y = (content.y + content.height).floor() as i32;
    for (byte, character) in text.char_indices() {
        if byte == cursor { return Some((x, y)); }
        if character == '\n' {
            x = start_x;
            y += 9;
            continue;
        }
        if x + 5 > max_x {
            x = start_x;
            y += 9;
        }
        if y + 7 > max_y { return None; }
        x += 6;
    }
    (cursor == text.len()).then_some((x, y))
}

fn draw_text_selection(
    image: &mut QxRasterImage, rect: QxRect, text: &str,
    selection: Option<&std::ops::Range<usize>>, color: QxColor,
) {
    let Some(range) = selection else { return; };
    if range.start >= range.end || range.end > text.len()
        || !text.is_char_boundary(range.start) || !text.is_char_boundary(range.end)
    { return; }
    let content = inset(rect, 6.0, 4.0);
    let mut x = content.x.floor() as i32;
    let mut y = content.y.floor() as i32;
    let start_x = x;
    let max_x = (content.x + content.width).floor() as i32;
    let max_y = (content.y + content.height).floor() as i32;
    for (byte, character) in text.char_indices() {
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
        let end = byte + character.len_utf8();
        if byte < range.end && end > range.start {
            fill_rect(image, QxRect {
                x: x as f32, y: (y - 1) as f32, width: 6.0, height: 9.0,
            }, QxColor { alpha: 150, ..color });
        }
        x += 6;
    }
}

fn draw_text_cursor(image: &mut QxRasterImage, rect: QxRect, text: &str, cursor: usize, color: QxColor) {
    if let Some((x, y)) = text_cursor_position(rect, text, cursor) {
        fill_rect(image, QxRect {
            x: x as f32, y: (y - 1) as f32, width: 1.0, height: 9.0,
        }, color);
    }
}

fn fill_rect_clipped(image: &mut QxRasterImage, rect: QxRect, color: QxColor, clip: QxRect) {
    let x0 = rect.x.max(clip.x).ceil().max(0.0) as i32;
    let y0 = rect.y.max(clip.y).ceil().max(0.0) as i32;
    let x1 = (rect.x + rect.width).min(clip.x + clip.width).floor().min(image.width as f32) as i32;
    let y1 = (rect.y + rect.height).min(clip.y + clip.height).floor().min(image.height as f32) as i32;
    for y in y0..y1 {
        for x in x0..x1 {
            let offset = ((y as usize * image.width as usize) + x as usize) * 4;
            image.pixels[offset] = color.red;
            image.pixels[offset + 1] = color.green;
            image.pixels[offset + 2] = color.blue;
            image.pixels[offset + 3] = color.alpha;
        }
    }
}

fn draw_text_viewport(image: &mut QxRasterImage, clip: QxRect, text: &str, color: QxColor, scroll_pixels: f32) {
    let mut x = clip.x.floor() as i32;
    let mut y = (clip.y - scroll_pixels).floor() as i32;
    let start_x = x;
    let max_x = (clip.x + clip.width).floor() as i32;
    for character in text.chars() {
        if character == '\n' { x = start_x; y += 9; continue; }
        if x + 5 > max_x { x = start_x; y += 9; }
        let rows = glyph(character);
        for (row, bits) in rows.iter().enumerate() {
            for column in 0..5 {
                if bits & (1 << (4 - column)) != 0 {
                    fill_rect_clipped(image, QxRect {
                        x: (x + column) as f32, y: (y + row as i32) as f32,
                        width: 1.0, height: 1.0,
                    }, color, clip);
                }
            }
        }
        x += 6;
    }
}

fn draw_text_selection_viewport(
    image: &mut QxRasterImage, clip: QxRect, text: &str,
    selection: Option<&std::ops::Range<usize>>, color: QxColor, scroll_pixels: f32,
) {
    let Some(range) = selection else { return; };
    if range.start >= range.end || range.end > text.len()
        || !text.is_char_boundary(range.start) || !text.is_char_boundary(range.end) { return; }
    let mut x = clip.x.floor() as i32;
    let mut y = (clip.y - scroll_pixels).floor() as i32;
    let start_x = x;
    let max_x = (clip.x + clip.width).floor() as i32;
    for (byte, character) in text.char_indices() {
        if character == '\n' { x = start_x; y += 9; continue; }
        if x + 5 > max_x { x = start_x; y += 9; }
        let end = byte + character.len_utf8();
        if byte < range.end && end > range.start {
            fill_rect_clipped(image, QxRect {
                x: x as f32, y: (y - 1) as f32, width: 6.0, height: 9.0,
            }, QxColor { alpha: 150, ..color }, clip);
        }
        x += 6;
    }
}

fn draw_text_cursor_viewport(
    image: &mut QxRasterImage, clip: QxRect, text: &str, cursor: usize,
    color: QxColor, scroll_pixels: f32,
) {
    if cursor > text.len() || !text.is_char_boundary(cursor) { return; }
    let mut x = clip.x.floor() as i32;
    let mut y = (clip.y - scroll_pixels).floor() as i32;
    let start_x = x;
    let max_x = (clip.x + clip.width).floor() as i32;
    for (byte, character) in text.char_indices() {
        if byte == cursor {
            fill_rect_clipped(image, QxRect {
                x: x as f32, y: (y - 1) as f32, width: 1.0, height: 9.0,
            }, color, clip);
            return;
        }
        if character == '\n' { x = start_x; y += 9; continue; }
        if x + 5 > max_x { x = start_x; y += 9; }
        x += 6;
    }
    if cursor == text.len() {
        fill_rect_clipped(image, QxRect {
            x: x as f32, y: (y - 1) as f32, width: 1.0, height: 9.0,
        }, color, clip);
    }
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
    fn ppm_export_round_trips_rendered_rgba_pixels() {
        let image = QxRasterImage {
            width: 2,
            height: 1,
            pixels: vec![255, 0, 0, 255, 0, 255, 0, 128],
        };
        let encoded = image.to_ppm().unwrap();
        assert!(encoded.starts_with(b"P6\n2 1\n255\n"));
        let decoded = QxRasterImage::from_ppm(&encoded).unwrap();
        assert_eq!(decoded.pixel(0, 0), Some(QxColor::rgb(255, 0, 0)));
        assert_eq!(decoded.pixel(1, 0), Some(QxColor::rgb(0, 255, 0)));
    }

    #[test]
    fn ppm_decoder_reads_ascii_and_binary_images() {
        let ascii = b"P3\n# small red and green image\n2 1\n255\n255 0 0 0 255 0\n";
        let decoded = QxRasterImage::from_ppm(ascii).unwrap();
        assert_eq!((decoded.width, decoded.height), (2, 1));
        assert_eq!(decoded.pixel(0, 0), Some(QxColor::rgb(255, 0, 0)));
        assert_eq!(decoded.pixel(1, 0), Some(QxColor::rgb(0, 255, 0)));

        let binary = b"P6\n1 1\n255\n".iter().copied().chain([0, 0, 255]).collect::<Vec<_>>();
        let decoded = QxRasterImage::from_ppm(&binary).unwrap();
        assert_eq!(decoded.pixel(0, 0), Some(QxColor::rgb(0, 0, 255)));
    }

    #[test]
    fn ppm_decoder_rejects_invalid_dimensions_and_samples() {
        assert!(QxRasterImage::from_ppm(b"P3 0 1 255 0 0 0").is_err());
        assert!(QxRasterImage::from_ppm(b"P3 1 1 255 256 0 0").is_err());
        assert!(QxRasterImage::from_ppm(b"P6 1 1 255").is_err());
    }

    #[test]
    fn ppm_decoder_rejects_trailing_ascii_data_and_out_of_range_binary_samples() {
        assert!(QxRasterImage::from_ppm(b"P3 1 1 255 255 0 0 unexpected").is_err());
        assert!(QxRasterImage::from_ppm(b"P3 1 1 255 255 0 0 # valid trailing comment\n").is_ok());
        let mut binary = b"P6 1 1 10\n".to_vec();
        binary.extend_from_slice(&[11, 0, 0]);
        assert!(QxRasterImage::from_ppm(&binary).is_err());
    }

    #[test]
    fn registered_ppm_assets_are_scaled_into_image_widgets() {
        let mut renderer = QxRasterRenderer::default();
        renderer.register_image_ppm("logo", b"P3 1 1 255 255 0 0").unwrap();
        let frame = QxRenderFrame {
            component_name: "image".into(),
            viewport: QxRect { x: 0.0, y: 0.0, width: 8.0, height: 8.0 },
            focused_path: None,
            cursor_byte: None,
            selection: None,
            text_scroll_lines: 0,
            accessibility_nodes: Vec::new(),
            commands: vec![QxRenderCommand {
                path: vec![0],
                bounds: QxRect { x: 1.0, y: 1.0, width: 4.0, height: 4.0 },
                primitive: QxRenderPrimitive::Image { source: "logo".into(), alt: "logo".into() },
                accessibility: crate::qx_ui::QxAccessibility {
                    role: crate::qx_ui::AccessibilityRole::Image,
                    label: Some("logo".into()),
                    focusable: false,
                    ..crate::qx_ui::QxAccessibility::default()
                },
            }],
        };
        renderer.submit_frame(&frame).unwrap();
        let output = renderer.image().unwrap();
        assert_eq!(output.pixel(2, 2), Some(QxColor::rgb(255, 0, 0)));
        assert_eq!(output.pixel(0, 0), Some(renderer.theme.background));
        assert!(renderer.remove_image("logo"));
        assert!(!renderer.remove_image("logo"));
    }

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
            accessibility_nodes: Vec::new(),
            focused_path: None,
            cursor_byte: None,
            selection: None,
            text_scroll_lines: 0,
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
    fn raster_renderer_draws_focused_text_cursor_and_selection() {
        let mut renderer = QxRasterRenderer::default();
        let bounds = QxRect { x: 2.0, y: 2.0, width: 80.0, height: 24.0 };
        let frame = QxRenderFrame {
            component_name: "editing".into(),
            viewport: QxRect { x: 0.0, y: 0.0, width: 100.0, height: 40.0 },
            focused_path: Some(vec![0]),
            cursor_byte: Some(2),
            selection: Some(1..3),
            text_scroll_lines: 0,
            accessibility_nodes: Vec::new(),
            commands: vec![QxRenderCommand {
                path: vec![0],
                bounds,
                primitive: QxRenderPrimitive::TextInput {
                    value: "abcd".into(), label: "Value".into(), placeholder: None,
                },
                accessibility: crate::qx_ui::QxAccessibility {
                    role: crate::qx_ui::AccessibilityRole::TextInput,
                    label: Some("Value".into()),
                    focusable: true,
                    ..crate::qx_ui::QxAccessibility::default()
                },
            }],
        };
        renderer.submit_frame(&frame).unwrap();
        let image = renderer.image().unwrap();
        assert_eq!(image.pixel(19, 8), Some(QxColor { alpha: 150, ..renderer.theme.accent }));
        assert_eq!(image.pixel(20, 8), Some(renderer.theme.foreground));
    }

    #[test]
    fn raster_scrolled_text_clips_and_keeps_selection_and_caret_aligned() {
        let mut image = QxRasterImage {
            width: 48, height: 20, pixels: vec![0; 48 * 20 * 4],
        };
        let clip = QxRect { x: 2.0, y: 2.0, width: 30.0, height: 9.0 };
        let foreground = QxColor::rgb(255, 255, 255);
        let accent = QxColor::rgb(20, 80, 200);
        draw_text_viewport(&mut image, clip, "A\\nB", foreground, 9.0);
        draw_text_selection_viewport(&mut image, clip, "A\\nB", Some(&(2..3)), accent, 9.0);
        draw_text_cursor_viewport(&mut image, clip, "A\\nB", 3, foreground, 9.0);
        assert_eq!(image.pixel(6, 2), Some(QxColor { alpha: 150, ..accent }));
        assert_eq!(image.pixel(2, 1), Some(QxColor { red: 0, green: 0, blue: 0, alpha: 0 }));
        assert_eq!(image.pixel(8, 2), Some(foreground));
    }

    #[test]
    fn raster_text_cursor_and_selection_follow_explicit_newlines() {
        let mut image = QxRasterImage {
            width: 80, height: 40, pixels: vec![0; 80 * 40 * 4],
        };
        let rect = QxRect { x: 0.0, y: 0.0, width: 40.0, height: 30.0 };
        let accent = QxColor::rgb(20, 80, 200);
        draw_text_selection(&mut image, rect, "ab\ncd", Some(&(3..5)), accent);
        draw_text_cursor(&mut image, rect, "ab\ncd", 4, QxColor::rgb(255, 255, 255));
        assert_eq!(image.pixel(8, 12), Some(QxColor { alpha: 150, ..accent }));
        assert_eq!(image.pixel(12, 12), Some(QxColor::rgb(255, 255, 255)));
        assert_eq!(text_cursor_position(rect, "ab\ncd", 3), Some((6, 13)));
    }

    #[test]
    fn raster_renderer_clips_drawing_to_framebuffer() {
        let mut renderer = QxRasterRenderer::default();
        let frame = QxRenderFrame {
            component_name: "clip".into(),
            viewport: QxRect { x: 0.0, y: 0.0, width: 16.0, height: 16.0 },
            commands: Vec::new(),
            accessibility_nodes: Vec::new(),
            focused_path: None,
            cursor_byte: None,
            selection: None,
            text_scroll_lines: 0,
        };
        renderer.submit_frame(&frame).unwrap();
        let image = renderer.image().unwrap();
        assert_eq!(image.pixel(16, 0), None);
        assert_eq!(image.pixel(0, 16), None);
    }
}
