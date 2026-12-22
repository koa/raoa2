use crate::{
    data::{storage::AlbumDetails, DataAccess},
    pages::app::routing::{AlbumRoute, AppRoute, FnchRoute},
};
use patternfly_yew::prelude::{Dropdown, MenuAction, MenuGroup, MenuLink};
use std::rc::Rc;
use yew::{html, html_nested, Callback, Component, Context, ContextHandle, Html, Properties};
use yew_nested_router::prelude::RouterContext;

#[derive(Properties, PartialEq)]
pub struct CompetitionMenuProps {
    pub id: String,
}

/// What an album knows about the competition it shows.
#[derive(Clone, Default, PartialEq)]
pub struct Sources {
    /// competition at Swiss Equestrian (start lists, ranking)
    fnch: Option<String>,
    /// event at timescoring (driving competitions)
    timescoring: bool,
}

/// One drop-down for everything that belongs to the competition of an album: start lists, ranking and results, each
/// named with its source and its content. Not shown for an album without a competition.
pub struct CompetitionMenu {
    access: Option<Rc<DataAccess>>,
    sources: Sources,
    router: Option<RouterContext<AppRoute>>,
    _context: Option<ContextHandle<Rc<DataAccess>>>,
    _router_context: Option<ContextHandle<RouterContext<AppRoute>>>,
}

pub enum CompetitionMenuMessage {
    /// the sources of the album with this id
    Sources(String, Sources),
    Router(RouterContext<AppRoute>),
}

impl Sources {
    fn of(album: &AlbumDetails) -> Self {
        Self {
            fnch: album.fnch_album_id.as_ref().map(|e| e.to_string()),
            timescoring: album.timescoring_event.is_some(),
        }
    }
}

impl CompetitionMenu {
    fn check(&self, ctx: &Context<Self>) {
        let Some(access) = self.access.clone() else { return };
        let id = ctx.props().id.clone();
        // the stored details answer at once (also offline) ...
        ctx.link().send_future_batch({
            let (access, id) = (access.clone(), id.clone());
            async move {
                match access.album_data(&id).await {
                    Ok(Some(album)) => vec![CompetitionMenuMessage::Sources(id, Sources::of(&album))],
                    _ => Vec::new(),
                }
            }
        });
        // ... and the server has the last word: the stored labels stay as they were when the album list did not
        // load since a label was changed (the list refreshes only albums whose version changed), so a removed
        // label kept its entry in the menu for good
        ctx.link().send_future_batch(async move {
            match access.refresh_album_details(&id).await {
                Ok(Some(album)) => vec![CompetitionMenuMessage::Sources(id, Sources::of(&album))],
                _ => Vec::new(),
            }
        });
    }
}

impl Component for CompetitionMenu {
    type Message = CompetitionMenuMessage;
    type Properties = CompetitionMenuProps;

    fn create(ctx: &Context<Self>) -> Self {
        let (access, handle) = match ctx.link().context::<Rc<DataAccess>>(Callback::noop()) {
            Some((access, handle)) => (Some(access), Some(handle)),
            None => (None, None),
        };
        let (router, router_handle) = match ctx
            .link()
            .context::<RouterContext<AppRoute>>(ctx.link().callback(CompetitionMenuMessage::Router))
        {
            Some((router, handle)) => (Some(router), Some(handle)),
            None => (None, None),
        };
        let this = Self {
            access,
            sources: Sources::default(),
            router,
            _context: handle,
            _router_context: router_handle,
        };
        this.check(ctx);
        this
    }

    fn changed(&mut self, ctx: &Context<Self>, old_props: &Self::Properties) -> bool {
        if old_props.id != ctx.props().id {
            self.check(ctx);
        }
        true
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            CompetitionMenuMessage::Sources(id, sources) => {
                if id != ctx.props().id || self.sources == sources {
                    return false;
                }
                self.sources = sources;
                true
            }
            CompetitionMenuMessage::Router(router) => {
                self.router = Some(router);
                false
            }
        }
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let Sources { fnch, timescoring } = &self.sources;
        if fnch.is_none() && !timescoring {
            return html! {};
        }
        let go = |to: AppRoute| {
            let router = self.router.clone();
            Callback::from(move |()| {
                if let Some(router) = &router {
                    router.push(to.clone());
                }
            })
        };
        let fnch_items = fnch.as_ref().map(|event| {
            html_nested! {
                <MenuGroup title="Swiss Equestrian (Springen, Dressur)">
                    <MenuAction description={"Starter und Startzeiten der Prüfungen".to_string()}
                        onclick={go(AppRoute::Fnch { event: event.clone(), page: FnchRoute::Overview })}>
                        {"Startlisten"}
                    </MenuAction>
                    <MenuLink description={"Offizielle Rangliste auf info.fnch.ch (neues Fenster)".to_string()}
                        href={format!("https://info.fnch.ch/#/resultate/veranstaltungen/{event}")}
                        target="_blank">
                        {"Rangliste"}
                    </MenuLink>
                </MenuGroup>
            }
        });
        let timescoring_items = timescoring.then(|| {
            html_nested! {
                <MenuGroup title="Timescoring (Fahrwettbewerbe)">
                    <MenuAction description={"Dressur, Marathon und Kegel je Klasse".to_string()}
                        onclick={go(AppRoute::Album { id: ctx.props().id.clone(), view: AlbumRoute::Results { class: None } })}>
                        {"Ergebnisse"}
                    </MenuAction>
                </MenuGroup>
            }
        });
        html! {
            <Dropdown text={html!{"Wettkampf"}} aria_label="Startlisten, Ranglisten und Ergebnisse">
                {for fnch_items}
                {for timescoring_items}
            </Dropdown>
        }
    }
}
