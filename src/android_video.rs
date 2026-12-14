//! Background video on Android, where FFmpeg cannot run: the phone's own
//! decoder. MediaExtractor reads the file, MediaCodec decodes it into an
//! ImageReader, and each frame (YUV 4:2:0) is turned into RGBA here at the
//! video's own shape (longest side at most `max_side`; the frame crops it,
//! where the user chose), at the video's own pace, looping forever. A blur is
//! a small frame scaled back up, like the desktop path.

use std::ffi::{CStr, CString};
use std::os::fd::AsRawFd;
use std::path::Path;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use ndk_sys as sys;

/// Frames delivered at most this often (30 fps), like the desktop path.
const FRAME_INTERVAL_US: i64 = 33_000;

struct Extractor(*mut sys::AMediaExtractor);
impl Drop for Extractor {
    fn drop(&mut self) {
        unsafe { sys::AMediaExtractor_delete(self.0) };
    }
}

struct Format(*mut sys::AMediaFormat);
impl Drop for Format {
    fn drop(&mut self) {
        unsafe { sys::AMediaFormat_delete(self.0) };
    }
}

struct Reader(*mut sys::AImageReader);
impl Drop for Reader {
    fn drop(&mut self) {
        unsafe { sys::AImageReader_delete(self.0) };
    }
}

struct Codec(*mut sys::AMediaCodec);
impl Drop for Codec {
    fn drop(&mut self) {
        unsafe {
            sys::AMediaCodec_stop(self.0);
            sys::AMediaCodec_delete(self.0);
        }
    }
}

struct Image(*mut sys::AImage);
impl Drop for Image {
    fn drop(&mut self) {
        unsafe { sys::AImage_delete(self.0) };
    }
}

fn ok(status: sys::media_status_t, what: &str) -> Result<(), String> {
    if status == sys::media_status_t::AMEDIA_OK {
        Ok(())
    } else {
        Err(format!("{what} failed ({})", status.0))
    }
}

/// Writes what the decoder is doing, for the Settings screen.
fn report(status: &Mutex<String>, text: String) {
    if let Ok(mut current) = status.lock() {
        *current = text;
    }
}

