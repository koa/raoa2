//! The file system access api of the browser (`showDirectoryPicker`, directory and file handles). web-sys offers it
//! only as unstable api, so the handles stay plain `JsValue`s and are called by name.

use js_sys::{Function, Object, Promise, Reflect};
use thiserror::Error;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::File;

/// Files with these endings are uploaded.
const UPLOAD_SUFFIXES: [&str; 5] = ["jpg", "nef", "ts", "mp4", "mkv"];

/// Why the file system of the browser could not be used. The text is made when it is shown.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum FsError {
    #[error("kein Fenster")]
    NoWindow,
    /// the message of the browser
    #[error("{0}")]
    Browser(Box<str>),
}

/// A file found in the chosen directory: its handle and the handle of the directory it is in.
pub struct FoundFile {
    pub file: JsValue,
    pub directory: JsValue,
    pub name: Box<str>,
}

pub fn supported() -> bool {
    web_sys::window().is_some_and(|w| Reflect::has(&w, &JsValue::from_str("showDirectoryPicker")).unwrap_or(false))
}

fn call(target: &JsValue, method: &str, args: &[JsValue]) -> Result<JsValue, JsValue> {
    let function: Function = Reflect::get(target, &JsValue::from_str(method))?.dyn_into()?;
    match args {
        [] => function.call0(target),
        [a] => function.call1(target, a),
        [a, b] => function.call2(target, a, b),
        _ => Err(JsValue::from_str("too many arguments")),
    }
}

async fn call_async(target: &JsValue, method: &str, args: &[JsValue]) -> Result<JsValue, JsValue> {
    JsFuture::from(Promise::resolve(&call(target, method, args)?)).await
}

fn get_string(target: &JsValue, key: &str) -> String {
    Reflect::get(target, &JsValue::from_str(key))
        .ok()
        .and_then(|v| v.as_string())
        .unwrap_or_default()
}

fn mode(mode: &str) -> JsValue {
    let options = Object::new();
    let _ = Reflect::set(&options, &JsValue::from_str("mode"), &JsValue::from_str(mode));
    options.into()
}

/// Lets the user choose a directory (to read: the import). `None` if the user cancelled.
pub async fn pick_directory() -> Result<Option<JsValue>, FsError> {
    pick(&[]).await
}

/// Lets the user choose a directory to write into (the browser asks for the right to change it at once).
/// `None` if the user cancelled.
pub async fn pick_directory_for_write() -> Result<Option<JsValue>, FsError> {
    pick(&[mode("readwrite")]).await
}

async fn pick(options: &[JsValue]) -> Result<Option<JsValue>, FsError> {
    let window = web_sys::window().ok_or(FsError::NoWindow)?;
    match call_async(&window, "showDirectoryPicker", options).await {
        Ok(handle) => Ok(Some(handle)),
        Err(error) if get_string(&error, "name") == "AbortError" => Ok(None),
        Err(error) => Err(describe(&error)),
    }
}

fn create_option(create: bool) -> JsValue {
    let options = Object::new();
    let _ = Reflect::set(&options, &JsValue::from_str("create"), &JsValue::from_bool(create));
    options.into()
}

/// The sub directory `name` of `directory`; with `create` it is made when it is missing, otherwise `None` is the answer.
pub async fn directory_handle(directory: &JsValue, name: &str, create: bool) -> Result<Option<JsValue>, FsError> {
    handle(directory, "getDirectoryHandle", name, create).await
}

/// The file `name` in `directory`; with `create` it is made when it is missing, otherwise `None` is the answer.
pub async fn file_handle(directory: &JsValue, name: &str, create: bool) -> Result<Option<JsValue>, FsError> {
    handle(directory, "getFileHandle", name, create).await
}

async fn handle(directory: &JsValue, method: &str, name: &str, create: bool) -> Result<Option<JsValue>, FsError> {
    match call_async(directory, method, &[JsValue::from_str(name), create_option(create)]).await {
        Ok(handle) => Ok(Some(handle)),
        Err(error) if !create && get_string(&error, "name") == "NotFoundError" => Ok(None),
        Err(error) => Err(describe(&error)),
    }
}

