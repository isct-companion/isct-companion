use super::{ExamError, ExamUploadFile};
use image::{codecs::jpeg::JpegEncoder, DynamicImage, ImageDecoder, ImageFormat, ImageReader};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Cursor, Read},
    path::Path,
};
use tokio_util::sync::CancellationToken;

const PDF: &str = "application/pdf";

/// The one file an upload sends.
pub(super) struct Prepared {
    pub name: String,
    pub content_type: &'static str,
    /// What the service knows the material by.
    pub hash: String,
    pub bytes: Vec<u8>,
}

impl Prepared {
    fn new(name: impl Into<String>, content_type: &'static str, bytes: Vec<u8>) -> Self {
        Self {
            name: name.into(),
            content_type,
            hash: digest(&bytes),
            bytes,
        }
    }

    pub(super) fn size(&self) -> u32 {
        self.bytes.len() as u32
    }
}

fn digest(bytes: &[u8]) -> String {
    data_encoding::HEXLOWER.encode(&Sha256::digest(bytes))
}

/// The file to send for `files`, at most `limit` bytes, the service's limit
/// for one material.
pub(super) fn prepare(
    files: &[ExamUploadFile],
    limit: u64,
    cancel: &CancellationToken,
) -> Result<Prepared, ExamError> {
    let prepared = match files {
        [] => return Err(ExamError::UploadNoFiles),
        [file] => single(file, limit, cancel)?,
        files => Prepared::new("materials.pdf", PDF, image_pdf(files, limit, cancel)?),
    };
    if cancel.is_cancelled() {
        return Err(ExamError::Cancelled);
    }
    check_size(prepared.bytes.len() as u64, limit)?;
    Ok(prepared)
}

fn read(file: &ExamUploadFile, limit: u64) -> Result<Vec<u8>, ExamError> {
    let mut data = Vec::new();
    File::open(&file.path)
        .and_then(|file| file.take(limit.saturating_add(1)).read_to_end(&mut data))
        .map_err(|_| ExamError::UploadFile)?;
    check_size(data.len() as u64, limit)?;
    Ok(data)
}

fn check_size(size: u64, limit: u64) -> Result<(), ExamError> {
    match size {
        0 => Err(ExamError::UploadFile),
        size if size > limit => Err(ExamError::UploadSize),
        _ => Ok(()),
    }
}

fn upload_name(file: &ExamUploadFile) -> Result<&str, ExamError> {
    let name = file.name.trim();
    if name.is_empty() {
        return Err(ExamError::UploadFile);
    }
    Ok(name)
}

fn text_extension(file: &ExamUploadFile) -> bool {
    [Path::new(file.name.trim()), Path::new(&file.path)]
        .into_iter()
        .filter_map(Path::extension)
        .filter_map(|value| value.to_str())
        .any(|ext| {
            ["txt", "md", "markdown"]
                .iter()
                .any(|allowed| ext.eq_ignore_ascii_case(allowed))
        })
}

/// Inspect a bounded prefix. Full decoding, text validation and output size
/// checks still happen at transfer time.
pub(super) fn validate_selection(files: &[ExamUploadFile], limit: u64) -> Result<(), ExamError> {
    if files.is_empty() {
        return Err(ExamError::UploadNoFiles);
    }
    for file in files {
        let metadata = std::fs::metadata(&file.path).map_err(|_| ExamError::UploadFile)?;
        if !metadata.is_file() {
            return Err(ExamError::UploadFile);
        }
        let size = metadata.len();
        let mut source = File::open(&file.path).map_err(|_| ExamError::UploadFile)?;
        if size > limit {
            return Err(ExamError::UploadSize);
        }
        let mut prefix = vec![0; size.min(16) as usize];
        source
            .read_exact(&mut prefix)
            .map_err(|_| ExamError::UploadFile)?;
        check_size(prefix.len() as u64, limit)?;
        if files.len() > 1 {
            if photo_format(&prefix).is_none() {
                return Err(ExamError::UploadMixed);
            }
        } else {
            upload_name(file)?;
            if !prefix.starts_with(b"%PDF-")
                && photo_format(&prefix).is_none()
                && !text_extension(file)
            {
                return Err(ExamError::UploadFile);
            }
        }
    }
    Ok(())
}

