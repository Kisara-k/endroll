//! Image encoding: lossy WebP for the stored screenshot and for its thumbnail.

use libwebp_sys as webp;

/// Thumbnails are downscaled by a whole factor to about this width.
const THUMB_TARGET_WIDTH: u32 = 480;
const THUMB_QUALITY: u8 = 60;

/// Encode top-down BGRX pixels (4 bytes per pixel, fourth byte ignored) as lossy WebP.
///
/// Method 2 is the speed setting chosen with `examples/codec_bench.rs`. `sharp` enables
/// libwebp's sharp YUV conversion: crisper coloured text edges despite 4:2:0 chroma, at about
/// three times the encoding time.
pub fn encode_webp(
    bgrx: &[u8],
    width: u32,
    height: u32,
    quality: u8,
    sharp: bool,
) -> Result<Vec<u8>, String> {
    encode_webp_with(bgrx, width, height, quality, 2, sharp)
}

pub fn encode_webp_with(
    bgrx: &[u8],
    width: u32,
    height: u32,
    quality: u8,
    method: i32,
    sharp_yuv: bool,
) -> Result<Vec<u8>, String> {
    let stride = width as usize * 4;
    if width == 0 || height == 0 || bgrx.len() < stride * height as usize {
        return Err("invalid frame dimensions".into());
    }
    if width > 16383 || height > 16383 {
        return Err(format!("{width}x{height} exceeds the WebP size limit"));
    }
    // SAFETY: libwebp structures are initialised by their init functions before use, the pixel
    // buffer outlives the import call (which copies), and picture and writer are freed on
    // every path below.
    unsafe {
        let mut config =
            webp::WebPConfig::new().map_err(|_| "libwebp config version mismatch".to_string())?;
        config.quality = quality as f32;
        config.method = method;
        config.use_sharp_yuv = sharp_yuv as i32;
        if webp::WebPValidateConfig(&config) == 0 {
            return Err("invalid WebP configuration".into());
        }
        let mut picture =
            webp::WebPPicture::new().map_err(|_| "libwebp picture version mismatch".to_string())?;
        picture.width = width as i32;
        picture.height = height as i32;
        // Import as ARGB so libwebp does the (sharp) YUV conversion itself.
        picture.use_argb = 1;
        let mut writer: webp::WebPMemoryWriter = std::mem::zeroed();
        webp::WebPMemoryWriterInit(&mut writer);
        picture.writer = Some(webp::WebPMemoryWrite);
        picture.custom_ptr = (&mut writer as *mut webp::WebPMemoryWriter).cast();

        let ok = webp::WebPPictureImportBGRX(&mut picture, bgrx.as_ptr(), stride as i32) != 0
            && webp::WebPEncode(&config, &mut picture) != 0;
        let result = if ok && !writer.mem.is_null() {
            Ok(std::slice::from_raw_parts(writer.mem, writer.size).to_vec())
        } else {
            Err(format!(
                "WebP encoding failed (code {:?})",
                picture.error_code
            ))
        };
        webp::WebPPictureFree(&mut picture);
        webp::WebPMemoryWriterClear(&mut writer);
        result
    }
}

/// Box-filter downscale by a whole factor. Returns pixels, width and height.
pub fn downscale(bgrx: &[u8], width: u32, height: u32, factor: u32) -> (Vec<u8>, u32, u32) {
    let f = factor.max(1) as usize;
    let (w, h) = (width as usize, height as usize);
    let (ow, oh) = ((w / f).max(1), (h / f).max(1));
    let f = f.min(w).min(h).max(1);
    let mut out = vec![0u8; ow * oh * 4];
    let area = (f * f) as u32;
    let mut sums = vec![[0u32; 3]; ow];
    for oy in 0..oh {
        sums.iter_mut().for_each(|s| *s = [0; 3]);
        for dy in 0..f {
            let row = &bgrx[(oy * f + dy) * w * 4..][..w * 4];
            for (ox, sum) in sums.iter_mut().enumerate() {
                for px in row[ox * f * 4..][..f * 4].as_chunks::<4>().0 {
                    sum[0] += px[0] as u32;
                    sum[1] += px[1] as u32;
                    sum[2] += px[2] as u32;
                }
            }
        }
        let out_row = &mut out[oy * ow * 4..][..ow * 4];
        for (px, sum) in out_row.as_chunks_mut::<4>().0.iter_mut().zip(&sums) {
            px[0] = (sum[0] / area) as u8;
            px[1] = (sum[1] / area) as u8;
            px[2] = (sum[2] / area) as u8;
            px[3] = 255;
        }
    }
    (out, ow as u32, oh as u32)
}

/// Encoded thumbnail of a frame.
pub fn encode_thumbnail(bgrx: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let factor = ((width as f32 / THUMB_TARGET_WIDTH as f32).round() as u32).max(1);
    let (small, w, h) = downscale(bgrx, width, height, factor);
    encode_webp_with(&small, w, h, THUMB_QUALITY, 2, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient(w: u32, h: u32) -> Vec<u8> {
        let mut v = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                v.extend_from_slice(&[(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8, 0]);
            }
        }
        v
    }

    #[test]
    fn encodes_a_valid_webp_with_the_right_dimensions() {
        let data = encode_webp(&gradient(320, 200), 320, 200, 80, true).unwrap();
        assert_eq!(&data[0..4], b"RIFF");
        assert_eq!(&data[8..12], b"WEBP");
        let (mut w, mut h) = (0, 0);
        let ok = unsafe { webp::WebPGetInfo(data.as_ptr(), data.len(), &mut w, &mut h) };
        assert_ne!(ok, 0);
        assert_eq!((w, h), (320, 200));
    }

    #[test]
    fn rejects_impossible_frames() {
        assert!(encode_webp(&[0; 16], 4, 4, 80, false).is_err());
        assert!(encode_webp(&[], 0, 0, 80, false).is_err());
    }

    #[test]
    fn downscale_averages_blocks() {
        // 4x2 image: left 2x2 block is 10, right block is 30 in every channel.
        let mut px = Vec::new();
        for _ in 0..2 {
            for x in 0..4 {
                let v = if x < 2 { 10 } else { 30 };
                px.extend_from_slice(&[v, v, v, 0]);
            }
        }
        let (out, w, h) = downscale(&px, 4, 2, 2);
        assert_eq!((w, h), (2, 1));
        assert_eq!(out, vec![10, 10, 10, 255, 30, 30, 30, 255]);
    }

    #[test]
    fn thumbnail_is_small_and_decodable() {
        let data = encode_thumbnail(&gradient(2560, 1600), 2560, 1600).unwrap();
        let (mut w, mut h) = (0, 0);
        unsafe { webp::WebPGetInfo(data.as_ptr(), data.len(), &mut w, &mut h) };
        assert_eq!((w, h), (512, 320));
        assert!(data.len() < 100_000);
    }
}