/// Decodes `path` in a loop until `stop`, sending RGBA frames (width,
/// height, bytes) no larger than `max_side`. Returns why it could not play,
/// if it could not.
pub fn decode_loop(
    path: &Path,
    max_side: usize,
    blur: f32,
    frames: SyncSender<(usize, usize, Vec<u8>)>,
    stop: &AtomicBool,
    status: &Mutex<String>,
) -> Result<(), String> {
    let file = std::fs::File::open(path).map_err(|err| format!("cannot open the video: {err}"))?;
    let length = file.metadata().map(|meta| meta.len()).unwrap_or(0) as i64;

    // SAFETY: every pointer below comes from the NDK and is only used while
    // its owner (the wrappers above) is alive; the wrappers free them in the
    // right order (codec before the reader it draws into).
    unsafe {
        let extractor = Extractor(sys::AMediaExtractor_new());
        if extractor.0.is_null() {
            return Err("the media extractor is unavailable".to_string());
        }
        ok(
            sys::AMediaExtractor_setDataSourceFd(extractor.0, file.as_raw_fd(), 0, length),
            "reading the video",
        )?;

        // The first video track.
        let mut video = None;
        for index in 0..sys::AMediaExtractor_getTrackCount(extractor.0) {
            let format = Format(sys::AMediaExtractor_getTrackFormat(extractor.0, index));
            let mut mime: *const std::os::raw::c_char = ptr::null();
            if sys::AMediaFormat_getString(format.0, sys::AMEDIAFORMAT_KEY_MIME, &mut mime) && !mime.is_null() {
                let mime = CStr::from_ptr(mime).to_string_lossy().into_owned();
                if mime.starts_with("video/") {
                    video = Some((index, format, mime));
                    break;
                }
            }
        }
        let Some((track, format, mime)) = video else {
            return Err("the file has no video track".to_string());
        };
        ok(sys::AMediaExtractor_selectTrack(extractor.0, track), "selecting the video track")?;

        let (mut source_w, mut source_h) = (0i32, 0i32);
        sys::AMediaFormat_getInt32(format.0, sys::AMEDIAFORMAT_KEY_WIDTH, &mut source_w);
        sys::AMediaFormat_getInt32(format.0, sys::AMEDIAFORMAT_KEY_HEIGHT, &mut source_h);
        if source_w <= 0 || source_h <= 0 {
            return Err("the video has no size".to_string());
        }

        // The frames must be readable by the CPU (they are converted here);
        // four buffers so the decoder never waits on the one being read.
        let mut reader_ptr = ptr::null_mut();
        ok(
            sys::AImageReader_newWithUsage(
                source_w,
                source_h,
                sys::AIMAGE_FORMATS::AIMAGE_FORMAT_YUV_420_888.0 as i32,
                sys::AHardwareBuffer_UsageFlags::AHARDWAREBUFFER_USAGE_CPU_READ_OFTEN.0 as u64,
                4,
                &mut reader_ptr,
            ),
            "creating the frame reader",
        )?;
        let reader = Reader(reader_ptr);
        let mut window = ptr::null_mut();
        ok(sys::AImageReader_getWindow(reader.0, &mut window), "getting the frame surface")?;

        let mime_c = CString::new(mime.clone()).map_err(|_| "bad codec name".to_string())?;
        let codec = Codec(sys::AMediaCodec_createDecoderByType(mime_c.as_ptr()));
        if codec.0.is_null() {
            return Err(format!("this phone has no decoder for {mime}"));
        }
        ok(
            sys::AMediaCodec_configure(codec.0, format.0, window, ptr::null_mut(), 0),
            "setting up the decoder",
        )?;
        ok(sys::AMediaCodec_start(codec.0), "starting the decoder")?;
        report(status, format!("Decoding {mime} {source_w}×{source_h}…"));
        let mut delivered = 0u64;
        let mut released = 0u64;
        let mut announced = Instant::now();

        // Output timing: real time follows the frames' own timestamps.
        let started = Instant::now();
        let mut first_pts: Option<i64> = None;
        let mut last_sent_pts = i64::MIN;
        // Timestamps keep rising across loops (the decoder dislikes jumps back).
        let mut loop_offset = 0i64;
        let mut last_sample = 0i64;
        let mut input_done = false;
        let mut scratch = Vec::new();

        while !stop.load(Ordering::Acquire) {
            // Feed the decoder.
            if !input_done {
                let index = sys::AMediaCodec_dequeueInputBuffer(codec.0, 2_000);
                if index >= 0 {
                    let mut capacity = 0usize;
                    let buffer = sys::AMediaCodec_getInputBuffer(codec.0, index as usize, &mut capacity);
                    let mut size = sys::AMediaExtractor_readSampleData(extractor.0, buffer, capacity);
                    if size < 0 {
                        // End of the file: start over, later in time.
                        loop_offset += last_sample + FRAME_INTERVAL_US;
                        sys::AMediaExtractor_seekTo(
                            extractor.0,
                            0,
                            sys::SeekMode::AMEDIAEXTRACTOR_SEEK_PREVIOUS_SYNC,
                        );
                        size = sys::AMediaExtractor_readSampleData(extractor.0, buffer, capacity);
                    }
                    if size < 0 {
                        sys::AMediaCodec_queueInputBuffer(
                            codec.0,
                            index as usize,
                            0,
                            0,
                            0,
                            sys::AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM as u32,
                        );
                        input_done = true;
                    } else {
                        let sample = sys::AMediaExtractor_getSampleTime(extractor.0).max(0);
                        last_sample = sample;
                        sys::AMediaCodec_queueInputBuffer(
                            codec.0,
                            index as usize,
                            0,
                            size as usize,
                            (sample + loop_offset) as u64,
                            0,
                        );
                        sys::AMediaExtractor_advance(extractor.0);
                    }
                }
            }

            // Take decoded frames.
            let mut info = sys::AMediaCodecBufferInfo {
                offset: 0,
                size: 0,
                presentationTimeUs: 0,
                flags: 0,
            };
            let index = sys::AMediaCodec_dequeueOutputBuffer(codec.0, &mut info, 8_000);
            if index < 0 {
                continue;
            }
            if info.flags & sys::AMEDIACODEC_BUFFER_FLAG_END_OF_STREAM as u32 != 0 {
                sys::AMediaCodec_releaseOutputBuffer(codec.0, index as usize, false);
                return Err("the video ended unexpectedly".to_string());
            }
            let pts = info.presentationTimeUs;
            let first = *first_pts.get_or_insert(pts);
            // Skip frames that come faster than 30 fps.
            let wanted = last_sent_pts == i64::MIN || pts - last_sent_pts >= FRAME_INTERVAL_US - 2_000;
            if wanted {
                let due = started + Duration::from_micros((pts - first).max(0) as u64);
                while Instant::now() < due {
                    if stop.load(Ordering::Acquire) {
                        sys::AMediaCodec_releaseOutputBuffer(codec.0, index as usize, false);
                        return Ok(());
                    }
                    thread::sleep((due - Instant::now()).min(Duration::from_millis(10)));
                }
            }
            sys::AMediaCodec_releaseOutputBuffer(codec.0, index as usize, wanted);
            if !wanted {
                continue;
            }
            released += 1;
            last_sent_pts = pts;

            // The frame reaches the reader shortly after it is released.
            let mut image_ptr = ptr::null_mut();
            let mut got = false;
            for _ in 0..15 {
                let status = sys::AImageReader_acquireLatestImage(reader.0, &mut image_ptr);
                if status == sys::media_status_t::AMEDIA_OK && !image_ptr.is_null() {
                    got = true;
                    break;
                }
                thread::sleep(Duration::from_millis(2));
            }
            if !got {
                if released >= 60 && delivered == 0 {
                    return Err(format!(
                        "the decoder ({mime}) gives no readable frames on this phone"
                    ));
                }
                continue;
            }
            let image = Image(image_ptr);
            if let Some(frame) = convert(&image, max_side, blur, &mut scratch) {
                // Never block: if the UI is behind (or in the background),
                // this frame is simply dropped.
                let _ = frames.try_send(frame);
                delivered += 1;
                if announced.elapsed() >= Duration::from_secs(1) {
                    announced = Instant::now();
                    report(status, format!("Playing {mime} {source_w}×{source_h} · {delivered} frames"));
                }
            }
        }
        Ok(())
    }
}

