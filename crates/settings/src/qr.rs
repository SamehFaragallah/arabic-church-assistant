//! QR codes for links (qr.js `QR.svg(url, { border: 2 })`), as a picture of black squares on white.
use iced::widget::image;

/// The code of `text` with a quiet border of `border` squares, each square `scale` pixels; None if it cannot be made.
pub fn picture(text: &str, border: usize, scale: usize) -> Option<image::Handle> {
    let code = qrcode::QrCode::new(text.as_bytes()).ok()?;
    let n = code.width();
    let colors = code.to_colors();
    let side = (n + 2 * border) * scale;
    let mut px = vec![255u8; side * side * 4];
    for y in 0..n {
        for x in 0..n {
            if colors.get(y * n + x) == Some(&qrcode::Color::Dark) {
                for dy in 0..scale {
                    for dx in 0..scale {
                        let i = (((y + border) * scale + dy) * side + (x + border) * scale + dx) * 4;
                        px[i..i + 3].copy_from_slice(&[0, 0, 0]);
                    }
                }
            }
        }
    }
    Some(image::Handle::from_rgba(side as u32, side as u32, px))
}

/// The squares themselves (true = dark), for tests: width and the squares row by row.
pub fn squares(text: &str) -> Option<(usize, Vec<bool>)> {
    let code = qrcode::QrCode::new(text.as_bytes()).ok()?;
    Some((code.width(), code.to_colors().into_iter().map(|c| c == qrcode::Color::Dark).collect()))
}
