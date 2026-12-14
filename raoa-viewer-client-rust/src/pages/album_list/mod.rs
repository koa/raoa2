use std::rc::Rc;

use log::error;
use patternfly_yew::prelude::{Card, CardBody, CardTitle, Gallery, Progress, SearchInput, Spinner, Stack};
use tokio_stream::StreamExt;
use yew::{html, html::Scope, platform::spawn_local, Callback, Component, Context, Html, Properties};
use yew_nested_router::{components::Link, prelude::RouterContext};

use crate::{
    components::image::Image,
    data::{storage::AlbumDetails, DataAccess, DataAccessError, DataFetchMessage},
    error::FrontendError,
    pages::app::routing::AppRoute,
};

#[derive(PartialEq, Properties, Debug, Default)]
pub struct AlbumListProps {
    /// the search text (`q` in the address)
    #[prop_or_default]
    pub search: Option<String>,
}

#[derive(Debug, Default)]
pub struct AlbumList {
    albums: Box<[AlbumDetails]>,
    processing: ProcessingState,
}
#[derive(Debug)]
pub enum AlbumListMessage {
    AlbumList(Box<[AlbumDetails]>),
    UpdateProgress(f64),
    StartProgress,
    DataError(DataAccessError),
}

#[derive(Debug, Default)]
pub enum ProcessingState {
    #[default]
    None,
    FetchingInfinite,
    Progress(f64),
    Error(DataAccessError),
}

impl Component for AlbumList {
    type Message = AlbumListMessage;
    type Properties = AlbumListProps;

    fn create(ctx: &Context<Self>) -> Self {
        Default::default()
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            AlbumListMessage::AlbumList(mut response) => {
                response.sort_by(|a, b| a.timestamp().cmp(&b.timestamp()).reverse());
                self.albums = response;
                self.processing = ProcessingState::None;
                true
            }
            AlbumListMessage::UpdateProgress(v) => {
                self.processing = ProcessingState::Progress(v);
                true
            }
            AlbumListMessage::StartProgress => {
                self.processing = ProcessingState::FetchingInfinite;
                true
            }
            AlbumListMessage::DataError(error) => {
                self.processing = ProcessingState::Error(error);
                true
            }
        }
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let indicator = match &self.processing {
            ProcessingState::None => html! {},
            ProcessingState::FetchingInfinite => html! {<Spinner/>},
            ProcessingState::Progress(value) => {
                html! {<Progress description="Lade Album Daten" {value}/>}
            }
            ProcessingState::Error(error) => error.render_error_message(),
        };
        let search = ctx.props().search.clone().unwrap_or_default();
        let onchange = {
            let router = ctx.link().context::<RouterContext<AppRoute>>(Callback::from(|_| {})).map(|(c, _)| c);
            Callback::from(move |text: String| {
                if let Some(router) = router.clone() {
                    let search = Some(text).filter(|t| !t.is_empty());
                    router.replace(AppRoute::Albums { search, only_offline: None });
                }
            })
        };
        let needle = search.to_lowercase();
        let albums: Vec<&AlbumDetails> = self
            .albums
            .iter()
            .filter(|album| needle.is_empty() || album.name().to_lowercase().contains(&needle))
            .collect();
        let empty = (albums.is_empty() && matches!(self.processing, ProcessingState::None))
            .then(|| html! {<p>{"Kein Album gefunden."}</p>});
        html! {
            <div class="pf-v6-u-p-md"><Stack gutter=true>
                <div class="album-search"><SearchInput value={search} {onchange} placeholder="Album suchen"/></div>
                {indicator}
                <Gallery gutter=true>
                    {for albums.into_iter().map(|album| {
                        let meta = [
                            album.timestamp().map(|t| crate::utils::locale::date(t.as_ref().timestamp_millis())),
                            Some(format!("{} Medien", album.entry_count())),
                        ]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join(" · ");
                        let to = AppRoute::album(album.id.to_string(), Default::default());
                        let cover = album.title_image.as_ref().map(|entry| {
                            let entry = entry.clone();
                            html!(<div class="album-cover"><Image {entry} rendered=true/></div>)
                        });
                        html! {
                            <Link<AppRoute> {to} class="album-link">
                                <Card full_height=true>
                                    {cover}
                                    <CardTitle>{album.name()}</CardTitle>
                                    <CardBody>{meta}</CardBody>
                                </Card>
                            </Link<AppRoute>>
                        }
                    })}
                </Gallery>
                {empty}
            </Stack></div>
        }
    }

    fn rendered(&mut self, ctx: &Context<Self>, first_render: bool) {
        if first_render {
            let scope = ctx.link().clone();
            spawn_local(async move {
                scope.send_message(AlbumListMessage::StartProgress);
                if let Err(e) = fetch_albums(&scope).await {
                    error!("Cannot get album list: {e}");
                }
            });
        }
    }
}
async fn fetch_albums(scope: &Scope<AlbumList>) -> Result<(), FrontendError> {
    let (access, _) = scope
        .context::<Rc<DataAccess>>(Default::default())
        .expect("Context missing");
    let mut album_stream = access.fetch_albums_interactive();
    while let Some(msg) = album_stream.next().await {
        match msg {
            DataFetchMessage::Data(data) => {
                scope.send_message(AlbumListMessage::AlbumList(data));
            }
            DataFetchMessage::Progress(p) => {
                scope.send_message(AlbumListMessage::UpdateProgress(p))
            }
            DataFetchMessage::Error(error) => {
                scope.send_message(AlbumListMessage::DataError(error));
            }
        }
    }
    Ok(())
}
