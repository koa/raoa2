//! Download of the originals of an album or of a selection. Three ways, all with the originals:
//! - into a directory of this device (file system access api, Chromium): every file is streamed from the server into
//!   its file, nothing is held in memory, a file that is there with the same size is skipped, so a broken download goes on
//!   where it stopped;
//! - as one zip (`post_zip`): a form post to the server with a ticket, the browser saves the answer as a stream;
//! - for a whole album as `git clone` (`clone_command`), with a temporary password.

use crate::{
    data::{
        server_api::{
            self, fetch_blob,
            graphql::model::{
                download_ticket, sync_create_password, sync_tokens, DownloadTicket, SyncCreatePassword, SyncTokens,
            },
        },
        storage::AlbumEntry,
        DataAccess, DataAccessError,
    },
    pages::sync::script::{base_url, quote},
    utils::fs::{self, FsError},
};
use std::rc::Rc;
use thiserror::Error;
use wasm_bindgen::JsValue;
use yew::platform::time::sleep;

/// How often a file is tried before it counts as failed.
const ATTEMPTS: u32 = 3;
/// How long the temporary password of a `git clone` command is valid (seconds; a normal user may have two hours at most).
const CLONE_PASSWORD_SECONDS: i64 = 3600;

/// Why a download did not work. The text is made when it is shown.
#[derive(Debug, Error)]
pub enum DownloadError {
    #[error("{0}")]
    Data(#[from] DataAccessError),
    #[error("{0}")]
    Files(#[from] FsError),
    #[error("Der Server antwortet mit dem Status {0}")]
    Status(u16),
    #[error("Netzwerkfehler: {0}")]
    Network(Box<str>),
    #[error("Fehler im Browser: {0}")]
    Browser(Box<str>),
    #[error("Das Album ist dem Server nicht bekannt")]
    NoAlbum,
    #[error("Die Antwort des Servers hat keinen Inhalt")]
    NoBody,
    #[error("Der Dateiname „{0}“ ist nicht erlaubt")]
    BadName(Box<str>),
}

impl From<server_api::Error> for DownloadError {
    fn from(error: server_api::Error) -> Self {
        match error {
            server_api::Error::Status(code) => DownloadError::Status(code),
            other => DownloadError::Network(other.to_string().into()),
        }
    }
}

/// One file to download.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub entry_id: Box<str>,
    /// the name in the album, also the path in the directory
    pub name: Box<str>,
}

impl From<&AlbumEntry> for Item {
    fn from(entry: &AlbumEntry) -> Self {
        Item {
            entry_id: entry.entry_id.clone(),
            name: entry.name.clone(),
        }
    }
}

/// How far the download into a directory is.
#[derive(Clone, Debug, Default)]
pub struct Progress {
    pub total: usize,
    /// written
    pub saved: usize,
    /// there already with the same size
    pub skipped: usize,
    pub bytes: u64,
    pub failed: Vec<(Box<str>, Rc<DownloadError>)>,
}

impl Progress {
    pub fn done(&self) -> usize {
        self.saved + self.skipped + self.failed.len()
    }
}

/// The proof for the form post of the zip: valid for ten minutes.
#[derive(Clone, Debug, PartialEq)]
pub struct Ticket {
    pub uri: Box<str>,
    pub exp: i64,
    pub sig: Box<str>,
}

pub async fn ticket(access: &DataAccess, album_id: &str) -> Result<Ticket, DownloadError> {
    let ticket = access
        .graphql::<DownloadTicket>(download_ticket::Variables {
            album_id: album_id.to_string(),
        })
        .await?
        .album_by_id
        .ok_or(DownloadError::NoAlbum)?
        .download_ticket;
    Ok(Ticket {
        uri: ticket.uri.into(),
        exp: ticket.exp,
        sig: ticket.sig.into(),
    })
}

/// The parts of the name that are directories and the name of the file. Names with `..` or without a file name are refused:
/// the browser would refuse them too, but the message would not say which file it was.
fn split_name(name: &str) -> Result<(Vec<&str>, &str), DownloadError> {
    let parts: Vec<&str> = name.split('/').filter(|p| !p.is_empty()).collect();
    match parts.split_last() {
        Some((file, directories)) if !parts.iter().any(|p| *p == "." || *p == "..") => Ok((directories.to_vec(), file)),
        _ => Err(DownloadError::BadName(name.into())),
    }
}

enum Saved {
    Written(u64),
    Skipped,
}

async fn save_one(token: &str, directory: &JsValue, album_id: &str, item: &Item) -> Result<Saved, DownloadError> {
    let (directories, file_name) = split_name(&item.name)?;
    let response = fetch_blob(token, &server_api::original_url(album_id, &item.entry_id)).await?;
    let length = response
        .headers()
        .get("content-length")
        .ok()
        .flatten()
        .and_then(|v| v.parse::<u64>().ok());
    let body = fs::body_of(&response).ok_or(DownloadError::NoBody)?;
    let mut target = directory.clone();
    for name in directories {
        target = fs::directory_handle(&target, name, true)
            .await?
            .ok_or_else(|| DownloadError::BadName(item.name.clone()))?;
    }
    if let (Some(existing), Some(length)) = (fs::file_handle(&target, file_name, false).await?, length) {
        if fs::file_size(&existing).await? == length {
            fs::cancel_stream(&body).await;
            return Ok(Saved::Skipped);
        }
    }
    let handle = fs::file_handle(&target, file_name, true)
        .await?
        .ok_or_else(|| DownloadError::BadName(item.name.clone()))?;
    let writable = fs::create_writable(&handle).await?;
    fs::pipe_to(&body, &writable).await?;
    Ok(Saved::Written(length.unwrap_or(0)))
}

/// A refusal (401, 403, 404) or a bad name stays the same when asked again; a network error or a server error may pass.
fn worth_retrying(error: &DownloadError) -> bool {
    match error {
        DownloadError::BadName(_) => false,
        DownloadError::Status(code) => *code >= 500 || *code == 408 || *code == 429,
        _ => true,
    }
}

/// Writes the originals of the items into `directory` (a handle with the right to write). A file that fails is tried again
/// and then listed in the result; the others go on. `on_progress` is called after every file.
pub async fn save_to_directory(
    access: &DataAccess,
    directory: &JsValue,
    album_id: &str,
    items: &[Item],
    on_progress: impl Fn(&Progress),
) -> Result<Progress, DownloadError> {
    let mut progress = Progress {
        total: items.len(),
        ..Progress::default()
    };
    on_progress(&progress);
    for item in items {
        let mut attempt = 0;
        let outcome = loop {
            attempt += 1;
            // the token is asked for every file: it may have been renewed during a long download
            let token = access.bearer_token().await.ok_or(DataAccessError::NotSignedIn)?;
            match save_one(&token, directory, album_id, item).await {
                Err(error) if attempt < ATTEMPTS && worth_retrying(&error) => {
                    sleep(std::time::Duration::from_secs(u64::from(attempt))).await;
                }
                outcome => break outcome,
            }
        };
        match outcome {
            Ok(Saved::Written(bytes)) => {
                progress.saved += 1;
                progress.bytes += bytes;
            }
            Ok(Saved::Skipped) => progress.skipped += 1,
            Err(error) => progress.failed.push((item.name.clone(), Rc::new(error))),
        }
        on_progress(&progress);
    }
    Ok(progress)
}

/// Sends the form that makes the browser save the zip of the originals. `entry_ids` empty = the whole album. The answer is a
/// download (`Content-Disposition: attachment`), the page stays where it is.
pub fn post_zip(ticket: &Ticket, entry_ids: &[Box<str>]) -> Result<(), DownloadError> {
    let browser = |e: JsValue| DownloadError::Browser(format!("{e:?}").into());
    let document = web_sys::window()
        .and_then(|w| w.document())
        .ok_or_else(|| DownloadError::Browser("kein Dokument".into()))?;
    let form = document.create_element("form").map_err(browser)?;
    form.set_attribute("method", "post").map_err(browser)?;
    form.set_attribute("action", &ticket.uri).map_err(browser)?;
    form.set_attribute("enctype", "application/x-www-form-urlencoded")
        .map_err(browser)?;
    form.set_attribute("style", "display:none").map_err(browser)?;
    let ids = entry_ids.join(",");
    for (name, value) in [
        ("exp", ticket.exp.to_string()),
        ("sig", ticket.sig.to_string()),
        ("entries", ids),
    ] {
        if name == "entries" && value.is_empty() {
            continue;
        }
        let input = document.create_element("input").map_err(browser)?;
        input.set_attribute("type", "hidden").map_err(browser)?;
        input.set_attribute("name", name).map_err(browser)?;
        input.set_attribute("value", &value).map_err(browser)?;
        form.append_child(&input).map_err(browser)?;
    }
    let body = document
        .body()
        .ok_or_else(|| DownloadError::Browser("kein Dokument".into()))?;
    body.append_child(&form).map_err(browser)?;
    let submit = js_sys::Reflect::get(&form, &JsValue::from_str("submit")).map_err(browser)?;
    let result = js_sys::Function::from(submit).call0(&form).map_err(browser);
    // the browser has taken the form with the click, it can go
    form.remove();
    result.map(|_| ())
}

/// The command that copies the album with its history and its working files: `--branch master` because old repositories point
/// their `HEAD` to a branch that does not exist and would check out nothing. The password is only valid for an hour and only
/// made for this command.
pub async fn clone_command(
    access: &DataAccess,
    album_id: &str,
    album_name: &str,
) -> Result<(String, i64), DownloadError> {
    let password = access
        .graphql::<SyncCreatePassword>(sync_create_password::Variables {
            duration: Some(CLONE_PASSWORD_SECONDS),
            title: format!(
                "git clone {album_name} {}",
                chrono::Local::now().format("%Y-%m-%d %H:%M:%S")
            ),
        })
        .await?
        .create_temporary_password
        .ok_or(DataAccessError::NoSyncPassword)?;
    let user = access
        .graphql::<SyncTokens>(sync_tokens::Variables {})
        .await?
        .current_user
        .ok_or(DataAccessError::NotSignedIn)?
        .id;
    let origin = web_sys::window()
        .and_then(|w| w.location().origin().ok())
        .ok_or(DataAccessError::UnknownOrigin)?;
    let base = base_url(&origin, &user, &password.password).map_err(DataAccessError::Address)?;
    let command = format!(
        "git clone --branch master {} {}",
        quote(&format!("{base}/{album_id}")),
        quote(album_name)
    );
    Ok((command, password.valid_until.as_ref().timestamp_millis()))
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn names_with_directories() {
        assert_eq!(split_name("IMG_1.jpg").unwrap(), (vec![], "IMG_1.jpg"));
        assert_eq!(split_name("Tag 1/IMG_1.jpg").unwrap(), (vec!["Tag 1"], "IMG_1.jpg"));
        assert_eq!(split_name("/a//b/c.jpg").unwrap(), (vec!["a", "b"], "c.jpg"));
    }

    #[test]
    fn dangerous_names_are_refused() {
        for name in ["", "/", "../x.jpg", "a/../x.jpg", "./x.jpg"] {
            assert!(matches!(split_name(name), Err(DownloadError::BadName(_))), "{name}");
        }
    }
}
