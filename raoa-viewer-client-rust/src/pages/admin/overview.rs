use crate::{
    components::admin::{loading, AdminPage, PersonRow},
    data::{
        server_api::graphql::model::{overview_current_user, OverviewCurrentUser},
        DataAccess, DataAccessError,
    },
    pages::app::routing::AppRoute,
};
use js_sys::Reflect;
use patternfly_yew::prelude::{
    Button, ButtonVariant, Card, CardBody, CardTitle, Flex, FlexItem, Label, List, ListItem, ListType, Progress,
    SpaceItems, Stack,
};
use std::rc::Rc;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use yew::{
    function_component, html, html_nested, platform::spawn_local, use_context, use_effect_with, use_state, Callback,
    Html, MouseEvent,
};
use yew_nested_router::components::Link;

/// What the browser keeps for this page: used and available bytes.
async fn storage_estimate() -> Option<(f64, f64)> {
    let storage = Reflect::get(&web_sys::window()?.navigator(), &"storage".into()).ok()?;
    let estimate = Reflect::get(&storage, &"estimate".into()).ok()?;
    let promise = estimate.dyn_ref::<js_sys::Function>()?.call0(&storage).ok()?;
    let result = JsFuture::from(js_sys::Promise::from(promise)).await.ok()?;
    let number = |name: &str| Reflect::get(&result, &JsValue::from_str(name)).ok()?.as_f64();
    Some((number("usage")?, number("quota")?))
}

fn size(bytes: f64) -> String {
    const UNITS: [&str; 4] = ["B", "kB", "MB", "GB"];
    let mut value = bytes;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

/// Who is signed in, what the browser stores, and the pages that the navigation does not list on every screen.
#[function_component]
pub fn Overview() -> Html {
    let access = use_context::<Rc<DataAccess>>();
    let state = use_state(|| None::<Result<overview_current_user::ResponseData, DataAccessError>>);
    let storage = use_state(|| None::<(f64, f64)>);
    let message = use_state(|| None::<String>);
    {
        let (access, state) = (access.clone(), state.clone());
        use_effect_with(access.is_some(), move |_| {
            if let Some(access) = access {
                spawn_local(async move {
                    state.set(Some(access.graphql::<OverviewCurrentUser>(overview_current_user::Variables {}).await));
                });
            }
        });
    }
    {
        let storage = storage.clone();
        use_effect_with((), move |_| {
            spawn_local(async move { storage.set(storage_estimate().await) });
        });
    }
    let clear = {
        let (access, storage, message) = (access.clone(), storage.clone(), message.clone());
        Callback::from(move |_: MouseEvent| {
            let confirmed = web_sys::window()
                .and_then(|w| {
                    w.confirm_with_message(
                        "Geladene Alben und Bilder von diesem Gerät löschen? Sie werden bei Bedarf neu geladen. Wartende Änderungen bleiben erhalten.",
                    )
                    .ok()
                })
                .unwrap_or(false);
            if let (true, Some(access)) = (confirmed, access.clone()) {
                let (storage, message) = (storage.clone(), message.clone());
                spawn_local(async move {
                    match access.clear_cached_data().await {
                        Ok(()) => message.set(Some("Gelöscht".to_string())),
                        Err(e) => message.set(Some(e.to_string())),
                    }
                    storage.set(storage_estimate().await);
                });
            }
        })
    };
    let user = match &*state {
        Some(Ok(data)) => data.current_user.as_ref(),
        _ => None,
    };
    let account = match &*state {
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
    let stored = (*storage).map(|(used, quota)| {
        let share = if quota > 0.0 { used / quota } else { 0.0 };
        html! {
            <Stack gutter=true>
                <Progress value={share} description={format!("{} belegt von {} ({:.0} %)", size(used), size(quota), share * 100.0)}/>
                <Flex space_items={[SpaceItems::Small]}>
                    <FlexItem><Button variant={ButtonVariant::DangerSecondary} onclick={clear.clone()} label="Gespeicherte Daten löschen"/></FlexItem>
                    {for (*message).as_ref().map(|m| html_nested! {<FlexItem>{m.clone()}</FlexItem>})}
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
                        {for [link(AppRoute::Presentation, "Präsentationsfenster (zweites Fenster für den Beamer)")]}
                    </List>
                </CardBody>
            </Card>
        </AdminPage>
    }
}
