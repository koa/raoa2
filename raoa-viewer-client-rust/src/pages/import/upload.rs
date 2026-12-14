//! Sends one file to the server (`POST /rest/import/{name}`). A fetch cannot report the progress of an upload, so this
//! uses an `XMLHttpRequest`.

use serde::Deserialize;
use std::{cell::RefCell, rc::Rc};
use tokio::sync::oneshot;
use wasm_bindgen::{closure::Closure, JsCast};
use web_sys::{File, ProgressEvent, XmlHttpRequest};

/// How often an upload is tried again after a failure.
const RETRIES: usize = 3;

#[derive(Debug, Clone, Deserialize)]
pub struct UploadResult {
    #[serde(rename = "fileId")]
    pub file_id: String,
    #[serde(rename = "byteCount")]
    pub byte_count: f64,
    /// missing if no album matches the time of the photo
    #[serde(rename = "suggestedAlbum")]
    pub suggested_album: Option<String>,
}

/// Uploads the file, tries again up to three times. `progress` gets the bytes sent of the current try.
pub async fn upload(token: &str, name: &str, file: &File, progress: impl Fn(f64) + Clone + 'static) -> Result<UploadResult, String> {
    let mut last = String::new();
    for _ in 0..=RETRIES {
        match upload_once(token, name, file, progress.clone()).await {
            Ok(result) => return Ok(result),
            Err(error) => last = error,
        }
    }
    Err(last)
}

async fn upload_once(token: &str, name: &str, file: &File, progress: impl Fn(f64) + 'static) -> Result<UploadResult, String> {
    let request = XmlHttpRequest::new().map_err(|e| format!("{e:?}"))?;
    // absolute: the viewer serves the client below `/next/`, the rest api is at the root
    let url = format!("/rest/import/{}", String::from(js_sys::encode_uri_component(name)));
    request.open_with_async("POST", &url, true).map_err(|e| format!("{e:?}"))?;
    request.set_request_header("Authorization", &format!("Bearer {token}")).map_err(|e| format!("{e:?}"))?;

    let (tx, rx) = oneshot::channel::<Result<(), String>>();
    let tx = Rc::new(RefCell::new(Some(tx)));
    let finish = |tx: &Rc<RefCell<Option<oneshot::Sender<Result<(), String>>>>>, result: Result<(), String>| {
        if let Some(tx) = tx.borrow_mut().take() {
            let _ = tx.send(result);
        }
    };
    let on_progress = Closure::<dyn Fn(ProgressEvent)>::new(move |e: ProgressEvent| progress(e.loaded()));
    if let Ok(upload) = request.upload() {
        upload.set_onprogress(Some(on_progress.as_ref().unchecked_ref()));
    }
    let on_load = {
        let (tx, request) = (tx.clone(), request.clone());
        Closure::<dyn Fn()>::new(move || {
            let status = request.status().unwrap_or(0);
            finish(&tx, if (200..300).contains(&status) { Ok(()) } else { Err(format!("Status {status}")) });
        })
    };
    let on_error = {
        let tx = tx.clone();
        Closure::<dyn Fn()>::new(move || finish(&tx, Err("Netzwerkfehler".to_string())))
    };
    request.set_onload(Some(on_load.as_ref().unchecked_ref()));
    request.set_onerror(Some(on_error.as_ref().unchecked_ref()));
    request.set_onabort(Some(on_error.as_ref().unchecked_ref()));
    request.send_with_opt_blob(Some(file)).map_err(|e| format!("{e:?}"))?;

    rx.await.map_err(|_| "abgebrochen".to_string())??;
    let text = request.response_text().ok().flatten().unwrap_or_default();
    serde_json::from_str(&text).map_err(|e| format!("Antwort nicht lesbar: {e}"))
}
