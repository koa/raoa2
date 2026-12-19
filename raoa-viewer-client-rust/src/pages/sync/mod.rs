//! The page that writes the backup script: a shell script with a temporary password that copies every album with git.

pub mod script;

use crate::{
    components::admin::{loading, notice, AdminPage},
    data::{
        server_api::graphql::model::{
            admin_update_user, sync_create_password, sync_list_albums, sync_tokens, AdminUpdateUser,
            SyncCreatePassword, SyncListAlbums, SyncTokens,
        },
        DataAccess, DataAccessError,
    },
    utils::locale::date_time,
};
use patternfly_yew::prelude::{
    Button, ButtonVariant, Card, CardBody, CardTitle, Clipboard, ClipboardVariant, Flex, FlexItem, SpaceItems, Stack,
};
use script::{base_url, script, SyncAlbum};
use std::rc::Rc;
use yew::{html, html_nested, platform::spawn_local, Callback, Component, Context, ContextHandle, Html, MouseEvent};

/// How long the password of the script is valid (seconds).
const PASSWORD_SECONDS: i64 = 3600;

pub struct Generated {
    script: String,
    valid_until: i64,
    albums: usize,
}

async fn generate(access: &DataAccess) -> Result<Generated, DataAccessError> {
    let password = access
        .graphql::<SyncCreatePassword>(sync_create_password::Variables {
            duration: Some(PASSWORD_SECONDS),
            // every script has its own title, so that one password can be revoked alone
            title: format!("http-sync {}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S")),
        })
        .await?
        .create_temporary_password
        .ok_or_else(|| DataAccessError::NoSyncPassword)?;
    let data = access.graphql::<SyncListAlbums>(sync_list_albums::Variables {}).await?;
    let user = data.current_user.ok_or_else(|| DataAccessError::NotSignedIn)?.id;
    let origin = web_sys::window()
        .and_then(|w| w.location().origin().ok())
        .ok_or_else(|| DataAccessError::UnknownOrigin)?;
    let base = base_url(&origin, &user, &password.password).map_err(DataAccessError::Address)?;
    let mut albums: Vec<SyncAlbum> = data
        .list_albums
        .into_iter()
        .map(|a| SyncAlbum {
            id: a.id.into(),
            path: a.album_path.into_iter().map(Box::from).collect(),
        })
        .collect();
    albums.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Generated {
        script: script(&base, &albums),
        valid_until: password.valid_until.as_ref().timestamp_millis(),
        albums: albums.len(),
    })
}

/// The backup script for the albums the user can see.
pub struct Sync {
    state: Option<Result<Generated, DataAccessError>>,
    _context: Option<ContextHandle<Rc<DataAccess>>>,
}

pub enum SyncMessage {
    Generated(Result<Generated, DataAccessError>),
}

impl Component for Sync {
    type Message = SyncMessage;
    type Properties = ();

    fn create(ctx: &Context<Self>) -> Self {
        let handle = match ctx.link().context::<Rc<DataAccess>>(Callback::noop()) {
            Some((access, handle)) => {
                ctx.link()
                    .send_future(async move { SyncMessage::Generated(generate(&access).await) });
                Some(handle)
            }
            None => None,
        };
        Self {
            state: None,
            _context: handle,
        }
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        let SyncMessage::Generated(result) = msg;
        self.state = Some(result);
        true
    }

    fn view(&self, _ctx: &Context<Self>) -> Html {
        match &self.state {
            None => loading("Erstelle das Skript …"),
            Some(Err(error)) => error.render_error_message(),
            Some(Ok(generated)) => html! {
                <AdminPage>
                    <Tokens/>
                    <Card>
                        <CardTitle>{"Alben sichern"}</CardTitle>
                        <CardBody>
                            <Stack gutter=true>
                                <div>{format!(
                                    "Das Skript kopiert {} Alben als Git-Repositories in das Verzeichnis, in dem es läuft: \
                                     neue Alben mit „git clone --bare“, vorhandene mit „git fetch“. Alben mit Fehlern werden am Ende aufgelistet.",
                                    generated.albums
                                )}</div>
                                <div>{notice(&format!(
                                    "Das Passwort im Skript gilt bis {} und wurde nur für dieses Skript erstellt. Das Skript nicht weitergeben.",
                                    date_time(generated.valid_until)
                                ))}</div>
                                <Clipboard readonly=true code=true variant={ClipboardVariant::Expanded} value={generated.script.clone()}/>
                            </Stack>
                        </CardBody>
                    </Card>
                </AdminPage>
            },
        }
    }
}