/// The size of the stored file in bytes.
pub async fn file_size(handle: &JsValue) -> Result<u64, FsError> {
    get_file(handle).await.map(|file| file.size() as u64)
}

/// A stream that writes into the file. The browser keeps the old content until the stream is closed, so a download that
/// breaks leaves no half file.
pub async fn create_writable(handle: &JsValue) -> Result<JsValue, FsError> {
    call_async(handle, "createWritable", &[])
        .await
        .map_err(|e| describe(&e))
}

/// Writes the body of a response (`ReadableStream`) into the stream and closes it. Nothing is held in memory.
pub async fn pipe_to(body: &JsValue, writable: &JsValue) -> Result<(), FsError> {
    call_async(body, "pipeTo", std::slice::from_ref(writable))
        .await
        .map(|_| ())
        .map_err(|e| describe(&e))
}

/// Gives up reading a body that is not needed.
pub async fn cancel_stream(body: &JsValue) {
    let _ = call_async(body, "cancel", &[]).await;
}

/// The body of a response as stream.
pub fn body_of(response: &web_sys::Response) -> Option<JsValue> {
    Reflect::get(response, &JsValue::from_str("body"))
        .ok()
        .filter(|b| !b.is_null() && !b.is_undefined())
}

/// Every file with an ending we upload, in the directory and below.
pub async fn collect_files(root: &JsValue) -> Result<Box<[FoundFile]>, FsError> {
    let mut found = Vec::new();
    let mut open = vec![root.clone()];
    while let Some(directory) = open.pop() {
        let iterator = call(&directory, "values", &[]).map_err(|e| describe(&e))?;
        loop {
            let step = call_async(&iterator, "next", &[]).await.map_err(|e| describe(&e))?;
            if Reflect::get(&step, &JsValue::from_str("done"))
                .ok()
                .and_then(|d| d.as_bool())
                .unwrap_or(true)
            {
                break;
            }
            let Ok(entry) = Reflect::get(&step, &JsValue::from_str("value")) else {
                continue;
            };
            let name = get_string(&entry, "name");
            match get_string(&entry, "kind").as_str() {
                "directory" => open.push(entry),
                "file" => {
                    let suffix = name
                        .rsplit_once('.')
                        .filter(|(stem, _)| !stem.is_empty())
                        .map(|(_, s)| s.to_lowercase());
                    if suffix.is_some_and(|s| UPLOAD_SUFFIXES.contains(&s.as_str())) {
                        found.push(FoundFile {
                            file: entry,
                            directory: directory.clone(),
                            name: name.into(),
                        });
                    }
                }
                _ => {}
            }
        }
    }
    Ok(found.into())
}

pub async fn get_file(handle: &JsValue) -> Result<File, FsError> {
    call_async(handle, "getFile", &[])
        .await
        .and_then(|f| f.dyn_into::<File>())
        .map_err(|e| describe(&e))
}

/// Whether the browser still lets us read the directory without asking again.
pub async fn can_read(directory: &JsValue) -> bool {
    call_async(directory, "queryPermission", &[mode("read")])
        .await
        .is_ok_and(|state| state.as_string().as_deref() == Some("granted"))
}

/// Asks for the right to delete files in the directory (shows a question of the browser).
pub async fn request_write(directory: &JsValue) -> bool {
    call_async(directory, "requestPermission", &[mode("readwrite")])
        .await
        .is_ok_and(|state| state.as_string().as_deref() == Some("granted"))
}

/// Deletes a file from its directory. A file that is gone already counts as deleted.
pub async fn remove_entry(directory: &JsValue, name: &str) -> Result<(), FsError> {
    match call_async(directory, "removeEntry", &[JsValue::from_str(name)]).await {
        Ok(_) => Ok(()),
        Err(error) if get_string(&error, "name") == "NotFoundError" => Ok(()),
        Err(error) => Err(describe(&error)),
    }
}

pub(crate) fn describe(error: &JsValue) -> FsError {
    let message = get_string(error, "message");
    FsError::Browser(if message.is_empty() {
        format!("{error:?}").into()
    } else {
        message.into()
    })
}
