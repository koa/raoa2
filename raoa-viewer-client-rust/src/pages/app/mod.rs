use std::rc::Rc;

use log::warn;
use patternfly_yew::prelude::{BackdropViewer, Page, PageSidebar, Spinner, ToastViewer};
use web_sys::{Event, HtmlElement};
use yew::{html, html_nested, platform::spawn_local, Context, ContextProvider, Html, TargetCast};
use yew_nested_router::{prelude::Switch as RouterSwitch, Router};

use crate::{
    components::{
        login::LoginOverlay,
        main_nav::{BottomTabs, NavInfoProvider, SideNav},
    },
    data::{server_api::fetch_settings, DataAccess, DataAccessError},
    error::FrontendError,
    login,
};
use routing::AppRoute;

pub mod auth_callback;
pub mod params;
pub mod routing;

#[derive(Debug, Default)]
pub struct App {
    data: Option<Rc<DataAccess>>,
    error_state: Option<ErrorState>,
}

#[derive(Debug)]
enum ErrorState {
    FrontendError(FrontendError),
    DataAccessError(DataAccessError),
}

#[derive(Debug)]
pub enum AppMessage {
    DataAccessInitialized(Rc<DataAccess>),
    ClientError(FrontendError),
    DataAccessError(DataAccessError),
}

impl yew::Component for App {
    type Message = AppMessage;
    type Properties = ();

    fn create(_ctx: &Context<Self>) -> Self {
        Default::default()
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            AppMessage::DataAccessInitialized(data) => {
                // stars that were set while the server was out of reach (or the tab was closed too early)
                data.send_stars_later(5_000);
                self.data = Some(data);
                self.error_state = None;
            }
            AppMessage::ClientError(error) => {
                self.error_state = Some(ErrorState::FrontendError(error));
            }
            AppMessage::DataAccessError(error) => {
                self.error_state = Some(ErrorState::DataAccessError(error));
            }
        }
        true
    }

    fn view(&self, _ctx: &Context<Self>) -> Html {
        if let Some(context) = self.data.clone() {
            html! {
            <ContextProvider<Rc<DataAccess>> context={context.clone()}>
                <Router<AppRoute> default={AppRoute::albums()}>
                    <MainPage/>
                </Router<AppRoute>>
                <LoginOverlay access={context}/>
            </ContextProvider<Rc<DataAccess>>>
            }
        } else if let Some(error) = &self.error_state {
            match error {
                ErrorState::FrontendError(fe) => fe.render_error_message(),
                ErrorState::DataAccessError(de) => de.render_error_message(),
            }
        } else {
            html! {<Spinner/>}
        }
    }

    fn rendered(&mut self, ctx: &Context<Self>, first_render: bool) {
        if first_render {
            let scope = ctx.link().clone();
            spawn_local(async move {
                let providers = match fetch_settings().await {
                    Ok(properties) => login::providers(&properties),
                    Err(err) => {
                        warn!("Error from server: {err}");
                        scope.send_message(AppMessage::ClientError(err));
                        return;
                    }
                };
                match DataAccess::new(providers).await {
                    Ok(data) => scope.send_message(AppMessage::DataAccessInitialized(data)),
                    Err(err) => {
                        warn!("Error from server: {err}");
                        scope.send_message(AppMessage::DataAccessError(err));
                    }
                }
            });
        }
    }
}

/// The page frame: navigation, header and the routed page. Keeps the scroll position of the main area for the
/// pages that need it (the album grid).
#[derive(Default)]
struct MainPage {
    top: i32,
    height: i32,
    scroll_top: i32,
}

enum MainPageMessage {
    Scrolled { top: i32, height: i32, scroll_top: i32 },
}

impl yew::Component for MainPage {
    type Message = MainPageMessage;
    type Properties = ();

    fn create(_ctx: &Context<Self>) -> Self {
        Self::default()
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        let MainPageMessage::Scrolled {
            top,
            height,
            scroll_top,
        } = msg;
        let changed = (self.top, self.height, self.scroll_top) != (top, height, scroll_top);
        (self.top, self.height, self.scroll_top) = (top, height, scroll_top);
        changed
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let on_main_scroll = ctx.link().batch_callback(|event: Event| {
            event
                .target_dyn_into::<HtmlElement>()
                .map(|target| MainPageMessage::Scrolled {
                    top: target.offset_top(),
                    height: target.offset_height(),
                    scroll_top: target.scroll_top(),
                })
        });
        let tools = html! {
            <RouterSwitch<AppRoute> render = {move |route:AppRoute| route.switch_header()}/>
        };
        let (top, height, scroll_top) = (self.top, self.height, self.scroll_top);
        html! {
            <NavInfoProvider>
            <BackdropViewer>
                <ToastViewer>
                    <Page {on_main_scroll} {tools} sidebar={html_nested!(<PageSidebar><SideNav/></PageSidebar>)}>
                        <RouterSwitch<AppRoute>
                            render = {move |route:AppRoute| route.switch_main(top, height, scroll_top)}
                        />
                    </Page>
                    <BottomTabs/>
                </ToastViewer>
            </BackdropViewer>
            </NavInfoProvider>
        }
    }
}