/// One YUV 4:2:0 plane: its bytes, row stride and pixel stride.
struct Plane {
    data: *const u8,
    len: usize,
    row: usize,
    pixel: usize,
}

unsafe fn plane(image: &Image, index: i32) -> Option<Plane> {
    let mut data = ptr::null_mut();
    let mut len = 0;
    let mut row = 0;
    let mut pixel = 0;
    if sys::AImage_getPlaneData(image.0, index, &mut data, &mut len) != sys::media_status_t::AMEDIA_OK
        || sys::AImage_getPlaneRowStride(image.0, index, &mut row) != sys::media_status_t::AMEDIA_OK
        || sys::AImage_getPlanePixelStride(image.0, index, &mut pixel) != sys::media_status_t::AMEDIA_OK
        || data.is_null()
        || len <= 0
    {
        return None;
    }
    Some(Plane {
        data,
        len: len as usize,
        row: row.max(1) as usize,
        pixel: pixel.max(1) as usize,
    })
}

impl Plane {
    #[inline]
    fn at(&self, x: usize, y: usize) -> u8 {
        let offset = y * self.row + x * self.pixel;
        if offset < self.len {
            // SAFETY: bounds-checked against the plane's length above.
            unsafe { *self.data.add(offset) }
        } else {
            0
        }
    }
}