/// The user id and the (title, valid until) of the passwords.
type TokenResult = Result<(String, Vec<(String, i64)>), DataAccessError>;

/// The temporary passwords of the user that are still valid, each with a button that revokes it.
struct Tokens {
    access: Option<Rc<DataAccess>>,
    state: Option<TokenResult>,
    _context: Option<ContextHandle<Rc<DataAccess>>>,
}

enum TokensMessage {
    /// ask the server again
    Reload,
    Loaded(TokenResult),
}

async fn load_tokens(access: Rc<DataAccess>) -> TokenResult {
    access
        .graphql::<SyncTokens>(sync_tokens::Variables {})
        .await
        .and_then(|data| {
            let user = data.current_user.ok_or_else(|| DataAccessError::NotSignedIn)?;
            let mut list: Vec<(String, i64)> = user
                .temporary_passwords
                .into_iter()
                .map(|p| (p.title, p.valid_until.as_ref().timestamp_millis()))
                .collect();
            list.sort_by_key(|(_, until)| *until);
            Ok((user.id, list))
        })
}

impl Component for Tokens {
    type Message = TokensMessage;
    type Properties = ();

    fn create(ctx: &Context<Self>) -> Self {
        let (access, handle) = match ctx.link().context::<Rc<DataAccess>>(Callback::noop()) {
            Some((access, handle)) => (Some(access), Some(handle)),
            None => (None, None),
        };
        ctx.link().send_message(TokensMessage::Reload);
        Self {
            access,
            state: None,
            _context: handle,
        }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        match msg {
            TokensMessage::Reload => {
                if let Some(access) = self.access.clone() {
                    ctx.link()
                        .send_future(async move { TokensMessage::Loaded(load_tokens(access).await) });
                }
                false
            }
            TokensMessage::Loaded(result) => {
                self.state = Some(result);
                true
            }
        }
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let access = &self.access;
        let (user, list) = match &self.state {
            None => return html! {},
            Some(Err(error)) => return error.render_error_message(),
            Some(Ok(ok)) => ok.clone(),
        };
        let now = js_sys::Date::now() as i64;
        let rows = list.iter().map(|(title, until)| {
        let revoke = {
            let (access, user, title, link) = (access.clone(), user.clone(), title.clone(), ctx.link().clone());
            Callback::from(move |_: MouseEvent| {
                if let Some(access) = access.clone() {
                    let (user, title, link) = (user.clone(), title.clone(), link.clone());
                    spawn_local(async move {
                        let _ = access
                            .graphql::<AdminUpdateUser>(admin_update_user::Variables {
                                user_id: user,
                                update: admin_update_user::UserUpdate {
                                    visibility_updates: Vec::new(),
                                    can_manage_users: None,
                                    is_editor: None,
                                    remove_temporary_passwords: Some(vec![title]),
                                },
                            })
                            .await;
                        link.send_message(TokensMessage::Reload);
                    });
                }
            })
        };
        let text = if *until < now { format!("{title} (abgelaufen {})", date_time(*until)) } else { format!("{title}, gültig bis {}", date_time(*until)) };
        html_nested! {
            <FlexItem>
                <Flex space_items={[SpaceItems::Small]}>
                    <FlexItem>{text}</FlexItem>
                    <FlexItem><Button variant={ButtonVariant::DangerSecondary} onclick={revoke} label="Widerrufen"/></FlexItem>
                </Flex>
            </FlexItem>
        }
    });
        html! {
            <Card>
                <CardTitle>{"Temporäre Passwörter"}</CardTitle>
                <CardBody>
                    if list.is_empty() {
                        {"Keine aktiven Passwörter."}
                    } else {
                        <Stack gutter=true>{for rows}</Stack>
                    }
                </CardBody>
            </Card>
        }
    }
}
