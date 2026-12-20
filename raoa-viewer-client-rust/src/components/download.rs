//! The window "Originale herunterladen" of the album page: the ways to get the originals of the whole album or of the
//! selection (see `crate::download`).

use crate::{
    data::DataAccess,
    download::{clone_command, post_zip, save_to_directory, ticket, DownloadError, Item, Progress},
    utils::{fs, locale::date_time, storage::size},
};
use patternfly_yew::prelude::{
    Alert, AlertType, Bullseye, Button, ButtonVariant, Clipboard, ClipboardVariant, Modal, ModalBody, ModalFooter,
    ModalHeader, ModalVariant, Stack,
};
use std::rc::Rc;
use yew::{
    create_portal, html, html::Scope, platform::spawn_local, Callback, Component, Context, ContextHandle, Html,
    MouseEvent, Properties,
};

#[derive(Properties, PartialEq)]
pub struct DownloadProps {
    pub album_id: Rc<str>,
    pub items: Rc<[Item]>,
    /// the whole album: no list goes to the server, and `git clone` is possible
    pub whole_album: bool,
    pub on_close: Callback<()>,
}

/// What the window shows.
#[derive(Clone)]
pub enum Phase {
    Choose,
    /// writing into the directory (and when it is over)
    Directory {
        progress: Progress,
        running: bool,
    },
    /// the form was sent
    Zip(Result<(), Rc<DownloadError>>),
    Clone(Result<(String, i64), Rc<DownloadError>>),
    Failed(Rc<DownloadError>),
}

pub enum DownloadMessage {
    Phase(Phase),
}

/// The window "Download". It does not need to be closed by its owner to stop: a download that is still running
/// only sends its messages into the void.
pub struct DownloadDialog {
    access: Option<Rc<DataAccess>>,
    phase: Phase,
    _context: Option<ContextHandle<Rc<DataAccess>>>,
}

fn show(link: &Scope<DownloadDialog>, phase: Phase) {
    link.send_message(DownloadMessage::Phase(phase));
}

impl Component for DownloadDialog {
    type Message = DownloadMessage;
    type Properties = DownloadProps;