/// Turns a decoded frame into RGBA at its own shape, longest side at most
/// `max_side`. With a blur, it is sampled into a smaller frame first and
/// scaled back up.
fn convert(image: &Image, max_side: usize, blur: f32, scratch: &mut Vec<u8>) -> Option<(usize, usize, Vec<u8>)> {
    // SAFETY: `image` is a live AImage; planes are read within their lengths.
    let (src_w, src_h, y, u, v) = unsafe {
        let (mut w, mut h) = (0, 0);
        sys::AImage_getWidth(image.0, &mut w);
        sys::AImage_getHeight(image.0, &mut h);
        (w.max(1) as usize, h.max(1) as usize, plane(image, 0)?, plane(image, 1)?, plane(image, 2)?)
    };

    let fit = (max_side as f32 / src_w.max(src_h) as f32).min(1.0);
    let width = ((src_w as f32 * fit) as usize).max(2) & !1;
    let height = ((src_h as f32 * fit) as usize).max(2) & !1;
    let step = 1 + (blur.clamp(0.0, 1.0) * 7.0).round() as usize;
    let small_w = (width / step).max(1);
    let small_h = (height / step).max(1);

    // The whole frame, scaled (no crop: the dashboard frame crops it).
    let scale = small_w as f32 / src_w as f32;
    let scale_y = small_h as f32 / src_h as f32;
    let x0 = 0.0f32;
    let y0 = 0.0f32;

    let small = if step == 1 { width * height * 4 } else { small_w * small_h * 4 };
    scratch.resize(small, 0);
    for ty in 0..small_h {
        let sy = ((y0 + (ty as f32 + 0.5) / scale_y) as usize).min(src_h - 1);
        for tx in 0..small_w {
            let sx = ((x0 + (tx as f32 + 0.5) / scale) as usize).min(src_w - 1);
            let c = y.at(sx, sy) as i32 - 16;
            let d = u.at(sx / 2, sy / 2) as i32 - 128;
            let e = v.at(sx / 2, sy / 2) as i32 - 128;
            let r = (298 * c + 409 * e + 128) >> 8;
            let g = (298 * c - 100 * d - 208 * e + 128) >> 8;
            let b = (298 * c + 516 * d + 128) >> 8;
            let i = (ty * small_w + tx) * 4;
            scratch[i] = r.clamp(0, 255) as u8;
            scratch[i + 1] = g.clamp(0, 255) as u8;
            scratch[i + 2] = b.clamp(0, 255) as u8;
            scratch[i + 3] = 255;
        }
    }
    if step == 1 {
        return Some((width, height, scratch[..width * height * 4].to_vec()));
    }

    // Scale the small frame back up (bilinear), which blurs it.
    let mut out = vec![0u8; width * height * 4];
    for ty in 0..height {
        let fy = ((ty as f32 + 0.5) / step as f32 - 0.5).clamp(0.0, (small_h - 1) as f32);
        let y_a = fy as usize;
        let y_b = (y_a + 1).min(small_h - 1);
        let wy = fy - y_a as f32;
        for tx in 0..width {
            let fx = ((tx as f32 + 0.5) / step as f32 - 0.5).clamp(0.0, (small_w - 1) as f32);
            let x_a = fx as usize;
            let x_b = (x_a + 1).min(small_w - 1);
            let wx = fx - x_a as f32;
            let o = (ty * width + tx) * 4;
            for ch in 0..3 {
                let p = |x: usize, y: usize| scratch[(y * small_w + x) * 4 + ch] as f32;
                let top = p(x_a, y_a) * (1.0 - wx) + p(x_b, y_a) * wx;
                let bottom = p(x_a, y_b) * (1.0 - wx) + p(x_b, y_b) * wx;
                out[o + ch] = (top * (1.0 - wy) + bottom * wy) as u8;
            }
            out[o + 3] = 255;
        }
    }
    Some((width, height, out))
}
