//! Windows' own drawings (.emf, .wmf: clip art, what Excel and formulas put into a slide), drawn by Windows itself: on white
//! and on black, from which what shows through is known.
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteEnhMetaFile, DeleteObject, GdiFlush, GetEnhMetaFileHeader, ENHMETAHEADER, HENHMETAFILE, PlayEnhMetaFile, SelectObject, SetEnhMetaFileBits,
};
use windows_sys::Win32::System::DataExchange::{METAFILEPICT, SetWinMetaFileBits};

use crate::pictures::Pix;

/// A drawing as large as it is needed; none when the bytes are something else.
pub fn open(b: &[u8], want: (u32, u32)) -> Option<Pix> {
    let mut plain = Vec::new();
    let b = if b.starts_with(&[0x1F, 0x8B]) {
        // (.emz, .wmz: packed)
        std::io::Read::read_to_end(&mut std::io::Read::take(flate2::read::GzDecoder::new(b), 1 << 28), &mut plain).ok()?;
        &plain[..]
    } else {
        b
    };
    let i16_at = |i: usize| b.get(i..i + 2).map(|v| i16::from_le_bytes([v[0], v[1]]));
    let h: HENHMETAFILE = if b.len() > 88 && b.starts_with(&[1, 0, 0, 0]) && &b[40..44] == b" EMF" {
        unsafe { SetEnhMetaFileBits(b.len() as u32, b.as_ptr()) }
    } else if b.starts_with(&[0xD7, 0xCD, 0xC6, 0x9A]) && b.len() > 40 {
        // (a small header with how large it is, then the drawing)
        let (l, t, r, d, inch) = (i16_at(6)? as f32, i16_at(8)? as f32, i16_at(10)? as f32, i16_at(12)? as f32, (i16_at(14)? as f32).max(1.0));
        let mm = |v: f32| (v.abs() / inch * 2540.0) as i32;
        let p = METAFILEPICT { mm: 8, xExt: mm(r - l).max(1), yExt: mm(d - t).max(1), hMF: std::ptr::null_mut() };
        unsafe { SetWinMetaFileBits(b.len() as u32 - 22, b.as_ptr().add(22), std::ptr::null_mut(), &p) }
    } else if (b.starts_with(&[1, 0, 9, 0]) || b.starts_with(&[2, 0, 9, 0])) && b.len() > 40 {
        unsafe { SetWinMetaFileBits(b.len() as u32, b.as_ptr(), std::ptr::null_mut(), std::ptr::null()) }
    } else {
        return None;
    };
    if h.is_null() {
        return None;
    }
    let out = play(h, want);
    unsafe { DeleteEnhMetaFile(h) };
    out
}

fn play(m: HENHMETAFILE, want: (u32, u32)) -> Option<Pix> {
    let mut head: ENHMETAHEADER = unsafe { std::mem::zeroed() };
    if unsafe { GetEnhMetaFileHeader(m, std::mem::size_of::<ENHMETAHEADER>() as u32, &mut head) } == 0 {
        return None;
    }
    // (hundredths of a millimetre, as points of a screen)
    let px = |v: i32| ((v.abs() as f32 / 2540.0 * 96.0).round() as u32).clamp(1, 4096);
    let full = (px(head.rclFrame.right - head.rclFrame.left), px(head.rclFrame.bottom - head.rclFrame.top));
    let (w, h) = if want == (u32::MAX, u32::MAX) { full } else { (want.0.clamp(1, 4096), want.1.clamp(1, 4096)) };
    let on = |back: u8| -> Option<Vec<u8>> {
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            if dc.is_null() {
                return None;
            }
            let mut i: BITMAPINFO = std::mem::zeroed();
            i.bmiHeader = BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w as i32, biHeight: -(h as i32), biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..std::mem::zeroed() };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(dc, &i, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            let mut out = None;
            if !bmp.is_null() && !bits.is_null() {
                let old = SelectObject(dc, bmp);
                let n = w as usize * h as usize * 4;
                std::ptr::write_bytes(bits as *mut u8, back, n);
                PlayEnhMetaFile(dc, m, &RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 });
                GdiFlush();
                out = Some(std::slice::from_raw_parts(bits as *const u8, n).to_vec());
                SelectObject(dc, old);
            }
            DeleteObject(bmp);
            DeleteDC(dc);
            out
        }
    };
    let (white, mut black) = (on(255)?, on(0)?);
    let mut solid = true;
    for (b, w) in black.chunks_exact_mut(4).zip(white.chunks_exact(4)) {
        // (what is the same on both is there; what differs is what was behind it)
        let a = 255 - (0..3).map(|i| w[i].saturating_sub(b[i])).max().unwrap_or(0);
        solid &= a == 255;
        b.swap(0, 2);
        b[3] = a;
        for i in 0..3 {
            b[i] = b[i].min(a);
        }
    }
    Some(Pix { w, h, px: black, solid, full })
}
