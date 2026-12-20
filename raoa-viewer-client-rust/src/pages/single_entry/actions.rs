//! Save and share the file of an entry, with the browser's means.

use gloo::file::ObjectUrl;
use js_sys::{Array, Function, Object, Reflect};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{Blob, File, FilePropertyBag, HtmlAnchorElement};

/// Starts the download of the blob under this name.
pub fn save(blob: &Blob, name: &str) {
    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    let url = ObjectUrl::from(blob.clone());
    if let Ok(element) = document.create_element("a") {
        if let Ok(anchor) = element.dyn_into::<HtmlAnchorElement>() {
            anchor.set_href(&url);
            anchor.set_download(name);
            anchor.click();
        }
    }
    // the download has started when click returns; the link may go
    drop(url);
}

fn navigator() -> Option<JsValue> {
    web_sys::window().map(|w| w.navigator().into())
}

/// Whether the browser can share files (`navigator.share`), for example on a phone.
pub fn can_share() -> bool {
    navigator().is_some_and(|n| Reflect::get(&n, &"share".into()).is_ok_and(|f| f.is_function()))
}

/// Why a file could not be shared.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ShareError {
    #[error("Der Browser kann keine Dateien teilen.")]
    Unavailable,
    #[error("Teilen fehlgeschlagen: {0}")]
    Browser(Box<str>),
}

fn browser(e: JsValue) -> ShareError {
    ShareError::Browser(format!("{e:?}").into())
}

/// Shares the blob as a file; `Ok(false)` if the user dismissed the share sheet.
pub async fn share(blob: &Blob, name: &str, title: &str) -> Result<bool, ShareError> {
    let navigator = navigator().ok_or(ShareError::Unavailable)?;
    let options = FilePropertyBag::new();
    options.set_type(&blob.type_());
    let file = File::new_with_blob_sequence_and_options(&Array::of1(blob), name, &options).map_err(browser)?;
    let data = Object::new();
    let _ = Reflect::set(&data, &"files".into(), &Array::of1(&file));
    let _ = Reflect::set(&data, &"title".into(), &title.into());
    let share: Function = Reflect::get(&navigator, &"share".into())
        .map_err(browser)?
        .dyn_into()
        .map_err(|_| ShareError::Unavailable)?;
    let promise = share.call1(&navigator, &data).map_err(browser)?;
    match JsFuture::from(js_sys::Promise::from(promise)).await {
        Ok(_) => Ok(true),
        Err(e) => {
            // the dismissal of the sheet is an AbortError, not a failure
            let aborted = Reflect::get(&e, &"name".into())
                .ok()
                .and_then(|n| n.as_string())
                .as_deref()
                == Some("AbortError");
            if aborted {
                Ok(false)
            } else {
                Err(browser(e))
            }
        }
    }
}
