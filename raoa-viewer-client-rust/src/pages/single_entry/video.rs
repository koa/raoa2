//! Plays the converted video of an entry. The video tag cannot send an authorization header, so the server gives
//! a signed link (`videoStreamUri`) that carries expiry and signature.

use crate::data::DataAccessError;
use crate::{
    components::image::Image,
    data::{
        server_api::graphql::model::{video_stream_uri, VideoStreamUri},
        storage::AlbumEntry,
        DataAccess,
    },
};
use gloo::file::{Blob, ObjectUrl};
use patternfly_yew::prelude::{Alert, AlertType, Button, ButtonVariant};
use std::rc::Rc;
use yew::{html, Callback, Component, Context, ContextHandle, Event, Html, Properties};

#[derive(Properties, PartialEq)]
pub struct VideoProps {
    pub entry: AlbumEntry,
}

pub enum State {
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
pub enum VideoError {
    #[error("Das Video ist noch nicht umgewandelt.")]
    NotConverted,
    #[error("{0}")]
    Link(DataAccessError),
    #[error("Das Video kann nicht geladen werden: {0}")]
    Download(DataAccessError),
}

pub enum VideoMessage {
    /// "Abspielen" was pressed
    Play,
    /// the video tag could not load the link
    Fallback,
    State(State),
}

/// The still image of the video; "Abspielen" loads the link and switches to the video tag.
pub struct Video {
    access: Option<Rc<DataAccess>>,
    _access: Option<ContextHandle<Rc<DataAccess>>>,
    state: State,
}

impl Component for Video {
    type Message = VideoMessage;
    type Properties = VideoProps;

    fn create(ctx: &Context<Self>) -> Self {
        let (access, handle) = match ctx.link().context::<Rc<DataAccess>>(Callback::noop()) {
            Some((access, handle)) => (Some(access), Some(handle)),
            None => (None, None),
        };
        Self {
            access,
            _access: handle,
            state: State::Still,
        }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            VideoMessage::Play => {
                let Some(access) = self.access.clone() else {
                    return false;
                };
                self.state = State::Loading;
                let entry = ctx.props().entry.clone();
                ctx.link().send_future(async move {
                    // the largest size the server converts; the browser scales it
                    let max_length = 1600;
                    let result = access
                        .graphql::<VideoStreamUri>(video_stream_uri::Variables {
                            album_id: entry.album_id().to_string(),
                            entry_id: entry.entry_id.to_string(),
                            max_length,
                        })
                        .await;
                    VideoMessage::State(
                        match result.map(|d| {
                            d.album_by_id
                                .and_then(|a| a.album_entry)
                                .and_then(|e| e.video_stream_uri)
                        }) {
                            Ok(Some(uri)) => State::Playing(relative(&uri)),
                            Ok(None) => State::Failed(VideoError::NotConverted),
                            Err(e) => State::Failed(VideoError::Link(e)),
                        },
                    )
                });
                true
            }
            VideoMessage::Fallback => {
                let Some(access) = self.access.clone() else {
                    return false;
                };
                if !matches!(self.state, State::Playing(_)) {
                    return false;
                }
                self.state = State::Loading;
                let entry = ctx.props().entry.clone();
                ctx.link().send_future(async move {
                    VideoMessage::State(match access.download_blob(&entry, 1600).await {
                        Ok(blob) => State::Downloaded(Rc::new(ObjectUrl::from(Blob::from(blob)))),
                        Err(e) => State::Failed(VideoError::Download(e)),
                    })
                });
                true
            }
            VideoMessage::State(state) => {
                self.state = state;
                true
            }
        }
    }

    fn changed(&mut self, ctx: &Context<Self>, old_props: &Self::Properties) -> bool {
        // another entry: back to the still image
        if ctx.props().entry.entry_id != old_props.entry.entry_id {
            self.state = State::Still;
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        match &self.state {
            State::Playing(src) => html! {
                <video class="entry-video swiper-no-swiping" controls=true autoplay=true src={src.to_string()}
                    onerror={ctx.link().callback(|_: Event| VideoMessage::Fallback)}></video>
            },
            State::Downloaded(url) => html! {
                <video class="entry-video swiper-no-swiping" controls=true autoplay=true src={String::from(&***url)}></video>
            },
            other => html! {
                <div class="entry-video-still">
                    <Image entry={ctx.props().entry.clone()}/>
                    <div class="entry-video-play">
                        <Button variant={ButtonVariant::Primary} onclick={ctx.link().callback(|_| VideoMessage::Play)}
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
