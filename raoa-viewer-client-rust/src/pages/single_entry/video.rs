//! Plays the converted video of an entry. The video tag cannot send an authorization header, so the server gives
//! a signed link (`videoStreamUri`) that carries expiry and signature.

use crate::{
    data::{
        server_api::graphql::model::{video_stream_uri, VideoStreamUri},
        storage::AlbumEntry,
        DataAccess,
    },
    components::image::Image,
};
use gloo::file::{Blob, ObjectUrl};
use patternfly_yew::prelude::{Alert, AlertType, Button, ButtonVariant};
use crate::data::DataAccessError;
use std::rc::Rc;
use yew::{function_component, Event, html, platform::spawn_local, use_context, use_effect_with, use_state, Callback, Html, Properties};

#[derive(Properties, PartialEq)]
pub struct VideoProps {
    pub entry: AlbumEntry,
}

enum State {
    /// the still image with the play button
    Still,
    Loading,
    Playing(Box<str>),
    /// the signed link did not work (for example another server instance does not know the key): the file loaded
    /// with the normal sign-in
    Downloaded(Rc<ObjectUrl>),
    Failed(VideoError),
}

/// Why the video does not play. The text is made when it is shown.
#[derive(Debug, thiserror::Error)]
enum VideoError {
    #[error("Das Video ist noch nicht umgewandelt.")]
    NotConverted,
    #[error("{0}")]
    Link(DataAccessError),
    #[error("Das Video kann nicht geladen werden: {0}")]
    Download(DataAccessError),
}

/// The still image of the video; "Abspielen" loads the link and switches to the video tag.
#[function_component(Video)]
pub fn video(props: &VideoProps) -> Html {
    let access = use_context::<Rc<DataAccess>>();
    let state = use_state(|| State::Still);
    {
        // another entry: back to the still image
        let state = state.clone();
        use_effect_with(props.entry.entry_id.clone(), move |_| {
            state.set(State::Still);
        });
    }
    let play = {
        let state = state.clone();
        let entry = props.entry.clone();
        Callback::from(move |_| {
            let Some(access) = access.clone() else {
                return;
            };
            state.set(State::Loading);
            let (state, entry) = (state.clone(), entry.clone());
            spawn_local(async move {
                // the largest size the server converts; the browser scales it
                let max_length = 1600;
                let result = access
                    .graphql::<VideoStreamUri>(video_stream_uri::Variables {
                        album_id: entry.album_id().to_string(),
                        entry_id: entry.entry_id.to_string(),
                        max_length,
                    })
                    .await;
                match result.map(|d| d.album_by_id.and_then(|a| a.album_entry).and_then(|e| e.video_stream_uri)) {
                    Ok(Some(uri)) => state.set(State::Playing(relative(&uri))),
                    Ok(None) => state.set(State::Failed(VideoError::NotConverted)),
                    Err(e) => state.set(State::Failed(VideoError::Link(e))),
                }
            });
        })
    };
    // the video tag could not load the link: fetch the file with the authorization header instead
    let fallback = {
        let state = state.clone();
        let entry = props.entry.clone();
        let access = use_context::<Rc<DataAccess>>();
        Callback::from(move |_: Event| {
            let Some(access) = access.clone() else {
                return;
            };
            if !matches!(&*state, State::Playing(_)) {
                return;
            }
            state.set(State::Loading);
            let (state, entry) = (state.clone(), entry.clone());
            spawn_local(async move {
                match access.download_blob(&entry, 1600).await {
                    Ok(blob) => state.set(State::Downloaded(Rc::new(ObjectUrl::from(Blob::from(blob))))),
                    Err(e) => state.set(State::Failed(VideoError::Download(e))),
                }
            });
        })
    };
    match &*state {
        State::Playing(src) => html! {
            <video class="entry-video swiper-no-swiping" controls=true autoplay=true src={src.to_string()} onerror={fallback}></video>
        },
        State::Downloaded(url) => html! {
            <video class="entry-video swiper-no-swiping" controls=true autoplay=true src={String::from(&***url)}></video>
        },
        other => html! {
            <div class="entry-video-still">
                <Image entry={props.entry.clone()}/>
                <div class="entry-video-play">
                    <Button variant={ButtonVariant::Primary} onclick={play}
                        disabled={matches!(other, State::Loading)}
                        label={if matches!(other, State::Loading) { "Lade …" } else { "Abspielen" }}/>
                    if let State::Failed(text) = other {
                        <Alert inline=true r#type={AlertType::Danger} title={text.to_string()}/>
                    }
                </div>
            </div>
        },
    }
}

/// Only path and query: the server may not know the scheme and host that the browser sees.
fn relative(uri: &str) -> Box<str> {
    match url::Url::parse(uri) {
        Ok(url) => match url.query() {
            Some(query) => format!("{}?{query}", url.path()).into(),
            None => url.path().into(),
        },
        Err(_) => uri.into(),
    }
}
