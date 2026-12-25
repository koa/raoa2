//! The id that git gives a file: the SHA-1 of `blob <size>\0` and the content. The import compares it with the id the
//! server read back from the album before it deletes the file on the device.

use crate::utils::fs::FsError;
use js_sys::{ArrayBuffer, Uint8Array};
use sha1_smol::Sha1;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::File;

/// Read in pieces of this size: a video of several gigabytes must not be held in memory at once.
const PIECE: f64 = 8.0 * 1024.0 * 1024.0;

/// Computes the id of content that is given piece by piece.
pub struct BlobId {
    hash: Sha1,
}

impl BlobId {
    pub fn new(size: u64) -> Self {
        let mut hash = Sha1::new();
        hash.update(format!("blob {size}\0").as_bytes());
        BlobId { hash }
    }

    pub fn update(&mut self, piece: &[u8]) {
        self.hash.update(piece);
    }

    pub fn finish(&self) -> Box<str> {
        self.hash.digest().to_string().into()
    }
}

/// The git id of a file of the device; reads the whole file.
pub async fn of_file(file: &File) -> Result<Box<str>, FsError> {
    let size = file.size();
    let mut id = BlobId::new(size as u64);
    let mut start = 0.0;
    while start < size {
        let end = (start + PIECE).min(size);
        let piece = file
            .slice_with_f64_and_f64(start, end)
            .map_err(|e| crate::utils::fs::describe(&e))?;
        let buffer = JsFuture::from(piece.array_buffer())
            .await
            .and_then(|b| b.dyn_into::<ArrayBuffer>())
            .map_err(|e| crate::utils::fs::describe(&e))?;
        id.update(&Uint8Array::new(&buffer).to_vec());
        start = end;
    }
    Ok(id.finish())
}

#[cfg(test)]
mod tests {
    use super::BlobId;

    fn id_of(content: &[u8]) -> Box<str> {
        let mut id = BlobId::new(content.len() as u64);
        id.update(content);
        id.finish()
    }

    #[test]
    fn same_ids_as_git() {
        // `printf 'hello\n' | git hash-object --stdin` and `git hash-object /dev/null`
        assert_eq!(&*id_of(b"hello\n"), "ce013625030ba8dba906f756967f9e9ca394464a");
        assert_eq!(&*id_of(b""), "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391");
    }

    #[test]
    fn pieces_give_the_same_id() {
        let content: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
        let mut id = BlobId::new(content.len() as u64);
        for piece in content.chunks(7_777) {
            id.update(piece);
        }
        assert_eq!(id.finish(), id_of(&content));
    }
}
