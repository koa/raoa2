//! The small preview that a camera writes into the exif data of a JPEG (IFD1, about 160x120). Reading it needs only the
//! start of the file and no decoding of the photo, so a list of hundreds of photos stays fast.

use js_sys::{ArrayBuffer, Uint8Array};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{Blob, BlobPropertyBag, File, Url};

/// The exif segment is at most 64 KiB and comes right after the start of the file (sometimes after a JFIF segment).
const HEAD: f64 = 128.0 * 1024.0;

/// An object url of the embedded preview of a JPEG (revoke it with `Url::revoke_object_url`); none if the file has
/// none or cannot be read.
pub async fn object_url(file: &File) -> Option<Box<str>> {
    let head = file.slice_with_f64_and_f64(0.0, HEAD.min(file.size())).ok()?;
    let buffer = JsFuture::from(head.array_buffer())
        .await
        .ok()?
        .dyn_into::<ArrayBuffer>()
        .ok()?;
    let bytes = Uint8Array::new(&buffer).to_vec();
    let thumbnail = embedded_thumbnail(&bytes)?;
    let parts = js_sys::Array::of1(&Uint8Array::from(thumbnail));
    let options = BlobPropertyBag::new();
    options.set_type("image/jpeg");
    let blob = Blob::new_with_u8_array_sequence_and_options(&parts, &options).ok()?;
    Url::create_object_url_with_blob(&blob).ok().map(Box::from)
}

/// The JPEG of IFD1 within the start of a JPEG file.
pub fn embedded_thumbnail(bytes: &[u8]) -> Option<&[u8]> {
    if bytes.get(..2)? != [0xFF, 0xD8] {
        return None;
    }
    let mut pos = 2;
    loop {
        if *bytes.get(pos)? != 0xFF {
            return None;
        }
        let marker = *bytes.get(pos + 1)?;
        // start of the picture data: no exif before it
        if marker == 0xDA || marker == 0xD9 {
            return None;
        }
        let length = u16::from_be_bytes([*bytes.get(pos + 2)?, *bytes.get(pos + 3)?]) as usize;
        let segment = bytes.get(pos + 4..pos + 2 + length)?;
        if marker == 0xE1 && segment.starts_with(b"Exif\0\0") {
            return thumbnail_in_tiff(&segment[6..]);
        }
        pos += 2 + length;
    }
}

fn thumbnail_in_tiff(tiff: &[u8]) -> Option<&[u8]> {
    let little = match tiff.get(..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let u16_at = |at: usize| -> Option<u16> {
        let b = [*tiff.get(at)?, *tiff.get(at + 1)?];
        Some(if little {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        })
    };
    let u32_at = |at: usize| -> Option<u32> {
        let b = [
            *tiff.get(at)?,
            *tiff.get(at + 1)?,
            *tiff.get(at + 2)?,
            *tiff.get(at + 3)?,
        ];
        Some(if little {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    };
    let ifd0 = u32_at(4)? as usize;
    let entries = u16_at(ifd0)? as usize;
    let ifd1 = u32_at(ifd0 + 2 + entries * 12)? as usize;
    if ifd1 == 0 {
        return None;
    }
    let (mut offset, mut length) = (None, None);
    for i in 0..u16_at(ifd1)? as usize {
        let entry = ifd1 + 2 + i * 12;
        match u16_at(entry)? {
            0x0201 => offset = Some(u32_at(entry + 8)? as usize),
            0x0202 => length = Some(u32_at(entry + 8)? as usize),
            _ => {}
        }
    }
    let (offset, length) = (offset?, length?);
    let thumbnail = tiff.get(offset..offset.checked_add(length)?)?;
    thumbnail.starts_with(&[0xFF, 0xD8]).then_some(thumbnail)
}

#[cfg(test)]
mod tests {
    use super::embedded_thumbnail;

    /// A JPEG start with a JFIF segment and an exif segment whose IFD1 points to `thumbnail`.
    fn jpeg(little: bool, thumbnail: &[u8]) -> Vec<u8> {
        let w16 = |v: u16| if little { v.to_le_bytes() } else { v.to_be_bytes() };
        let w32 = |v: u32| if little { v.to_le_bytes() } else { v.to_be_bytes() };
        let mut tiff = Vec::new();
        tiff.extend_from_slice(if little { b"II" } else { b"MM" });
        tiff.extend_from_slice(&w16(42));
        tiff.extend_from_slice(&w32(8));
        // IFD0: one entry (orientation), then the offset of IFD1
        tiff.extend_from_slice(&w16(1));
        tiff.extend_from_slice(&w16(0x0112));
        tiff.extend_from_slice(&w16(3));
        tiff.extend_from_slice(&w32(1));
        tiff.extend_from_slice(&w16(1));
        tiff.extend_from_slice(&[0, 0]);
        let ifd1 = tiff.len() as u32 + 4;
        tiff.extend_from_slice(&w32(ifd1));
        // IFD1: offset and length of the thumbnail, no next IFD
        let data = ifd1 + 2 + 2 * 12 + 4;
        tiff.extend_from_slice(&w16(2));
        for (tag, value) in [(0x0201, data), (0x0202, thumbnail.len() as u32)] {
            tiff.extend_from_slice(&w16(tag));
            tiff.extend_from_slice(&w16(4));
            tiff.extend_from_slice(&w32(1));
            tiff.extend_from_slice(&w32(value));
        }
        tiff.extend_from_slice(&w32(0));
        tiff.extend_from_slice(thumbnail);
        let mut file = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 6, b'J', b'F', b'I', b'F'];
        let length = (2 + 6 + tiff.len()) as u16;
        file.extend_from_slice(&[0xFF, 0xE1]);
        file.extend_from_slice(&length.to_be_bytes());
        file.extend_from_slice(b"Exif\0\0");
        file.extend_from_slice(&tiff);
        file.extend_from_slice(&[0xFF, 0xDA, 0, 2]);
        file
    }

    #[test]
    fn finds_the_thumbnail_in_both_byte_orders() {
        let thumbnail = [0xFF, 0xD8, 1, 2, 3, 0xFF, 0xD9];
        assert_eq!(embedded_thumbnail(&jpeg(true, &thumbnail)), Some(&thumbnail[..]));
        assert_eq!(embedded_thumbnail(&jpeg(false, &thumbnail)), Some(&thumbnail[..]));
    }

    #[test]
    fn nothing_without_exif_or_with_a_cut_file() {
        assert_eq!(embedded_thumbnail(&[0xFF, 0xD8, 0xFF, 0xDA, 0, 2]), None);
        assert_eq!(embedded_thumbnail(b"not a jpeg"), None);
        let file = jpeg(true, &[0xFF, 0xD8, 1, 2, 3]);
        assert_eq!(embedded_thumbnail(&file[..file.len() - 12]), None);
        // a thumbnail that is no JPEG
        assert_eq!(embedded_thumbnail(&jpeg(true, &[1, 2, 3])), None);
    }
}
