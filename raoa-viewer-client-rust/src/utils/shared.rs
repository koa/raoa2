//! Files that another app shared with the client (Web Share Target, `share_target` in the manifest).
//!
//! The service worker (`assets/js/sw-yew.js`) answers the POST of the share sheet, keeps every file in the Cache API
//! cache [`CACHE`] (name, type and time in the headers) and sends the browser on to the import page. This module reads
//! them again and removes the ones that were uploaded.

use js_sys::Array;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{Cache, File, FilePropertyBag, Response};

/// The cache of the service worker that holds the shared files.
const CACHE: &str = "raoa-share";

#[derive(Debug, thiserror::Error)]
pub enum SharedError {
    /// a browser api failed; the text is the one of the browser
    #[error("Geteilte Dateien: {0}")]
    Browser(Box<str>),
}

fn browser(error: JsValue) -> SharedError {
    let message = js_sys::Reflect::get(&error, &JsValue::from_str("message"))
        .ok()
        .and_then(|m| m.as_string())
        .unwrap_or_else(|| format!("{error:?}"));
    SharedError::Browser(message.into())
}

/// A shared file, `key` is its address in the cache.
pub struct SharedFile {
    pub key: Box<str>,
    pub name: Box<str>,
    pub file: File,
}

async fn open() -> Result<Cache, SharedError> {
    let window = web_sys::window().ok_or_else(|| SharedError::Browser("kein Fenster".into()))?;
    let caches = window.caches().map_err(browser)?;
    let cache = JsFuture::from(caches.open(CACHE)).await.map_err(browser)?;
    cache.dyn_into::<Cache>().map_err(browser)
}

/// The files that wait for their upload, in the order in which they were shared.
pub async fn list() -> Result<Box<[SharedFile]>, SharedError> {
    let cache = open().await?;
    let keys = JsFuture::from(cache.keys()).await.map_err(browser)?;
    let mut files = Vec::new();
    for request in Array::from(&keys).iter() {
        let request: web_sys::Request = request.dyn_into().map_err(browser)?;
        let Some(response) = JsFuture::from(cache.match_with_request(&request))
            .await
            .map_err(browser)?
            .dyn_into::<Response>()
            .ok()
        else {
            continue;
        };
        let header = |name: &str| response.headers().get(name).ok().flatten();
        let name: String = header("x-name")
            .and_then(|n| js_sys::decode_uri_component(&n).ok())
            .map(String::from)
            .unwrap_or_else(|| "unbenannt".to_string());
        let blob = JsFuture::from(response.blob().map_err(browser)?)
            .await
            .map_err(browser)?;
        let bag = FilePropertyBag::new();
        if let Some(modified) = header("x-last-modified").and_then(|m| m.parse::<f64>().ok()) {
            bag.set_last_modified(modified);
        }
        if let Some(content_type) = header("content-type") {
            bag.set_type(&content_type);
        }
        let file = File::new_with_blob_sequence_and_options(&Array::of1(&blob), &name, &bag).map_err(browser)?;
        files.push(SharedFile {
            key: request.url().into(),
            name: name.into(),
            file,
        });
    }
    Ok(files.into())
}

/// Removes files from the cache (after they were uploaded).
pub async fn remove(keys: &[Box<str>]) -> Result<(), SharedError> {
    let cache = open().await?;
    for key in keys {
        JsFuture::from(cache.delete_with_str(key)).await.map_err(browser)?;
    }
    Ok(())
}
