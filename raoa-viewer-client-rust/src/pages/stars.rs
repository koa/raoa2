//! "Meine Sterne": the photos that the signed-in person starred in one year, over all albums (`starredEntries`).
//! A photo opens the single view in its album with the filter `star=true`, so the arrows go through the stars there.
use crate::{
    components::admin::{loading, AdminContext},
    data::{storage::AlbumEntry, DataAccessError, StarredAlbum},
    pages::{
        app::{params::FilterParams, routing::AppRoute},
        single_album::{
            layout::{Item, Layout, DEFAULT_ZOOM, ZOOM_RATIOS},
            ImageRow, ZOOM_KEY,
        },
    },
};
use chrono::{Datelike, Local};
use gloo::storage::{LocalStorage, Storage};
use patternfly_yew::prelude::{Button, ButtonVariant};
use std::rc::Rc;
use yew::{html, Component, Context, Html, Properties};
use yew_nested_router::components::Link;

#[derive(Properties, PartialEq)]
pub struct StarsProps {
    /// `None`: the current year
    pub year: Option<i32>,
}

pub struct Stars {
    context: AdminContext,
    year: i32,
    /// a later answer replaces an earlier one only if it belongs to the shown year
    state: Option<Result<Rc<[StarredAlbum]>, DataAccessError>>,
    row_ratio: f64,
}

pub enum StarsMessage {
    Loaded(i32, Result<Box<[StarredAlbum]>, DataAccessError>),
    Show(i32),
}

fn year_of(props: &StarsProps) -> i32 {
    props.year.unwrap_or_else(|| Local::now().year())
}

/// The filter of the links: the single view and the grid of an album show only the stars.
fn only_stars() -> FilterParams {
    FilterParams {
        starred: Some(true),
        ..FilterParams::default()
    }
}

impl Stars {
    fn load(&self, ctx: &Context<Self>) {
        if let Some(access) = self.context.access() {
            let year = self.year;
            ctx.link()
                .send_future(async move { StarsMessage::Loaded(year, access.fetch_starred(year).await) });
        }
    }

    fn album(&self, album: &StarredAlbum) -> Html {
        let layout = Layout::continuous(&album.entries, self.row_ratio);
        let count = album.entries.len();
        let rows = layout.items().iter().filter_map(|item| match item {
            Item::Header(..) => None,
            Item::Row { start, end, height } => {
                let images: Rc<[AlbumEntry]> = album.entries[*start..*end].into();
                let key = images[0].entry_id.to_string();
                Some(html! {<li {key}><ImageRow {images} height={*height} filter={only_stars()}/></li>})
            }
        });
        html! {
            <section class="stars-album" key={album.album_id.to_string()}>
                <h2 class="stars-album-title">
                    <Link<AppRoute> to={AppRoute::album(album.album_id.to_string(), only_stars())}>{album.name.to_string()}</Link<AppRoute>>
                    <span class="stars-count">{format!(" · {count} {}", if count == 1 { "Medium" } else { "Medien" })}</span>
                </h2>
                <ol class="image-blocks">{for rows}</ol>
            </section>
        }
    }
}

impl Component for Stars {
    type Message = StarsMessage;
    type Properties = StarsProps;

    fn create(ctx: &Context<Self>) -> Self {
        let zoom = LocalStorage::get::<usize>(ZOOM_KEY)
            .ok()
            .filter(|z| *z < ZOOM_RATIOS.len())
            .unwrap_or(DEFAULT_ZOOM);
        let stars = Self {
            context: AdminContext::new(ctx.link()),
            year: year_of(ctx.props()),
            state: None,
            row_ratio: ZOOM_RATIOS[zoom],
        };
        stars.load(ctx);
        stars
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            StarsMessage::Loaded(year, result) => {
                if year != self.year {
                    return false;
                }
                self.state = Some(result.map(Rc::from));
                true
            }
            StarsMessage::Show(year) => {
                self.context.navigate(AppRoute::Stars { year: Some(year) });
                false
            }
        }
    }

    fn changed(&mut self, ctx: &Context<Self>, _old_props: &Self::Properties) -> bool {
        let year = year_of(ctx.props());
        if year == self.year {
            return false;
        }
        self.year = year;
        self.state = None;
        self.load(ctx);
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let year = self.year;
        let previous = ctx.link().callback(move |_| StarsMessage::Show(year - 1));
        let next = ctx.link().callback(move |_| StarsMessage::Show(year + 1));
        let content = match &self.state {
            None => loading("Lade die Sterne …"),
            Some(Err(error)) => error.render_error_message(),
            Some(Ok(albums)) if albums.is_empty() => html! {
                <p class="stars-empty">{format!("Du hast {year} noch keinem Foto einen Stern gegeben. Einen Stern setzt du in der Einzelansicht (Taste S) oder für mehrere Fotos mit \u{201e}Auswählen\u{201c} im Album.")}</p>
            },
            Some(Ok(albums)) => {
                let count: usize = albums.iter().map(|a| a.entries.len()).sum();
                html! {
                    <>
                        <p class="stars-summary">{format!("{count} {} in {} {}", if count == 1 { "Medium" } else { "Medien" }, albums.len(), if albums.len() == 1 { "Album" } else { "Alben" })}</p>
                        {for albums.iter().map(|album| self.album(album))}
                    </>
                }
            }
        };
        html! {
            <div class="stars-page">
                <div class="stars-years">
                    <Button variant={ButtonVariant::Secondary} onclick={previous} aria_label={format!("Sterne {}", year - 1)}>{format!("\u{2039} {}", year - 1)}</Button>
                    <h1 class="stars-year">{format!("Meine Sterne {year}")}</h1>
                    <Button variant={ButtonVariant::Secondary} onclick={next} aria_label={format!("Sterne {}", year + 1)}>{format!("{} \u{203a}", year + 1)}</Button>
                </div>
                {content}
            </div>
        }
    }
}
