#![allow(clippy::type_complexity)] // the code that `#[derive(Target)]` writes for the optional query parameters
use crate::{
    cast::Cast,
    components::{album_header::AlbumHeader, entry_header::EntryHeader, page_header::PageHeader},
    pages::app::{
        auth_callback::AuthCallback,
        params::{FilterParams, IdList},
    },
    pages::{
        admin::{
            album_manage::AlbumManage,
            groups::{GroupEdit, GroupList},
            manage::Manage,
            overview::Overview,
            peers::PeerList,
            requests::Requests,
            users::{UserEdit, UserList},
        },
        album_list::AlbumList,
        fnch::{Competition, Day, Startlist},
        import::Import,
        presentation::Presentation,
        results::AlbumResults,
        single_album::SingleAlbum,
        single_entry::SingleEntry,
        stars::Stars,
        sync::Sync,
    },
};
use yew::{html, Html};
use yew_nested_router::{prelude::Target as _, Target};

/// All pages. The paths are free to differ from the classic client (see docs/routing-next.md).
#[derive(Clone, Debug, PartialEq, Eq, Target)]
pub enum AppRoute {
    /// `/`, shown as the album list
    #[target(index)]
    Home,
    /// `/albums`
    #[target(rename = "albums")]
    Albums {
        #[target(query = "q")]
        search: Option<String>,
        #[target(query = "offline")]
        only_offline: Option<bool>,
    },
    /// `/albums/:id/...`
    #[target(rename = "albums")]
    Album {
        id: String,
        #[target(nested)]
        view: AlbumRoute,
    },
    Overview,
    Admin {
        #[target(nested)]
        page: AdminRoute,
    },
    Import,
    Sync,
    Presentation,
    /// `/cast`: the presentation on a Chromecast
    Cast,
    /// `/stars?year=`: the photos that the signed-in person starred in a year (default: the current one)
    Stars {
        #[target(query = "year")]
        year: Option<i32>,
    },
    /// `/fnch/:event/…`: start lists of a competition of Swiss Equestrian
    Fnch {
        event: String,
        #[target(nested)]
        page: FnchRoute,
    },
    /// Return of a provider that signs in with a redirect; Google signs in without leaving the page.
    Auth {
        #[target(nested)]
        step: AuthRoute,
    },
}
#[derive(Debug, Clone, PartialEq, Eq, Target)]
pub enum AuthRoute {
    /// `/auth/callback/:provider?code=…&state=…`, the address to register at the provider
    Callback {
        provider: String,
        #[target(query = "code")]
        code: Option<String>,
        #[target(query = "state")]
        state: Option<String>,
        #[target(query = "error")]
        error: Option<String>,
    },
}
#[derive(Debug, Clone, PartialEq, Eq, Target)]
pub enum AlbumRoute {
    #[target(index)]
    Grid {
        #[target(params)]
        filter: FilterParams,
        #[target(query = "select")]
        select: Option<IdList>,
        /// The entry the grid scrolls to when it opens (the one that was shown in the single view).
        #[target(query = "focus")]
        focus: Option<String>,
    },
    #[target(rename = "entry")]
    Entry {
        id: String,
        #[target(params)]
        filter: FilterParams,
        #[target(query = "info")]
        info: Option<bool>,
    },
    Manage,
    /// `/albums/:id/results?class=…`: results of a driving competition (timescoring)
    #[target(rename = "results")]
    Results {
        #[target(query = "class")]
        class: Option<String>,
    },
}
#[derive(Debug, Clone, PartialEq, Eq, Target)]
pub enum FnchRoute {
    #[target(index)]
    Overview,
    Day {
        day: String,
    },
    Startlist {
        list: String,
    },
}
#[derive(Debug, Clone, PartialEq, Eq, Target)]
pub enum AdminRoute {
    #[target(index)]
    Overview,
    Requests,
    Users,
    #[target(rename = "users")]
    User {
        id: String,
    },
    Groups,
    #[target(rename = "groups")]
    Group {
        id: String,
    },
    /// the paired instances
    Peers,
}