fn single(
    file: &ExamUploadFile,
    limit: u64,
    cancel: &CancellationToken,
) -> Result<Prepared, ExamError> {
    let data = read(file, limit)?;
    let name = upload_name(file)?;
    if data.starts_with(b"%PDF-") {
        return Ok(Prepared::new(name, PDF, data));
    }
    if text_extension(file) && std::str::from_utf8(&data).is_ok() {
        return Ok(Prepared::new(name, "text/plain", data));
    }
    if photo_format(&data).is_none() {
        return Err(ExamError::UploadFile);
    }
    // The site stores a photo only as WebP, which its own uploader encodes in
    // the browser; a JPEG is refused. One photo goes up as a one-page PDF,
    // keyed by the original file's hash as the site's uploader keys it.
    let stem = Path::new(name)
        .file_stem()
        .and_then(|name| name.to_str())
        .ok_or(ExamError::UploadFile)?;
    let pages = image_pdf(std::slice::from_ref(file), limit, cancel)?;
    Ok(Prepared {
        name: format!("{stem}.pdf"),
        content_type: PDF,
        hash: digest(&data),
        bytes: pages,
    })
}

/// The image formats the service stores, and so the ones a photo may be in.
fn photo_format(data: &[u8]) -> Option<ImageFormat> {
    image::guess_format(data)
        .ok()
        .filter(|format| matches!(format, ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP))
}

fn decode(data: &[u8]) -> Result<DynamicImage, ExamError> {
    let format = photo_format(data).ok_or(ExamError::UploadFile)?;
    let mut decoder = ImageReader::with_format(Cursor::new(data), format)
        .into_decoder()
        .map_err(|_| ExamError::UploadFile)?;
    let orientation = decoder.orientation().map_err(|_| ExamError::UploadFile)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(|_| ExamError::UploadFile)?;
    image.apply_orientation(orientation);
    Ok(image)
}

fn jpeg(image: &DynamicImage) -> Result<Vec<u8>, ExamError> {
    let rgba = image.to_rgba8();
    let mut rgb = image::RgbImage::new(rgba.width(), rgba.height());
    for (source, target) in rgba.pixels().zip(rgb.pixels_mut()) {
        let alpha = u16::from(source[3]);
        *target = image::Rgb(std::array::from_fn(|i| {
            ((u16::from(source[i]) * alpha + 255 * (255 - alpha)) / 255) as u8
        }));
    }
    let mut data = Vec::new();
    JpegEncoder::new_with_quality(&mut data, 90)
        .encode_image(&rgb)
        .map_err(|_| ExamError::UploadFile)?;
    Ok(data)
}

fn image_pdf(
    files: &[ExamUploadFile],
    limit: u64,
    cancel: &CancellationToken,
) -> Result<Vec<u8>, ExamError> {
    let mut pdf = Pdf::new();
    let catalog = Ref::new(1);
    let tree = Ref::new(2);
    let mut next = Ref::new(3);
    let mut pages = Vec::new();
    let mut image_bytes = 0;
    pdf.catalog(catalog).pages(tree);
    for file in files {
        if cancel.is_cancelled() {
            return Err(ExamError::Cancelled);
        }
        let data = read(file, limit)?;
        // Several files become one PDF of their pages, which only photos give.
        if photo_format(&data).is_none() {
            return Err(ExamError::UploadMixed);
        }
        let image = decode(&data)?;
        let width = image.width().min(1600);
        let source_height = (2048_u64 * u64::from(image.width()) / u64::from(width))
            .min(u64::from(image.height())) as u32;
        for top in (0..image.height()).step_by(source_height as usize) {
            if cancel.is_cancelled() {
                return Err(ExamError::Cancelled);
            }
            let image = image
                .crop_imm(0, top, image.width(), source_height.min(image.height() - top))
                .thumbnail(width, 2048);
            let encoded = jpeg(&image)?;
            image_bytes += encoded.len() as u64;
            check_size(image_bytes, limit)?;
            let page_id = next.bump();
            let image_id = next.bump();
            let stream_id = next.bump();
            pages.push(page_id);
            let width = image.width() as f32;
            let height = image.height() as f32;
            let name = Name(b"Image");
            let mut page = pdf.page(page_id);
            page.parent(tree)
                .media_box(Rect::new(0.0, 0.0, width, height))
                .contents(stream_id);
            page.resources().x_objects().pair(name, image_id);
            page.finish();
            let mut object = pdf.image_xobject(image_id, &encoded);
            object.filter(Filter::DctDecode);
            object
                .width(image.width() as i32)
                .height(image.height() as i32)
                .bits_per_component(8);
            object.color_space().device_rgb();
            object.finish();
            let mut content = Content::new();
            content
                .transform([width, 0.0, 0.0, height, 0.0, 0.0])
                .x_object(name);
            pdf.stream(stream_id, &content.finish());
        }
    }
    pdf.pages(tree).count(pages.len() as i32).kids(pages);
    Ok(pdf.finish())
}

#[cfg(test)]
#[path = "../tests/exam_share__upload_file.rs"]
mod tests;
