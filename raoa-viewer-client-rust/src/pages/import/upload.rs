//! Sends one file to the server (`POST /rest/import/{name}`). A fetch cannot report the progress of an upload, so this
//! uses an `XMLHttpRequest`.

use serde::Deserialize;
use std::{cell::RefCell, rc::Rc};
use thiserror::Error;
use tokio::sync::oneshot;
use wasm_bindgen::{closure::Closure, JsCast};
use web_sys::{File, ProgressEvent, XmlHttpRequest};

/// How often an upload is tried again after a failure.
const RETRIES: usize = 3;

/// The sender that reports the end of an upload once.
type Finish = Rc<RefCell<Option<oneshot::Sender<Result<(), UploadError>>>>>;

/// Why an upload failed. The text is made when it is shown.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum UploadError {
    /// a browser api failed; the text is the one of the browser
    #[error("{0}")]
    Browser(Box<str>),
    #[error("Status {0}")]
    Status(u16),
    #[error("Netzwerkfehler")]
    Network,
    #[error("abgebrochen")]
    Aborted,
    #[error("Antwort nicht lesbar: {0}")]
    BadAnswer(Box<str>),
}

fn browser(error: wasm_bindgen::JsValue) -> UploadError {
    UploadError::Browser(format!("{error:?}").into())
}

#[derive(Debug, Clone, Deserialize)]
pub struct UploadResult {
    #[serde(rename = "fileId")]
    pub file_id: Box<str>,
    #[serde(rename = "byteCount")]
    pub byte_count: f64,
    /// missing if no album matches the time of the photo
    #[serde(rename = "suggestedAlbum")]
    pub suggested_album: Option<Box<str>>,
    /// the time of recording by which the server chose the album; missing for a file that the import does not take
    /// (the server did not keep it)
    #[serde(rename = "captureTime", default, deserialize_with = "instant")]
    pub capture_time: Option<f64>,
}

/// An `Instant` of the server: Jackson writes an ISO text, older settings a number (seconds with fraction). The
/// result is in milliseconds.
fn instant<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<f64>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Instant {
        Seconds(f64),
        Text(Box<str>),
    }
    match Option::<Instant>::deserialize(deserializer)? {
        None => Ok(None),
        Some(Instant::Seconds(seconds)) => Ok(Some(seconds * 1000.0)),
        Some(Instant::Text(text)) => chrono::DateTime::parse_from_rfc3339(&text)
            .map(|t| Some(t.timestamp_millis() as f64))
            .map_err(serde::de::Error::custom),
    }
}

/// Uploads the file, tries again up to three times. `progress` gets the bytes sent of the current try.
pub async fn upload(
    token: &str,
    name: &str,
    file: &File,
    progress: impl Fn(f64) + Clone + 'static,
) -> Result<UploadResult, UploadError> {
    let mut last = UploadError::Aborted;
    for _ in 0..=RETRIES {
        match upload_once(token, name, file, progress.clone()).await {
            Ok(result) => return Ok(result),
            Err(error) => last = error,
        }
    }
    Err(last)
}

async fn upload_once(
    token: &str,
    name: &str,
    file: &File,
    progress: impl Fn(f64) + 'static,
) -> Result<UploadResult, UploadError> {
    let request = XmlHttpRequest::new().map_err(browser)?;
    // absolute: the viewer serves the client below `/next/`, the rest api is at the root
    let url = format!("/rest/import/{}", String::from(js_sys::encode_uri_component(name)));
    request.open_with_async("POST", &url, true).map_err(browser)?;
    request
        .set_request_header("Authorization", &format!("Bearer {token}"))
        .map_err(browser)?;

    let (tx, rx) = oneshot::channel::<Result<(), UploadError>>();
    let tx = Rc::new(RefCell::new(Some(tx)));
    let finish = |tx: &Finish, result: Result<(), UploadError>| {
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
            finish(
                &tx,
                if (200..300).contains(&status) {
                    Ok(())
                } else {
                    Err(UploadError::Status(status))
                },
            );
        })
    };
    let on_error = {
        let tx = tx.clone();
        Closure::<dyn Fn()>::new(move || finish(&tx, Err(UploadError::Network)))
    };
    request.set_onload(Some(on_load.as_ref().unchecked_ref()));
    request.set_onerror(Some(on_error.as_ref().unchecked_ref()));
    request.set_onabort(Some(on_error.as_ref().unchecked_ref()));
    request.send_with_opt_blob(Some(file)).map_err(browser)?;

    rx.await.map_err(|_| UploadError::Aborted)??;
    let text = request.response_text().ok().flatten().unwrap_or_default();
    serde_json::from_str(&text).map_err(|e| UploadError::BadAnswer(e.to_string().into()))
}

#[cfg(test)]
mod tests {
    use super::UploadResult;

    #[test]
    fn reads_the_time_of_recording_as_text_or_number() {
        let text: UploadResult = serde_json::from_str(
            r#"{"fileId":"a","byteCount":3,"suggestedAlbum":null,"captureTime":"2025-09-20T08:42:01.5Z"}"#,
        )
        .unwrap();
        assert_eq!(text.capture_time, Some(1_758_357_721_500.0));
        assert_eq!(text.suggested_album, None);
        let number: UploadResult =
            serde_json::from_str(r#"{"fileId":"a","byteCount":3,"captureTime":1758357721.5}"#).unwrap();
        assert_eq!(number.capture_time, Some(1_758_357_721_500.0));
        let none: UploadResult = serde_json::from_str(r#"{"fileId":"a","byteCount":3,"captureTime":null}"#).unwrap();
        assert_eq!(none.capture_time, None);
    }
}
