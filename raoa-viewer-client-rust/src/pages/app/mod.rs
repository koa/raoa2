use std::rc::Rc;

use log::warn;
use patternfly_yew::prelude::{BackdropViewer, Page, PageSidebar, Spinner, ToastViewer};
use web_sys::{Event, HtmlElement};
use yew::{
    function_component, html, html_nested, platform::spawn_local, use_state_eq, Callback, Context,
    ContextProvider, Html, Properties, TargetCast,
};
use yew_nested_router::{prelude::Switch as RouterSwitch, Router};

use crate::{
    components::{login::{LoginControl, LoginOverlay}, main_nav::{use_nav_info, BottomTabs, SideNav}},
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
            let login_button = html!(<LoginControl/>);
            html! {
            <ContextProvider<Rc<DataAccess>> context={context.clone()}>
                <Router<AppRoute> default={AppRoute::albums()}>
                    <MainPage {login_button}/>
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

#[derive(PartialEq, Properties)]
struct MainProps {
    login_button: Html,
}

#[function_component(MainPage)]
fn main_page(props: &MainProps) -> Html {
    let top = use_state_eq(|| 0);
    let height = use_state_eq(|| 0);
    let scroll_top = use_state_eq(|| 0);
    let on_main_scroll = {
        let top = top.clone();
        let height = height.clone();
        let scroll_top = scroll_top.clone();
        Callback::from(move |event: Event| {
            if let Some(target) = event.target_dyn_into::<HtmlElement>() {
                top.set(target.offset_top());
                height.set(target.offset_height());
                scroll_top.set(target.scroll_top());
                //info!("Scroll Top: {}", target.scroll_top());
            }
        })
    };
    let nav_info = use_nav_info();
    let login_button = props.login_button.clone();
    let tools = html! {
        <RouterSwitch<AppRoute> render = {move |route:AppRoute| route.switch_header(login_button.clone())}/>
    };
    html! {
        <BackdropViewer>
            <ToastViewer>
                <Page {on_main_scroll} {tools} sidebar={html_nested!(<PageSidebar><SideNav info={nav_info.clone()}/></PageSidebar>)}>
                    <RouterSwitch<AppRoute>
                        render = {move |route:AppRoute| route.switch_main(*top, *height, *scroll_top)}
                    />
                </Page>
                <BottomTabs info={nav_info}/>
            </ToastViewer>
        </BackdropViewer>
    }
}
