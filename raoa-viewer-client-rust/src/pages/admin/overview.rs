use crate::utils::storage::{size, storage_estimate};
use crate::{
    components::admin::{loading, AdminContext, AdminNotice, AdminPage, PersonRow},
    data::{
        server_api::graphql::model::{overview_current_user, OverviewCurrentUser},
        DataAccessError,
    },
    pages::app::routing::AppRoute,
};
use patternfly_yew::prelude::{
    Button, ButtonVariant, Card, CardBody, CardTitle, Flex, FlexItem, Label, List, ListItem, ListType, Progress,
    SpaceItems, Stack,
};
use yew::{html, html_nested, Component, Context, Html};
use yew_nested_router::components::Link;

/// Who is signed in, what the browser stores, and the pages that the navigation does not list on every screen.
pub struct Overview {
    context: AdminContext,
    state: Option<Result<overview_current_user::ResponseData, DataAccessError>>,
    storage: Option<(f64, f64)>,
    message: Option<AdminNotice>,
}

pub enum OverviewMessage {
    Loaded(Result<overview_current_user::ResponseData, DataAccessError>),
    Storage(Option<(f64, f64)>),
    Clear,
    Cleared(Result<(), DataAccessError>, Option<(f64, f64)>),
}

impl Component for Overview {
    type Message = OverviewMessage;
    type Properties = ();

    fn create(ctx: &Context<Self>) -> Self {
        let context = AdminContext::new(ctx.link());
        if let Some(access) = context.access() {
            ctx.link().send_future(async move {
                OverviewMessage::Loaded(
                    access
                        .graphql::<OverviewCurrentUser>(overview_current_user::Variables {})
                        .await,
                )
            });
        }
        ctx.link()
            .send_future(async { OverviewMessage::Storage(storage_estimate().await) });
        Self {
            context,
            state: None,
            storage: None,
            message: None,
        }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            OverviewMessage::Loaded(result) => self.state = Some(result),
            OverviewMessage::Storage(storage) => self.storage = storage,
            OverviewMessage::Clear => {
                let confirmed = web_sys::window()
                    .and_then(|w| {
                        w.confirm_with_message(
                            "Geladene Alben und Bilder von diesem Gerät löschen? Sie werden bei Bedarf neu geladen. Wartende Änderungen bleiben erhalten.",
                        )
                        .ok()
                    })
                    .unwrap_or(false);
                let (true, Some(access)) = (confirmed, self.context.access()) else {
                    return false;
                };
                ctx.link().send_future(async move {
                    let result = access.clear_cached_data().await;
                    OverviewMessage::Cleared(result, storage_estimate().await)
                });
                return false;
            }
            OverviewMessage::Cleared(result, storage) => {
                self.message = Some(match result {
                    Ok(()) => AdminNotice::Deleted,
                    Err(e) => AdminNotice::Failed(e),
                });
                self.storage = storage;
            }
        }
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let clear = ctx.link().callback(|_| OverviewMessage::Clear);
        let user = match &self.state {
            Some(Ok(data)) => data.current_user.as_ref(),
            _ => None,
        };
        let account = match &self.state {
            None => loading("Lade …"),
            Some(Err(error)) => error.render_error_message(),
            Some(Ok(_)) => match user {
                Some(user) => {
                    let role = if user.can_manage_users.unwrap_or(false) {
                        "Administrator"
                    } else if user.can_edit.unwrap_or(false) {
                        "Editor"
                    } else {
                        "Betrachter"
                    };
                    html! {
                        <Flex space_items={[SpaceItems::Large]}>
                            <FlexItem>
                                <PersonRow
                                    name={user.info.as_ref().and_then(|i| i.name.clone()).unwrap_or_default()}
                                    email={user.info.as_ref().and_then(|i| i.email.clone()).unwrap_or_default()}
                                    picture={user.info.as_ref().and_then(|i| i.picture.clone())}/>
                            </FlexItem>
                            <FlexItem><Label label={role}/></FlexItem>
                        </Flex>
                    }
                }
                None => html! {<p>{"Du hast noch keinen Zugang (oder bist nicht angemeldet)."}</p>},
            },
        };
        let stored = self.storage.map(|(used, quota)| {
            let share = if quota > 0.0 { used / quota } else { 0.0 };
            html! {
                <Stack gutter=true>
                    <Progress value={share} description={format!("{} belegt von {} ({:.0} %)", size(used), size(quota), share * 100.0)}/>
                    <Flex space_items={[SpaceItems::Small]}>
                        <FlexItem><Button variant={ButtonVariant::DangerSecondary} onclick={clear.clone()} label="Gespeicherte Daten löschen"/></FlexItem>
                        {for self.message.as_ref().map(|m| html_nested! {<FlexItem>{m.to_string()}</FlexItem>})}
                    </Flex>
                </Stack>
            }
        });
        let link = |to: AppRoute, label: &str| {
            html_nested! {<ListItem><Link<AppRoute> {to}>{label.to_string()}</Link<AppRoute>></ListItem>}
        };
        html! {
            <AdminPage>
                <Card><CardBody>{account}</CardBody></Card>
                <crate::components::access::AccessCard/>
                {for stored.map(|stored| html! {
                    <Card>
                        <CardTitle>{"Auf diesem Gerät"}</CardTitle>
                        <CardBody>{stored}</CardBody>
                    </Card>
                })}
                <Card>
                    <CardTitle>{"Weiteres"}</CardTitle>
                    <CardBody>
                        <List r#type={ListType::Bordered}>
                            {for user.filter(|u| u.can_edit.unwrap_or(false)).map(|_| link(AppRoute::Import, "Fotos importieren"))}
                            {for user.filter(|u| u.can_edit.unwrap_or(false)).map(|_| link(AppRoute::Stars { year: None }, "Meine Sterne (die Fotos mit deinem Stern, Jahr für Jahr)"))}
                            {for [
                                link(AppRoute::Presentation, "Präsentationsfenster (zweites Fenster für den Beamer)"),
                                link(AppRoute::Cast, "Chromecast (Fotos und Videos auf dem Fernseher zeigen)"),
                            ]}
                        </List>
                    </CardBody>
                </Card>
            </AdminPage>
        }
    }
}
