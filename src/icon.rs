// DisplayWizard artwork, rendered at the physical size requested by Windows.

fn rounded(x: f32, y: f32, cx: f32, cy: f32, w: f32, h: f32, r: f32) -> bool {
    let dx = (x - cx).abs() - w + r;
    let dy = (y - cy).abs() - h + r;
    dx.max(0.).hypot(dy.max(0.)) + dx.max(dy).min(0.) <= r
}

fn sparkle(x: f32, y: f32, cx: f32, cy: f32, radius: f32) -> bool {
    let dx = ((x - cx).abs() / radius).sqrt();
    let dy = ((y - cy).abs() / radius).sqrt();
    dx + dy <= 1.
}

fn stand(x: f32, y: f32) -> bool {
    rounded(x, y, 16., 25., 2., 3., 1.) || rounded(x, y, 16., 28.5, 6.8, 1.35, 1.3)
}

fn render(size: u32, sample: impl Fn(f32, f32) -> Option<[u8; 3]>) -> Vec<u8> {
    let mut out = vec![0; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let mut channels = [0u32; 3];
            let mut count = 0u32;
            for sy in 0..4 {
                for sx in 0..4 {
                    let px = (x as f32 + (sx as f32 + 0.5) / 4.) * 32. / size as f32;
                    let py = (y as f32 + (sy as f32 + 0.5) / 4.) * 32. / size as f32;
                    let Some(color) = sample(px, py) else {
                        continue;
                    };
                    for (total, value) in channels.iter_mut().zip(color) {
                        *total += u32::from(value);
                    }
                    count += 1;
                }
            }
            let i = ((y * size + x) * 4) as usize;
            for (output, total) in out[i..i + 3].iter_mut().zip(channels) {
                *output = total.checked_div(count).unwrap_or_default() as u8;
            }
            out[i + 3] = (count * 255 / 16) as u8;
        }
    }
    out
}

pub fn tray_rgba(size: u32, dark_taskbar: bool) -> Vec<u8> {
    let (ink, accent) = if dark_taskbar {
        ([246; 3], [208, 185, 238])
    } else {
        ([27; 3], [108, 79, 151])
    };
    render(size, |x, y| {
        let bezel =
            rounded(x, y, 16., 13.4, 14.4, 10.6, 3.8) && !rounded(x, y, 16., 13.4, 11.8, 8.0, 1.8);
        if sparkle(x, y, 16., 13.4, 7.) {
            Some(accent)
        } else {
            (bezel || stand(x, y)).then_some(ink)
        }
    })
}

pub fn app_rgba(size: u32) -> Vec<u8> {
    render(size, |x, y| {
        if rounded(x, y, 16., 13.4, 14.6, 10.8, 4.8) {
            if sparkle(x, y, 14.3, 14.2, 7.8) {
                Some([247, 241, 255])
            } else if sparkle(x, y, 22.2, 8.8, 4.1) {
                Some([221, 205, 245])
            } else {
                let t = ((x + y - 4.) / 48.).clamp(0., 1.);
                let top = [151., 126., 192.];
                let bottom = [91., 67., 136.];
                let rim = !rounded(x, y, 16., 13.4, 13.6, 9.8, 4.);
                Some(std::array::from_fn(|i| {
                    let base = top[i] + (bottom[i] - top[i]) * t;
                    if rim {
                        (base * 0.75 + 62.) as u8
                    } else {
                        base as u8
                    }
                }))
            }
        } else {
            stand(x, y).then_some([124, 103, 159])
        }
    })
}

/// Pack RGBA images into a Windows `.ico`.
///
/// Every entry is a 32-bit BMP (`BITMAPINFOHEADER`, bottom-up BGRA, plus the zeroed AND mask
/// the format still expects), which every Windows version reads without needing a PNG encoder.
pub fn ico(sizes: &[u32], mut image: impl FnMut(u32) -> Vec<u8>) -> Vec<u8> {
    let images: Vec<(u32, Vec<u8>)> = sizes
        .iter()
        .map(|&s| (s, bmp_entry(s, &image(s))))
        .collect();

    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes()); // reserved
    out.extend_from_slice(&1u16.to_le_bytes()); // 1 = icon
    out.extend_from_slice(&(images.len() as u16).to_le_bytes());

    let mut offset = 6 + 16 * images.len() as u32;
    for (size, data) in &images {
        // 256 is stored as 0 in the directory entry.
        let dim = if *size >= 256 { 0u8 } else { *size as u8 };
        out.push(dim); // width
        out.push(dim); // height
        out.push(0); // palette size
        out.push(0); // reserved
        out.extend_from_slice(&1u16.to_le_bytes()); // colour planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for (_, data) in &images {
        out.extend_from_slice(data);
    }
    out
}

fn bmp_entry(size: u32, rgba: &[u8]) -> Vec<u8> {
    let mask_row = size.div_ceil(32) * 4;
    let mask_len = mask_row * size;

    let mut out = Vec::with_capacity(40 + (size * size * 4 + mask_len) as usize);
    out.extend_from_slice(&40u32.to_le_bytes()); // biSize
    out.extend_from_slice(&(size as i32).to_le_bytes()); // biWidth
    out.extend_from_slice(&(size as i32 * 2).to_le_bytes()); // biHeight: colour + mask
    out.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    out.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    out.extend_from_slice(&(size * size * 4).to_le_bytes()); // biSizeImage
    out.extend_from_slice(&0i32.to_le_bytes()); // biXPelsPerMeter
    out.extend_from_slice(&0i32.to_le_bytes()); // biYPelsPerMeter
    out.extend_from_slice(&0u32.to_le_bytes()); // biClrUsed
    out.extend_from_slice(&0u32.to_le_bytes()); // biClrImportant

    // BMP rows run bottom-up and store BGRA.
    for y in (0..size).rev() {
        for x in 0..size {
            let i = ((y * size + x) * 4) as usize;
            out.extend_from_slice(&[rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
        }
    }
    out.resize(out.len() + mask_len as usize, 0);
    out
}