impl AppRoute {
    /// The album list without search.
    pub fn albums() -> Self {
        AppRoute::Albums {
            search: None,
            only_offline: None,
        }
    }
    /// The same page with another filter (the grid or the single view of an album), `None` for other pages. The grid
    /// forgets the entry to scroll to.
    pub fn with_filter(&self, change: impl FnOnce(FilterParams) -> FilterParams) -> Option<AppRoute> {
        match self {
            AppRoute::Album { id, view } => Some(AppRoute::Album {
                id: id.clone(),
                view: match view {
                    AlbumRoute::Grid { filter, select, .. } => AlbumRoute::Grid {
                        filter: change(filter.clone()),
                        select: select.clone(),
                        focus: None,
                    },
                    AlbumRoute::Entry { id, filter, info } => AlbumRoute::Entry {
                        id: id.clone(),
                        filter: change(filter.clone()),
                        info: *info,
                    },
                    AlbumRoute::Manage | AlbumRoute::Results { .. } => return None,
                },
            }),
            _ => None,
        }
    }
    /// The grid of an album with a filter.
    pub fn album(id: impl Into<String>, filter: FilterParams) -> Self {
        AppRoute::Album {
            id: id.into(),
            view: AlbumRoute::Grid {
                filter,
                select: None,
                focus: None,
            },
        }
    }
    /// The single view of an entry, carrying the filter of the grid.
    pub fn entry(album: impl Into<String>, entry: impl Into<String>, filter: FilterParams) -> Self {
        AppRoute::Album {
            id: album.into(),
            view: AlbumRoute::Entry {
                id: entry.into(),
                filter,
                info: None,
            },
        }
    }
    /// One level up in the route tree (not the browser history); `None` on the top level, which is the menu.
    pub fn parent(&self) -> Option<AppRoute> {
        match self {
            AppRoute::Home | AppRoute::Overview => None,
            AppRoute::Albums { .. } => None,
            AppRoute::Album { id, view } => Some(match view {
                AlbumRoute::Entry { id: entry, filter, .. } => AppRoute::Album {
                    id: id.clone(),
                    view: AlbumRoute::Grid {
                        filter: filter.clone(),
                        select: None,
                        focus: Some(entry.clone()),
                    },
                },
                AlbumRoute::Manage | AlbumRoute::Results { .. } => AppRoute::album(id.clone(), FilterParams::default()),
                AlbumRoute::Grid { .. } => AppRoute::albums(),
            }),
            AppRoute::Admin { page } => match page {
                AdminRoute::Overview => None,
                AdminRoute::Requests | AdminRoute::Users | AdminRoute::Groups | AdminRoute::Peers => {
                    Some(AppRoute::Admin {
                        page: AdminRoute::Overview,
                    })
                }
                AdminRoute::User { .. } => Some(AppRoute::Admin {
                    page: AdminRoute::Users,
                }),
                AdminRoute::Group { .. } => Some(AppRoute::Admin {
                    page: AdminRoute::Groups,
                }),
            },
            AppRoute::Import | AppRoute::Sync | AppRoute::Presentation | AppRoute::Cast | AppRoute::Stars { .. } => {
                Some(AppRoute::Overview)
            }
            AppRoute::Fnch { event, page } => match page {
                FnchRoute::Overview => Some(AppRoute::albums()),
                _ => Some(AppRoute::Fnch {
                    event: event.clone(),
                    page: FnchRoute::Overview,
                }),
            },
            AppRoute::Auth { .. } => None,
        }
    }
}

