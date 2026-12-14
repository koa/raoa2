//! The page that writes the backup script: a shell script with a temporary password that copies every album with git.

mod script;

use crate::{
    components::admin::{loading, notice, AdminPage},
    data::{
        server_api::graphql::model::{
            sync_create_password, sync_list_albums, SyncCreatePassword, SyncListAlbums,
        },
        DataAccess, DataAccessError,
    },
    utils::locale::date_time,
};
use patternfly_yew::prelude::{Card, CardBody, CardTitle, Clipboard, ClipboardVariant, Stack};
use script::{base_url, script, SyncAlbum};
use std::rc::Rc;
use yew::{function_component, html, platform::spawn_local, use_context, use_effect_with, use_state, Html};

/// How long the password of the script is valid (seconds).
const PASSWORD_SECONDS: i64 = 3600;

struct Generated {
    script: String,
    valid_until: i64,
    albums: usize,
}

async fn generate(access: &DataAccess) -> Result<Generated, DataAccessError> {
    let password = access
        .graphql::<SyncCreatePassword>(sync_create_password::Variables {
            duration: Some(PASSWORD_SECONDS),
            title: "http-sync".to_string(),
        })
        .await?
        .create_temporary_password
        .ok_or_else(|| DataAccessError::Server("Der Server hat kein Passwort erstellt (fehlende Berechtigung?)".into()))?;
    let data = access.graphql::<SyncListAlbums>(sync_list_albums::Variables {}).await?;
    let user = data
        .current_user
        .ok_or_else(|| DataAccessError::Server("Nicht angemeldet".into()))?
        .id;
    let origin = web_sys::window()
        .and_then(|w| w.location().origin().ok())
        .ok_or_else(|| DataAccessError::Server("Die Adresse der Seite ist unbekannt".into()))?;
    let base = base_url(&origin, &user, &password.password).map_err(DataAccessError::Server)?;
    let mut albums: Vec<SyncAlbum> =
        data.list_albums.into_iter().map(|a| SyncAlbum { id: a.id, path: a.album_path }).collect();
    albums.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Generated {
        script: script(&base, &albums),
        valid_until: password.valid_until.as_ref().timestamp_millis(),
        albums: albums.len(),
    })
}

/// The backup script for the albums the user can see.
#[function_component]
pub fn Sync() -> Html {
    let access = use_context::<Rc<DataAccess>>();
    let state = use_state(|| None::<Result<Generated, DataAccessError>>);
    {
        let (access, state) = (access.clone(), state.clone());
        use_effect_with(access.is_some(), move |_| {
            if let Some(access) = access {
                spawn_local(async move { state.set(Some(generate(&access).await)) });
            }
        });
    }
    match &*state {
        None => loading("Erstelle das Skript …"),
        Some(Err(error)) => error.render_error_message(),
        Some(Ok(generated)) => html! {
            <AdminPage>
                <Card>
                    <CardTitle>{"Alben sichern"}</CardTitle>
                    <CardBody>
                        <Stack gutter=true>
                            <div>{format!(
                                "Das Skript kopiert {} Alben als Git-Repositories in das Verzeichnis, in dem es läuft: \
                                 neue Alben mit „git clone --bare“, vorhandene mit „git fetch“. Alben mit Fehlern werden am Ende aufgelistet.",
                                generated.albums
                            )}</div>
                            <div>{notice(format!(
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
