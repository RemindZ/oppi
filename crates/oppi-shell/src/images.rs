//! User attachments. Decode only on explicit input and never reopen a file from history.
use super::{ImageSettings, STANDARD};
use base64::Engine as _;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};
use oppi_protocol::{ImagePreview, InputImage, MAX_IMAGE_BYTES, MAX_INPUT_IMAGES, THUMBNAIL_EDGE};
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::Arc;

const MAX_SOURCE_BYTES: usize = 48 * 1024 * 1024;
const MAX_EDGE: u32 = 2000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Thumbnail {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub pixels: Option<Arc<image::RgbImage>>,
}

fn display_name(name: &str) -> String {
    let name: String = super::workspace::clean_text(name.rsplit(['/', '\\']).next().unwrap_or(""))
        .chars()
        .filter(|c| !c.is_control() && *c != ':')
        .take(128)
        .collect();
    if name.trim().is_empty() {
        "image".into()
    } else {
        name
    }
}

impl From<&ImagePreview> for Thumbnail {
    fn from(p: &ImagePreview) -> Self {
        let (w, h) = (p.thumb_width, p.thumb_height);
        let pixels = if (1..=THUMBNAIL_EDGE).contains(&w)
            && (1..=THUMBNAIL_EDGE).contains(&h)
            && p.rgb.len() == (w * h * 4) as usize
        {
            STANDARD
                .decode(&p.rgb)
                .ok()
                .filter(|v| v.len() == (w * h * 3) as usize)
                .and_then(|v| image::RgbImage::from_raw(w, h, v))
                .map(Arc::new)
        } else {
            None
        };
        Self {
            name: display_name(&p.name),
            width: p.width,
            height: p.height,
            pixels,
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Draft {
    pub thread: String,
    pub images: Vec<InputImage>,
    pub thumbnails: Vec<Thumbnail>,
    loading: Option<std::thread::JoinHandle<Result<InputImage, String>>>,
}

impl Draft {
    pub fn loading(&self) -> bool {
        self.loading.is_some()
    }

    pub fn is_empty(&self) -> bool {
        self.images.is_empty() && !self.loading()
    }

    pub fn attach(
        &mut self,
        thread: &str,
        cwd: &str,
        path: &str,
        settings: &ImageSettings,
    ) -> Result<(), String> {
        if settings.block_images {
            return Err("Images are blocked. Change Block images in /settings images.".into());
        }
        if self.loading() {
            return Err("Still preparing an image. Add the next one when it appears.".into());
        }
        if self.images.len() >= MAX_INPUT_IMAGES {
            return Err(format!(
                "Up to {MAX_INPUT_IMAGES} images per prompt. Use /detach to remove one."
            ));
        }
        let resize = settings.auto_resize_images;
        let path = super::workspace::path_argument(path.trim());
        let file = (!path.is_empty()).then(|| Path::new(cwd).join(path));
        self.thread = thread.into();
        self.loading = Some(
            std::thread::Builder::new()
                .name("oppi-image".into())
                .spawn(move || {
                    if let Some(path) = file {
                        let name = display_name(&path.to_string_lossy());
                        let meta = path
                            .metadata()
                            .map_err(|e| format!("Cannot open {name} · {e}"))?;
                        if !meta.is_file() || meta.len() > MAX_SOURCE_BYTES as u64 {
                            return Err("Choose an image file up to 48 MiB.".into());
                        }
                        let mut bytes = Vec::new();
                        std::fs::File::open(path)
                            .and_then(|f| {
                                f.take(MAX_SOURCE_BYTES as u64 + 1).read_to_end(&mut bytes)
                            })
                            .map_err(|e| format!("Cannot read {name} · {e}"))?;
                        prepare(name, bytes, false, resize)
                    } else {
                        let (bytes, dib) = super::workspace::clipboard::image(MAX_SOURCE_BYTES)?;
                        prepare("Clipboard".into(), bytes, dib, resize)
                    }
                })
                .map_err(|e| format!("Cannot start image preview · {e}"))?,
        );
        Ok(())
    }

    pub fn poll(&mut self, thread: &str) -> Result<(), String> {
        if self.is_empty() {
            return Ok(());
        }
        if self.thread != thread {
            *self = Self::default();
            return Ok(());
        }
        if self.loading.as_ref().is_some_and(|job| job.is_finished()) {
            let job = self.loading.take().unwrap();
            let image = job.join().map_err(|_| "Could not decode this image.")??;
            self.thumbnails.push(Thumbnail::from(&image.preview));
            self.images.push(image);
        }
        Ok(())
    }

    pub fn remove(&mut self, which: &str) -> Result<(), String> {
        if which == "all" {
            *self = Self::default();
        } else if which.is_empty() && self.loading.take().is_some() {
            return Ok(());
        } else {
            let index = if which.is_empty() {
                self.images.len()
            } else {
                which.parse().unwrap_or(0)
            };
            if !(1..=self.images.len()).contains(&index) {
                return Err("Choose an attached image number or use /detach all.".into());
            }
            self.images.remove(index - 1);
            self.thumbnails.remove(index - 1);
        }
        Ok(())
    }
}

fn prepare(name: String, bytes: Vec<u8>, dib: bool, resize: bool) -> Result<InputImage, String> {
    if bytes.is_empty() || bytes.len() > MAX_SOURCE_BYTES {
        return Err("Choose a nonempty image up to 48 MiB.".into());
    }
    let invalid = |_| "Cannot decode this image. Try PNG, JPEG, GIF, WebP or BMP.".to_string();
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(256 * 1024 * 1024);
    let cursor = Cursor::new(bytes);
    let mut reader = ImageReader::new(cursor)
        .with_guessed_format()
        .map_err(|e| e.to_string())?;
    let jpeg = reader.format() == Some(ImageFormat::Jpeg);
    reader.limits(limits.clone());
    let mut decoder: Box<dyn ImageDecoder> = if dib {
        let mut bmp = image::codecs::bmp::BmpDecoder::new_without_file_header(reader.into_inner())
            .map_err(invalid)?;
        bmp.set_limits(limits).map_err(invalid)?;
        Box::new(bmp)
    } else {
        Box::new(reader.into_decoder().map_err(invalid)?)
    };
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 32_000_000 {
        return Err("Use an image of at most 32 megapixels.".into());
    }
    let orientation = decoder.orientation().map_err(invalid)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(invalid)?;
    image.apply_orientation(orientation);
    if resize && w.max(h) > MAX_EDGE {
        image = image.thumbnail(MAX_EDGE, MAX_EDGE);
    }
    let (width, height) = (image.width(), image.height());
    let mut encoded = Cursor::new(Vec::new());
    if !jpeg {
        image
            .write_to(&mut encoded, ImageFormat::Png)
            .map_err(invalid)?;
    }
    let mime_type = if jpeg
        || (resize && encoded.get_ref().len() > MAX_IMAGE_BYTES && !image.color().has_alpha())
    {
        encoded = Cursor::new(Vec::new());
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut encoded, 90)
            .encode_image(&image)
            .map_err(invalid)?;
        "image/jpeg"
    } else {
        "image/png"
    };
    if encoded.get_ref().len() > MAX_IMAGE_BYTES {
        return Err("Image exceeds 4 MiB after conversion. Enable Auto-resize images or choose a smaller file.".into());
    }
    let thumb = image.thumbnail(THUMBNAIL_EDGE, THUMBNAIL_EDGE).to_rgba8();
    let mut rgb = Vec::with_capacity((thumb.width() * thumb.height() * 3) as usize);
    for pixel in thumb.pixels() {
        let alpha = u16::from(pixel[3]);
        for (c, bg) in pixel.0.into_iter().zip([16u16, 22, 32]) {
            rgb.push(((u16::from(c) * alpha + bg * (255 - alpha)) / 255) as u8);
        }
    }
    Ok(InputImage {
        preview: ImagePreview {
            name,
            width,
            height,
            thumb_width: thumb.width(),
            thumb_height: thumb.height(),
            rgb: STANDARD.encode(rgb),
        },
        mime_type: mime_type.into(),
        data: STANDARD.encode(encoded.into_inner()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn sample(format: ImageFormat, width: u32) -> Vec<u8> {
        let image = image::RgbImage::from_pixel(width, 10, image::Rgb([250, 35, 121]));
        let mut bytes = Cursor::new(Vec::new());
        image.write_to(&mut bytes, format).unwrap();
        bytes.into_inner()
    }

    #[test]
    fn file_and_windows_clipboard_produce_bounded_matching_previews() {
        let bmp = sample(ImageFormat::Bmp, 20);
        for (bytes, dib) in [
            (sample(ImageFormat::Png, 20), false),
            (bmp[14..].to_vec(), true),
        ] {
            let result = prepare("Test".into(), bytes, dib, true).unwrap();
            let preview = Thumbnail::from(&result.preview);
            let pixels = preview.pixels.unwrap();
            assert_eq!(pixels.dimensions(), (80, 40));
            assert_eq!(pixels.get_pixel(24, 18).0, [250, 35, 121]);
            let sent = image::load_from_memory(&STANDARD.decode(result.data).unwrap()).unwrap();
            assert_eq!(sent.to_rgb8().get_pixel(5, 5).0, [250, 35, 121]);
        }
        let bytes = sample(ImageFormat::Jpeg, 2400);
        let small = prepare("photo.jpg".into(), bytes.clone(), false, true).unwrap();
        assert_eq!(small.mime_type, "image/jpeg");
        assert_eq!(small.preview.width, MAX_EDGE);
        let full = prepare("photo.jpg".into(), bytes, false, false).unwrap();
        assert_eq!(full.preview.width, 2400);
        assert!(prepare("bad.png".into(), vec![1, 2], false, false).is_err());
        assert_eq!(
            display_name("C:\\private\\\u{202e}test\x1b[31m.png"),
            "test.png"
        );
    }

    #[test]
    fn draft_is_scoped_to_the_thread_and_respects_blocking_and_removal() {
        let settings = ImageSettings::default();
        assert!(settings.show_images);
        let mut draft = Draft::default();
        let file = std::env::temp_dir().join(format!("oppi image {}.png", std::process::id()));
        std::fs::write(&file, sample(ImageFormat::Png, 32)).unwrap();
        let path = format!("\"{}\"", file.display());
        let blocked = ImageSettings {
            block_images: true,
            ..settings.clone()
        };
        assert!(draft.attach("a", "", &path, &blocked).is_err());
        assert!(draft.is_empty());
        draft.attach("a", "", &path, &settings).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while draft.loading() {
            assert!(Instant::now() < deadline);
            draft.poll("a").unwrap();
            std::thread::sleep(Duration::from_millis(5));
        }
        std::fs::remove_file(file).unwrap();
        assert_eq!(draft.thumbnails.len(), 1);
        assert_eq!(draft.images[0].preview.width, 32);
        assert!(draft.remove("2").is_err());
        assert_eq!(draft.images.len(), 1);
        draft.remove("").unwrap();
        assert!(draft.is_empty());
        assert!(draft.thumbnails.is_empty());
        draft.attach("a", "", &path, &settings).unwrap();
        draft.poll("b").unwrap();
        assert!(draft.is_empty());
    }
}