impl AppRoute {
    pub fn switch_main(self, top: i32, height: i32, scroll_top: i32) -> Html {
        match self {
            AppRoute::Home => html! {<AlbumList/>},
            AppRoute::Albums { search, only_offline } => {
                html! {<AlbumList {search} only_offline={only_offline.unwrap_or(false)}/>}
            }
            AppRoute::Album { id: album_id, view } => {
                let key = album_id.clone();
                match view {
                    AlbumRoute::Grid { focus, filter, select } => {
                        html! {<SingleAlbum {key} id={album_id} {focus} {filter} {select} top={top} height={height} scroll_top={scroll_top}/>}
                    }
                    AlbumRoute::Entry {
                        id: entry_id,
                        filter,
                        info,
                    } => {
                        html!(<SingleEntry {key} {album_id} {entry_id} {filter} info={info.unwrap_or(false)}/>)
                    }
                    AlbumRoute::Manage => html! {<AlbumManage {key} id={album_id}/>},
                    AlbumRoute::Results { class } => html! {<AlbumResults {key} id={album_id} {class}/>},
                }
            }
            AppRoute::Overview => html! {<Overview/>},
            AppRoute::Admin { page } => match page {
                AdminRoute::Requests => html! {<Requests/>},
                AdminRoute::Users => html! {<UserList/>},
                AdminRoute::User { id } => html! {<UserEdit {id}/>},
                AdminRoute::Groups => html! {<GroupList/>},
                AdminRoute::Group { id } => html! {<GroupEdit {id}/>},
                AdminRoute::Peers => html! {<PeerList/>},
                AdminRoute::Overview => html! {<Manage/>},
            },
            AppRoute::Import => html! {<Import/>},
            AppRoute::Sync => html! {<Sync/>},
            AppRoute::Presentation => html! {<Presentation/>},
            AppRoute::Cast => html! {<Cast/>},
            AppRoute::Stars { year } => html! {<Stars {year}/>},
            AppRoute::Fnch { event, page } => match page {
                FnchRoute::Overview => html! {<Competition {event}/>},
                FnchRoute::Day { day } => html! {<Day {event} {day}/>},
                FnchRoute::Startlist { list } => html! {<Startlist {event} {list}/>},
            },
            AppRoute::Auth {
                step:
                    AuthRoute::Callback {
                        provider,
                        code,
                        state,
                        error,
                    },
            } => html! {<AuthCallback {provider} {code} {state} {error}/>},
        }
    }
    pub fn switch_header(self) -> Html {
        html! {<PageHeader route={self}/>}
    }
    /// The address of the same page in the classic client, with `ui=classic` so that the choice is stored.
    /// The same table is in the start script of `index-yew.html` (`toClassic`); filter names are the same in both.
    pub fn classic_url(&self) -> String {
        let path = match self {
            AppRoute::Home | AppRoute::Albums { .. } => "/album".to_string(),
            AppRoute::Album { id, view } => match view {
                AlbumRoute::Grid { .. } => format!("/album/{id}"),
                AlbumRoute::Entry { id: entry, .. } => format!("/album/{id}/media/{entry}"),
                AlbumRoute::Manage => format!("/album/{id}/manage"),
                AlbumRoute::Results { .. } => format!("/album/{id}"),
            },
            AppRoute::Overview => "/welcome".to_string(),
            AppRoute::Admin { page } => match page {
                AdminRoute::Overview => "/welcome".to_string(),
                AdminRoute::Requests => "/process-pending-requests".to_string(),
                AdminRoute::Users => "/manage-users".to_string(),
                AdminRoute::User { id } => format!("/manage-users/user/{id}"),
                AdminRoute::Groups => "/manage-teams".to_string(),
                AdminRoute::Group { id } => format!("/manage-teams/{id}"),
                // the classic client has no page for it
                AdminRoute::Peers => "/welcome".to_string(),
            },
            AppRoute::Import => "/import".to_string(),
            AppRoute::Sync => "/sync".to_string(),
            AppRoute::Presentation => "/presentation".to_string(),
            // only the new client has them
            AppRoute::Cast | AppRoute::Stars { .. } => "/album".to_string(),
            AppRoute::Fnch { event, page } => match page {
                FnchRoute::Overview => format!("/svps/competition/{event}"),
                FnchRoute::Day { day } => format!("/svps/competition/{event}/day/{day}"),
                FnchRoute::Startlist { list } => format!("/svps/competition/{event}/startlist/{list}"),
            },
            AppRoute::Auth { .. } => "/album".to_string(),
        };
        // the query of the filter has the same names in both clients
        let mut url = url::Url::parse("http://x/").expect("valid url");
        let _ = self.append_url(&mut url);
        let mut query = url::form_urlencoded::Serializer::new(String::new());
        for (key, value) in url.query_pairs() {
            if matches!(&*key, "keyword" | "c" | "tf" | "tu" | "tr" | "t") {
                query.append_pair(&key, &value);
            }
        }
        query.append_pair("ui", "classic");
        format!("{path}?{}", query.finish())
    }
    /// The routes from the top level down to this one, following `parent()`.
    pub fn trail(&self) -> Vec<AppRoute> {
        let mut trail = vec![self.clone()];
        let mut current = self.parent();
        while let Some(route) = current {
            current = route.parent();
            trail.push(route);
        }
        trail.reverse();
        trail
    }
    /// The title of the page, as shown in the header.
    pub fn label(&self) -> Html {
        match self {
            AppRoute::Home | AppRoute::Albums { .. } => html! {"Alben"},
            AppRoute::Album { id, view } => match view {
                AlbumRoute::Grid { .. } => html! {<AlbumHeader id={id.clone()}/>},
                AlbumRoute::Entry { id: entry_id, .. } => {
                    html! {<EntryHeader album_id={id.clone()} entry_id={entry_id.clone()}/>}
                }
                AlbumRoute::Manage => html! {"Album verwalten"},
                AlbumRoute::Results { .. } => html! {"Ergebnisse"},
            },
            AppRoute::Overview => html! {"Übersicht"},
            AppRoute::Admin { page } => match page {
                AdminRoute::Overview => html! {"Verwalten"},
                AdminRoute::Requests => html! {"Anträge"},
                AdminRoute::Users => html! {"Benutzer"},
                AdminRoute::User { .. } => html! {"Benutzer bearbeiten"},
                AdminRoute::Groups => html! {"Gruppen"},
                AdminRoute::Group { .. } => html! {"Gruppe bearbeiten"},
                AdminRoute::Peers => html! {"Gegenstellen"},
            },
            AppRoute::Import => html! {"Import"},
            AppRoute::Sync => html! {"Sync"},
            AppRoute::Presentation => html! {"Präsentation"},
            AppRoute::Cast => html! {"Chromecast"},
            AppRoute::Stars { .. } => html! {"Meine Sterne"},
            AppRoute::Fnch { page, .. } => match page {
                FnchRoute::Overview => html! {"Startlisten"},
                FnchRoute::Day { .. } => html! {"Tag"},
                FnchRoute::Startlist { .. } => html! {"Startliste"},
            },
            AppRoute::Auth { .. } => html! {"Anmeldung"},
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::pages::app::params::{Combine, KeywordList, MediaKind};
    use yew_nested_router::prelude::Target;

    /// Parses a path and query like the router gets it from the address (no `/next` base).
    fn parse(url: &str) -> Option<AppRoute> {
        let url = url::Url::parse(&format!("http://x{url}")).unwrap();
        let segments: Vec<String> = url
            .path_segments()
            .unwrap()
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();
        let segments: Vec<&str> = segments.iter().map(String::as_str).collect();
        AppRoute::parse_path(&segments, &url.query_pairs().collect::<Vec<_>>())
    }
    /// Renders the address of a route (path and query).
    fn render(route: &AppRoute) -> String {
        let mut url = url::Url::parse("http://x/").unwrap();
        route.append_url(&mut url).unwrap();
        match url.query() {
            Some(q) => format!("{}?{q}", url.path()),
            None => url.path().to_string(),
        }
    }
    fn filter() -> FilterParams {
        FilterParams {
            keywords: Some(KeywordList(Box::new(["Pferd".into(), "Ä b".into()]))),
            combine: Some(Combine::Or),
            from: Some(1700000000000),
            until: Some(1700086400000),
            reduce: Some(3),
            media: Some(MediaKind::Video),
            starred: Some(true),
        }
    }

    #[test]
    fn index_routes() {
        assert_eq!(parse("/albums"), Some(AppRoute::albums()));
        assert_eq!(render(&AppRoute::albums()), "/albums");
        assert_eq!(parse("/"), Some(AppRoute::Home));
    }
    #[test]
    fn album_list_query() {
        let route = AppRoute::Albums {
            search: Some("Pferde 2024".into()),
            only_offline: Some(true),
        };
        assert_eq!(render(&route), "/albums?q=Pferde+2024&offline=true");
        assert_eq!(parse(&render(&route)), Some(route));
    }
    #[test]
    fn grid_with_filter_round_trip() {
        let route = AppRoute::album("abc", filter());
        let url = render(&route);
        assert!(url.starts_with("/albums/abc?"), "{url}");
        assert_eq!(parse(&url), Some(route));
    }
    #[test]
    fn stars_of_a_year() {
        assert_eq!(parse("/stars?year=2016"), Some(AppRoute::Stars { year: Some(2016) }));
        assert_eq!(parse("/stars"), Some(AppRoute::Stars { year: None }));
        assert_eq!(render(&AppRoute::Stars { year: Some(2016) }), "/stars?year=2016");
        assert_eq!(AppRoute::Stars { year: None }.parent(), Some(AppRoute::Overview));
    }

    #[test]
    fn only_starred_in_the_address() {
        let route = AppRoute::album("abc", FilterParams::default().with_only_starred(true));
        assert_eq!(render(&route), "/albums/abc?star=true");
        assert_eq!(parse("/albums/abc?star=true"), Some(route));
    }
    #[test]
    fn entry_keeps_filter() {
        let route = AppRoute::entry("abc", "e1", filter());
        let url = render(&route);
        assert!(url.starts_with("/albums/abc/entry/e1?"), "{url}");
        assert_eq!(parse(&url), Some(route));
    }
    #[test]
    fn select_mode() {
        let on = |ids: Option<IdList>| AppRoute::Album {
            id: "abc".into(),
            view: AlbumRoute::Grid {
                filter: FilterParams::default(),
                select: ids,
                focus: None,
            },
        };
        // mode on, nothing selected
        assert_eq!(render(&on(Some(IdList(Box::default())))), "/albums/abc?select=");
        assert_eq!(parse("/albums/abc?select="), Some(on(Some(IdList(Box::default())))));
        // two selected
        let two = on(Some(IdList(Box::new(["e1".into(), "e2".into()]))));
        assert_eq!(render(&two), "/albums/abc?select=e1%2Ce2");
        assert_eq!(parse(&render(&two)), Some(two));
        // mode off
        assert_eq!(parse("/albums/abc"), Some(on(None)));
    }
    /// Addresses written by the classic client.
    #[test]
    fn classic_filter_query() {
        let route = parse("/albums/abc?keyword=Pferd,Reiter%2520A&c=o&tf=10&tu=20&tr=2&t=p").unwrap();
        assert_eq!(
            route,
            AppRoute::album(
                "abc",
                FilterParams {
                    keywords: Some(KeywordList(Box::new(["Pferd".into(), "Reiter A".into()]))),
                    combine: Some(Combine::Or),
                    from: Some(10),
                    until: Some(20),
                    reduce: Some(2),
                    media: Some(MediaKind::Photo),
                    starred: None,
                }
            )
        );
    }
    #[test]
    fn classic_addresses() {
        assert_eq!(AppRoute::albums().classic_url(), "/album?ui=classic");
        let entry = AppRoute::entry(
            "abc",
            "e1",
            FilterParams {
                keywords: Some(KeywordList(Box::new(["Pferd".into()]))),
                combine: Some(Combine::Or),
                ..Default::default()
            },
        );
        assert_eq!(entry.classic_url(), "/album/abc/media/e1?keyword=Pferd&c=o&ui=classic");
        // what only the new client knows is not carried over
        let grid = AppRoute::Album {
            id: "abc".into(),
            view: AlbumRoute::Grid {
                filter: FilterParams::default(),
                select: Some(IdList(Box::new(["e1".into()]))),
                focus: None,
            },
        };
        assert_eq!(grid.classic_url(), "/album/abc?ui=classic");
        let user = AppRoute::Admin {
            page: AdminRoute::User { id: "u1".into() },
        };
        assert_eq!(user.classic_url(), "/manage-users/user/u1?ui=classic");
    }
    #[test]
    fn manage_and_admin() {
        for (url, route) in [
            (
                "/albums/abc/manage",
                AppRoute::Album {
                    id: "abc".into(),
                    view: AlbumRoute::Manage,
                },
            ),
            ("/overview", AppRoute::Overview),
            ("/import", AppRoute::Import),
            ("/sync", AppRoute::Sync),
            ("/presentation", AppRoute::Presentation),
            ("/cast", AppRoute::Cast),
            (
                "/auth/callback/google",
                AppRoute::Auth {
                    step: AuthRoute::Callback {
                        provider: "google".into(),
                        code: None,
                        state: None,
                        error: None,
                    },
                },
            ),
            (
                "/admin",
                AppRoute::Admin {
                    page: AdminRoute::Overview,
                },
            ),
            (
                "/admin/requests",
                AppRoute::Admin {
                    page: AdminRoute::Requests,
                },
            ),
            (
                "/admin/users",
                AppRoute::Admin {
                    page: AdminRoute::Users,
                },
            ),
            (
                "/admin/users/u1",
                AppRoute::Admin {
                    page: AdminRoute::User { id: "u1".into() },
                },
            ),
            (
                "/admin/groups",
                AppRoute::Admin {
                    page: AdminRoute::Groups,
                },
            ),
            (
                "/admin/groups/g1",
                AppRoute::Admin {
                    page: AdminRoute::Group { id: "g1".into() },
                },
            ),
            (
                "/admin/peers",
                AppRoute::Admin {
                    page: AdminRoute::Peers,
                },
            ),
        ] {
            assert_eq!(render(&route), url);
            assert_eq!(parse(url), Some(route), "{url}");
        }
    }
    #[test]
    fn provider_callback_carries_code_and_state() {
        let route = parse("/auth/callback/work?code=c1&state=s1").unwrap();
        assert_eq!(
            route,
            AppRoute::Auth {
                step: AuthRoute::Callback {
                    provider: "work".into(),
                    code: Some("c1".into()),
                    state: Some("s1".into()),
                    error: None,
                }
            }
        );
        assert_eq!(render(&route), "/auth/callback/work?code=c1&state=s1");
        assert_eq!(route.parent(), None);
    }
    #[test]
    fn unknown_address() {
        assert_eq!(parse("/nirgends"), None);
        assert_eq!(parse("/albums/abc/nirgends"), None);
    }
    #[test]
    fn trail_runs_from_the_top_to_the_page() {
        let entry = AppRoute::entry("abc", "e1", filter());
        assert_eq!(
            entry.trail(),
            vec![
                AppRoute::albums(),
                // the crumb of the album leads back to the entry as well
                entry.parent().unwrap(),
                entry.clone()
            ]
        );
        assert_eq!(AppRoute::Overview.trail(), vec![AppRoute::Overview]);
        let group = AppRoute::Admin {
            page: AdminRoute::Group { id: "g".into() },
        };
        assert_eq!(group.trail().len(), 3);
        assert_eq!(
            group.trail()[0],
            AppRoute::Admin {
                page: AdminRoute::Overview
            }
        );
    }
    #[test]
    fn manage_goes_up_to_the_album() {
        let manage = AppRoute::Album {
            id: "abc".into(),
            view: AlbumRoute::Manage,
        };
        assert_eq!(manage.parent(), Some(AppRoute::album("abc", FilterParams::default())));
    }
    #[test]
    fn parents() {
        let entry = AppRoute::entry("abc", "e1", filter());
        // back from the single view: the grid scrolls to the entry that was shown
        let grid = AppRoute::Album {
            id: "abc".into(),
            view: AlbumRoute::Grid {
                filter: filter(),
                select: None,
                focus: Some("e1".into()),
            },
        };
        assert_eq!(entry.parent(), Some(grid.clone()));
        assert_eq!(parse(&render(&grid)), Some(grid));
        assert_eq!(AppRoute::album("abc", filter()).parent(), Some(AppRoute::albums()));
        // the three main pages (the navigation) are the first element of a trail
        assert_eq!(AppRoute::albums().parent(), None);
        assert_eq!(AppRoute::Overview.parent(), None);
        let user = AppRoute::Admin {
            page: AdminRoute::User { id: "u1".into() },
        };
        let users = user.parent().unwrap();
        assert_eq!(
            users,
            AppRoute::Admin {
                page: AdminRoute::Users
            }
        );
        let admin = AppRoute::Admin {
            page: AdminRoute::Overview,
        };
        assert_eq!(users.parent(), Some(admin.clone()));
        assert_eq!(admin.parent(), None);
    }
}