    fn create(ctx: &Context<Self>) -> Self {
        let (access, handle) = match ctx.link().context::<Rc<DataAccess>>(Callback::noop()) {
            Some((access, handle)) => (Some(access), Some(handle)),
            None => (None, None),
        };
        Self {
            access,
            phase: Phase::Choose,
            _context: handle,
        }
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        let DownloadMessage::Phase(phase) = msg;
        self.phase = phase;
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let props = ctx.props();
        let link = ctx.link();
        let phase = &self.phase;
        let access = self.access.clone();
        let busy = matches!(phase, Phase::Directory { running: true, .. });
        let close = {
            let on_close = props.on_close.clone();
            Callback::from(move |_: MouseEvent| on_close.emit(()))
        };
        // the window stays while a directory is being written: it is the only place that shows the progress
        let on_modal_close = {
            let on_close = props.on_close.clone();
            Callback::from(move |_| {
                if !busy {
                    on_close.emit(());
                }
            })
        };
        // the task starts inside the click handler: the directory picker needs the user gesture
        let to_directory = {
            let (access, link, props_items, album_id) = (
                access.clone(),
                link.clone(),
                props.items.clone(),
                props.album_id.clone(),
            );
            Callback::from(move |_: MouseEvent| {
                let (access, link, items, album_id) =
                    (access.clone(), link.clone(), props_items.clone(), album_id.clone());
                spawn_local(async move {
                    let Some(access) = access else { return };
                    let directory = match fs::pick_directory_for_write().await {
                        Ok(Some(directory)) => directory,
                        Ok(None) => return,
                        Err(error) => return show(&link, Phase::Failed(Rc::new(error.into()))),
                    };
                    let progress = Progress {
                        total: items.len(),
                        ..Progress::default()
                    };
                    show(
                        &link,
                        Phase::Directory {
                            progress,
                            running: true,
                        },
                    );
                    let shown = link.clone();
                    let result = save_to_directory(&access, &directory, &album_id, &items, move |progress| {
                        show(
                            &shown,
                            Phase::Directory {
                                progress: progress.clone(),
                                running: true,
                            },
                        );
                    })
                    .await;
                    match result {
                        Ok(progress) => show(
                            &link,
                            Phase::Directory {
                                progress,
                                running: false,
                            },
                        ),
                        Err(error) => show(&link, Phase::Failed(Rc::new(error))),
                    }
                });
            })
        };
        let as_zip = {
            let (access, link, items, album_id, whole) = (
                access.clone(),
                link.clone(),
                props.items.clone(),
                props.album_id.clone(),
                props.whole_album,
            );
            Callback::from(move |_: MouseEvent| {
                let (access, link, items, album_id) = (access.clone(), link.clone(), items.clone(), album_id.clone());
                spawn_local(async move {
                    let Some(access) = access else { return };
                    let ids: Vec<Box<str>> = if whole {
                        Vec::new()
                    } else {
                        items.iter().map(|i| i.entry_id.clone()).collect()
                    };
                    let result = match ticket(&access, &album_id).await {
                        Ok(ticket) => post_zip(&ticket, &ids),
                        Err(error) => Err(error),
                    };
                    show(&link, Phase::Zip(result.map_err(Rc::new)));
                });
            })
        };
        let as_clone = {
            let (access, link, album_id) = (access.clone(), link.clone(), props.album_id.clone());
            Callback::from(move |_: MouseEvent| {
                let (access, link, album_id) = (access.clone(), link.clone(), album_id.clone());
                spawn_local(async move {
                    let Some(access) = access else { return };
                    let name = match access.album_data(&album_id).await {
                        Ok(Some(details)) => details.name,
                        _ => album_id.as_ref().into(),
                    };
                    show(
                        &link,
                        Phase::Clone(clone_command(&access, &album_id, &name).await.map_err(Rc::new)),
                    );
                });
            })
        };
        let count = props.items.len();
        let body = match phase {
            Phase::Choose => html! {
                <Stack gutter=true>
                    <p>{if props.whole_album {
                        format!("Alle {count} Dateien des Albums im Original.")
                    } else {
                        format!("{count} ausgewählte Dateien im Original.")
                    }}</p>
                    if fs::supported() {
                        <div>
                            <Button variant={ButtonVariant::Primary} onclick={to_directory} label="In ein Verzeichnis speichern"/>
                            <p class="download-hint">{"Du wählst ein Verzeichnis, die Dateien werden direkt hineingeschrieben. Vorhandene Dateien gleicher Grösse werden übersprungen, ein abgebrochener Download lässt sich so fortsetzen. Nur in Chrome und Edge."}</p>
                        </div>
                    }
                    <div>
                        <Button variant={ButtonVariant::Secondary} onclick={as_zip} label="Als ZIP-Datei laden"/>
                        <p class="download-hint">{"Der Browser speichert eine ZIP-Datei mit den Originalen und zeigt den Fortschritt in seinen Downloads. Bei grossen Mengen dauert das, die Seite kann offen bleiben."}</p>
                    </div>
                    if props.whole_album {
                        <div>
                            <Button variant={ButtonVariant::Secondary} onclick={as_clone} label="Mit git clone kopieren"/>
                            <p class="download-hint">{"Ein Befehl für das Terminal: er kopiert das Album mit allen Dateien und seiner Geschichte. Später holt „git pull“ nur noch Neues."}</p>
                        </div>
                    }
                </Stack>
            },
            Phase::Directory { progress, running } => {
                let value = if progress.total == 0 {
                    1.0
                } else {
                    progress.done() as f64 / progress.total as f64
                };
                html! {
                    <Stack gutter=true>
                        <patternfly_yew::prelude::Progress value={value.clamp(0.001, 1.0)}
                            description={format!("{} von {} Dateien", progress.done(), progress.total)}/>
                        <p>{format!(
                            "{} gespeichert ({}), {} übersprungen, {} fehlgeschlagen.",
                            progress.saved, size(progress.bytes as f64), progress.skipped, progress.failed.len()
                        )}</p>
                        {for progress.failed.iter().take(10).map(|(name, error)| html! {
                            <Alert inline=true r#type={AlertType::Danger} title={format!("{name}: {error}")}/>
                        })}
                        if *running {
                            <p>{"Das Fenster offen lassen, bis alle Dateien gespeichert sind."}</p>
                        } else if progress.failed.is_empty() {
                            <Alert inline=true r#type={AlertType::Success} title="Alle Dateien sind gespeichert."/>
                        } else {
                            <p>{"Wähle dasselbe Verzeichnis noch einmal, dann werden nur die fehlenden Dateien geladen."}</p>
                        }
                    </Stack>
                }
            }
            Phase::Zip(Ok(())) => html! {
                <Alert inline=true r#type={AlertType::Success}
                    title="Der Download wurde gestartet. Der Browser speichert die ZIP-Datei und zeigt den Fortschritt in seinen Downloads."/>
            },
            Phase::Zip(Err(error)) | Phase::Clone(Err(error)) | Phase::Failed(error) => html! {
                <Alert inline=true r#type={AlertType::Danger} title={error.to_string()}/>
            },
            Phase::Clone(Ok((command, valid_until))) => html! {
                <Stack gutter=true>
                    <p>{"Diesen Befehl im Terminal ausführen. Er legt ein Verzeichnis mit dem Namen des Albums an."}</p>
                    <Clipboard readonly=true code=true variant={ClipboardVariant::Expanded} value={command.clone()}/>
                    <Alert inline=true r#type={AlertType::Info}
                        title={format!("Das Passwort im Befehl gilt bis {} und wurde nur dafür erstellt. Den Befehl nicht weitergeben.", date_time(*valid_until))}/>
                </Stack>
            },
        };
        // drawn into the body: inside the page the sidebar and the header would stand over the window
        let host = web_sys::window().and_then(|w| w.document()).and_then(|d| d.body());
        let window = html! {
            <div class="pf-v6-c-backdrop login-overlay">
                <Bullseye plain=true>
                    <Modal variant={ModalVariant::Medium} onclose={on_modal_close} close_button_aria_label="Schliessen">
                        <ModalHeader title="Download"/>
                        <ModalBody>{body}</ModalBody>
                        <ModalFooter>
                            <Button variant={ButtonVariant::Link} disabled={busy} label="Schliessen" onclick={close}/>
                        </ModalFooter>
                    </Modal>
                </Bullseye>
            </div>
        };
        match host {
            Some(host) => create_portal(window, host.into()),
            None => window,
        }
    }
}
