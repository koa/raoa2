//! The time line of an import: the files that are uploaded but not committed yet, in the order of their time of
//! recording, in blocks per album. "Album beginnt hier" sets the autoadd time of an album (or creates one) right on the
//! server; the page then sorts the files again, without uploading anything a second time.

use super::AlbumInfo;
use crate::utils::{exif_thumb, fs, locale};
use patternfly_yew::prelude::{
    Button, ButtonSize, ButtonVariant, Flex, FlexItem, FormSelect, FormSelectOption, SpaceItems, Stack, TextInput,
};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};
use wasm_bindgen::JsValue;
use yew::{html, html_nested, platform::spawn_local, Callback, Component, Context, Html, Properties};

/// A pause longer than this starts a new block (also within one album).
const PAUSE_MS: f64 = 30.0 * 60.0 * 1000.0;
/// Previews of an opened block that are shown at first and added with each "weitere".
const PAGE: usize = 60;

/// A file that can still change its album.
#[derive(Clone, PartialEq)]
pub struct TimelineFile {
    /// time of recording in milliseconds
    pub time: f64,
    /// only for the tooltip: the names of a camera say nothing, the preview and the time tell the photo
    pub name: Box<str>,
    pub album: Option<Box<str>>,
    /// the handle of the file on this device (null for a shared file: no preview)
    pub source: JsValue,
}

impl TimelineFile {
    /// identifies the preview (several files may have the same second)
    fn key(&self) -> Box<str> {
        format!("{}/{}", self.time, self.name).into()
    }
    fn is_video(&self) -> bool {
        let name = self.name.to_ascii_lowercase();
        [".mp4", ".mov", ".mts", ".mkv", ".avi"]
            .iter()
            .any(|e| name.ends_with(e))
    }
}

/// What the user decided; the page saves it on the server.
pub enum StartChange {
    /// the album starts with the file of that time (its autoadd times are replaced)
    Set { album: Box<str>, time: f64 },
    /// the album gets no autoadd time any more
    Remove { album: Box<str> },
    /// a new album below `path` (the last part is its name) that starts with the file of that time
    Create { path: Box<[Box<str>]>, time: f64 },
}

/// The autoadd time that lets an album start with a file: the server takes the latest autoadd time **before** the
/// time of recording (`BareAlbumList.albumIn`), so the time itself would still belong to the album before.
pub fn start_before(time: f64) -> f64 {
    time - 1.0
}

/// The album of a time of recording, by the rule of the server: the album with the latest autoadd time before it.
pub fn album_at(albums: &[AlbumInfo], time: f64) -> Option<Box<str>> {
    albums
        .iter()
        .flat_map(|a| a.autoadd.iter().map(move |t| (*t, &a.id)))
        .filter(|(t, _)| *t < time)
        .max_by(|(a, _), (b, _)| a.total_cmp(b))
        .map(|(_, id)| id.clone())
}

/// Consecutive files of one album without a long pause.
struct Block<'a> {
    album: Option<&'a str>,
    files: &'a [TimelineFile],
}

fn blocks(files: &[TimelineFile]) -> Vec<Block<'_>> {
    let mut result = Vec::new();
    let mut start = 0;
    for i in 1..=files.len() {
        let split =
            i == files.len() || files[i].album != files[i - 1].album || files[i].time - files[i - 1].time > PAUSE_MS;
        if split {
            result.push(Block {
                album: files[start].album.as_deref(),
                files: &files[start..i],
            });
            start = i;
        }
    }
    result
}

fn count(files: usize) -> String {
    if files == 1 {
        "1 Datei".to_string()
    } else {
        format!("{files} Dateien")
    }
}

#[derive(Properties, PartialEq)]
pub struct TimelineProps {
    /// sorted by time
    pub files: Rc<[TimelineFile]>,
    pub albums: Rc<[AlbumInfo]>,
    /// the directories in which an album can be created ("" = top level)
    pub parents: Rc<[Box<str>]>,
    pub may_create_albums: bool,
    pub busy: bool,
    pub on_change: Callback<StartChange>,
}

pub enum TimelineMessage {
    /// show or hide the files of the block that starts at that time
    Toggle(i64),
    /// open the choice of the album for the file of that time, or close it
    Edit(Option<f64>),
    Album(String),
    Parent(String),
    Name(String),
    Apply,
    Create,
    Remove(Box<str>),
    /// show more previews of the block that starts at that time
    More(i64),
    /// a preview is read (none: the file has no embedded preview or is not readable)
    Preview(Box<str>, Option<Box<str>>),
}

pub struct Timeline {
    expanded: HashSet<i64>,
    /// how many previews the opened blocks show
    shown: HashMap<i64, usize>,
    /// object urls of the previews (none: there is none); a key that is here was asked for
    previews: HashMap<Box<str>, Option<Box<str>>>,
    editing: Option<f64>,
    album: String,
    parent: String,
    name: String,
}

impl Component for Timeline {
    type Message = TimelineMessage;
    type Properties = TimelineProps;

    fn create(_ctx: &Context<Self>) -> Self {
        Self {
            expanded: HashSet::new(),
            shown: HashMap::new(),
            previews: HashMap::new(),
            editing: None,
            album: String::new(),
            parent: String::new(),
            name: String::new(),
        }
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        let on_change = &ctx.props().on_change;
        match msg {
            TimelineMessage::Toggle(start) => {
                if !self.expanded.remove(&start) {
                    self.expanded.insert(start);
                }
            }
            TimelineMessage::Edit(time) => {
                self.editing = time;
                self.album.clear();
                self.name.clear();
            }
            TimelineMessage::Album(album) => self.album = album,
            TimelineMessage::Parent(parent) => self.parent = parent,
            TimelineMessage::Name(name) => self.name = name,
            TimelineMessage::Apply => {
                let Some(time) = self.editing else { return false };
                if self.album.is_empty() {
                    return false;
                }
                on_change.emit(StartChange::Set {
                    album: self.album.as_str().into(),
                    time: start_before(time),
                });
                self.editing = None;
            }
            TimelineMessage::Create => {
                let Some(time) = self.editing else { return false };
                let path: Box<[Box<str>]> = self
                    .parent
                    .split('/')
                    .chain(self.name.split('/'))
                    .map(str::trim)
                    .filter(|p| !p.is_empty())
                    .map(Box::from)
                    .collect();
                if self.name.trim().is_empty() || path.is_empty() {
                    return false;
                }
                on_change.emit(StartChange::Create {
                    path,
                    time: start_before(time),
                });
                self.editing = None;
            }
            TimelineMessage::Remove(album) => {
                on_change.emit(StartChange::Remove { album });
                self.editing = None;
            }
            TimelineMessage::More(start) => *self.shown.entry(start).or_insert(PAGE) += PAGE,
            TimelineMessage::Preview(key, url) => {
                self.previews.insert(key, url);
            }
        }
        true
    }

    /// Reads the previews of the shown files of the opened blocks that are not read yet, one after the other (only the
    /// start of each file is read).
    fn rendered(&mut self, ctx: &Context<Self>, _first_render: bool) {
        let files = &ctx.props().files;
        let mut wanted = Vec::new();
        for block in blocks(files) {
            let start = block.files[0].time as i64;
            if !self.expanded.contains(&start) {
                continue;
            }
            let shown = self.shown.get(&start).copied().unwrap_or(PAGE);
            for file in block.files.iter().take(shown) {
                let key = file.key();
                if !self.previews.contains_key(&key) {
                    if file.source.is_null() || file.source.is_undefined() || file.is_video() {
                        self.previews.insert(key, None);
                    } else {
                        // marked as asked for, so that the next rendering does not read it again
                        self.previews.insert(key.clone(), None);
                        wanted.push((key, file.source.clone()));
                    }
                }
            }
        }
        if wanted.is_empty() {
            return;
        }
        let link = ctx.link().clone();
        spawn_local(async move {
            for (key, source) in wanted {
                let url = match fs::get_file(&source).await {
                    Ok(file) => exif_thumb::object_url(&file).await,
                    Err(_) => None,
                };
                link.send_message(TimelineMessage::Preview(key, url));
            }
        });
    }

    fn destroy(&mut self, _ctx: &Context<Self>) {
        for url in self.previews.values().flatten() {
            let _ = web_sys::Url::revoke_object_url(url);
        }
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        let props = ctx.props();
        if props.files.is_empty() {
            return html! {};
        }
        let names = |id: &str| {
            props
                .albums
                .iter()
                .find(|a| &*a.id == id)
                .map(|a| a.name.to_string())
                .unwrap_or_else(|| id.to_string())
        };
        let first = props.files[0].time;
        html! {
            <Stack gutter=true>
                <div class="result-hint">
                    {"Die hochgeladenen, noch nicht committeten Dateien nach Aufnahmezeit. «Album beginnt hier» setzt die \
                      Auto-Add-Zeit des Albums sofort auf dem Server (gilt auch für spätere Importe), die Dateien werden \
                      danach neu zugeordnet. In der Vorschau eines Blocks lässt ein Klick auf ein Bild das Album dort \
                      beginnen."}
                </div>
                {for blocks(&props.files).into_iter().map(|block| self.block(ctx, &block, first, &names))}
            </Stack>
        }
    }
}

impl Timeline {
    fn block(&self, ctx: &Context<Self>, block: &Block, first: f64, names: &dyn Fn(&str) -> String) -> Html {
        let props = ctx.props();
        let link = ctx.link();
        let start = block.files[0].time;
        let end = block.files[block.files.len() - 1].time;
        let key = start as i64;
        let expanded = self.expanded.contains(&key);
        let range = if locale::date(start as i64) == locale::date(end as i64) {
            format!("{} – {}", locale::day_time(start as i64), locale::time(end as i64))
        } else {
            format!("{} – {}", locale::day_time(start as i64), locale::day_time(end as i64))
        };
        let title = match block.album {
            Some(album) => names(album),
            None => "Ohne Album".to_string(),
        };
        let class = if block.album.is_some() {
            "import-block"
        } else {
            "import-block import-block-none"
        };
        let edit_start = link.callback(move |_| TimelineMessage::Edit(Some(start)));
        let toggle = link.callback(move |_| TimelineMessage::Toggle(key));
        // the choice stands under the file it was opened for (in a long list of files the head of the block may be far
        // away), or under the head while the files are hidden
        let editing = self.editing.filter(|t| block.files.iter().any(|f| f.time == *t));
        let editor = |time: f64| self.editor(ctx, time, block.album, first, names);
        let head_editor = editing.filter(|_| !expanded).map(editor);
        let files = expanded.then(|| {
            let shown = self.shown.get(&key).copied().unwrap_or(PAGE).min(block.files.len());
            // files of the same second (a series): the choice comes once, after the first of them
            let at = editing.and_then(|t| block.files.iter().position(|f| f.time == t));
            let more = (shown < block.files.len()).then(|| {
                let onclick = link.callback(move |_| TimelineMessage::More(key));
                html! {
                    <Button variant={ButtonVariant::Link} size={ButtonSize::Small} {onclick}
                        label={format!("Weitere anzeigen ({shown} von {})", block.files.len())}/>
                }
            });
            html! {
                <>
                    <div class="import-tiles">
                        {for block.files.iter().take(shown).enumerate().map(|(i, file)| {
                            let time = file.time;
                            let onclick = link.callback(move |_| TimelineMessage::Edit(Some(time)));
                            let preview = match self.previews.get(&file.key()) {
                                Some(Some(url)) => html! {<img src={url.to_string()} alt=""/>},
                                _ if file.is_video() => html! {<span class="import-tile-none">{"Video"}</span>},
                                _ => html! {<span class="import-tile-none">{"keine Vorschau"}</span>},
                            };
                            let class = if editing == Some(time) { "import-tile import-tile-chosen" } else { "import-tile" };
                            html! {
                                <>
                                    <button {class} title={format!("{} – ab hier", file.name)} disabled={props.busy}
                                        {onclick}>
                                        {preview}
                                        <span class="import-tile-time">{locale::time(time as i64)}</span>
                                    </button>
                                    if at == Some(i) {
                                        <div class="import-tiles-editor">{editor(time)}</div>
                                    }
                                </>
                            }
                        })}
                    </div>
                    {more}
                </>
            }
        });
        html! {
            <div {class} key={key.to_string()}>
                <div><strong>{title}</strong></div>
                <div class="result-hint">{format!("{range} · {}", count(block.files.len()))}</div>
                <Flex space_items={[SpaceItems::Small]}>
                    <FlexItem>
                        <Button variant={ButtonVariant::Secondary} size={ButtonSize::Small} disabled={props.busy}
                            onclick={edit_start} label="Album beginnt hier"/>
                    </FlexItem>
                    <FlexItem>
                        <Button variant={ButtonVariant::Link} size={ButtonSize::Small} onclick={toggle}
                            label={if expanded { "Vorschau verbergen" } else { "Vorschau zeigen" }}/>
                    </FlexItem>
                </Flex>
                {head_editor}
                {files}
            </div>
        }
    }

    /// The choice of the album that starts with the file of `time`.
    fn editor(
        &self,
        ctx: &Context<Self>,
        time: f64,
        current: Option<&str>,
        first: f64,
        names: &dyn Fn(&str) -> String,
    ) -> Html {
        let props = ctx.props();
        let link = ctx.link();
        let mut albums: Vec<&AlbumInfo> = props.albums.iter().collect();
        albums.sort_by(|a, b| b.path.cmp(&a.path));
        let on_album = link.callback(|v: Option<String>| TimelineMessage::Album(v.unwrap_or_default()));
        let apply = link.callback(|_| TimelineMessage::Apply);
        let cancel = link.callback(|_| TimelineMessage::Edit(None));
        // the start of the current album can be taken away only if it lies within this import: an album that started
        // before is not touched by it
        let remove = current
            .filter(|album| {
                props
                    .albums
                    .iter()
                    .any(|a| &*a.id == *album && a.autoadd.iter().any(|t| *t >= start_before(first)))
            })
            .map(|album| {
                let id: Box<str> = album.into();
                let onclick = link.callback(move |_| TimelineMessage::Remove(id.clone()));
                html_nested! {
                    <FlexItem>
                        <Button variant={ButtonVariant::Link} size={ButtonSize::Small} disabled={props.busy} {onclick}
                            label={format!("Auto-Add von «{}» entfernen", names(album))}/>
                    </FlexItem>
                }
            });
        let create = props.may_create_albums.then(|| {
            let on_parent = link.callback(|v: Option<String>| TimelineMessage::Parent(v.unwrap_or_default()));
            let on_name = link.callback(TimelineMessage::Name);
            let onclick = link.callback(|_| TimelineMessage::Create);
            html! {
                <Flex space_items={[SpaceItems::Small]}>
                    <FlexItem>
                        <FormSelect<String> value={Some(self.parent.clone())} onchange={on_parent}>
                            {for props.parents.iter().map(|p| html_nested! {
                                <FormSelectOption<String> value={p.to_string()}
                                    description={if p.is_empty() { "(oberste Ebene)".to_string() } else { p.to_string() }}/>
                            })}
                        </FormSelect<String>>
                    </FlexItem>
                    <FlexItem>
                        <TextInput placeholder="Name des neuen Albums" value={self.name.clone()} onchange={on_name}/>
                    </FlexItem>
                    <FlexItem>
                        <Button variant={ButtonVariant::Secondary} size={ButtonSize::Small}
                            disabled={props.busy || self.name.trim().is_empty()} {onclick} label="Neues Album ab hier"/>
                    </FlexItem>
                </Flex>
            }
        });
        html! {
            <div class="import-editor">
                <Stack gutter=true>
                    <div>{format!("Ab {}:", locale::day_time(time as i64))}</div>
                    <Flex space_items={[SpaceItems::Small]}>
                        <FlexItem>
                            <FormSelect<String> value={Some(self.album.clone())} onchange={on_album}
                                placeholder="Album wählen">
                                {for albums.iter().map(|a| html_nested! {
                                    <FormSelectOption<String> value={a.id.to_string()} description={a.path.join("/")}/>
                                })}
                            </FormSelect<String>>
                        </FlexItem>
                        <FlexItem>
                            <Button variant={ButtonVariant::Primary} size={ButtonSize::Small}
                                disabled={props.busy || self.album.is_empty()} onclick={apply} label="Album beginnt hier"/>
                        </FlexItem>
                        {for remove}
                        <FlexItem>
                            <Button variant={ButtonVariant::Link} size={ButtonSize::Small} onclick={cancel} label="Abbrechen"/>
                        </FlexItem>
                    </Flex>
                    {for create}
                </Stack>
            </div>
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{album_at, blocks, start_before, TimelineFile, PAUSE_MS};
    use crate::pages::import::AlbumInfo;

    fn album(id: &str, autoadd: &[f64]) -> AlbumInfo {
        AlbumInfo {
            id: id.into(),
            name: id.into(),
            path: Box::new([id.into()]),
            autoadd: autoadd.into(),
        }
    }

    #[test]
    fn the_album_is_the_one_with_the_latest_autoadd_before_the_time() {
        let albums = [album("a", &[100.0]), album("b", &[200.0, 50.0])];
        assert_eq!(album_at(&albums, 40.0), None);
        assert_eq!(album_at(&albums, 60.0).as_deref(), Some("b"));
        assert_eq!(album_at(&albums, 150.0).as_deref(), Some("a"));
        // the time itself still belongs to the album before, as on the server
        assert_eq!(album_at(&albums, 200.0).as_deref(), Some("a"));
        assert_eq!(album_at(&albums, start_before(200.0) + 2.0).as_deref(), Some("b"));
        assert_eq!(album_at(&albums, 200.0 + 1.0).as_deref(), Some("b"));
    }

    #[test]
    fn a_new_block_starts_with_another_album_or_after_a_pause() {
        let file = |time: f64, album: Option<&str>| TimelineFile {
            time,
            name: "x".into(),
            album: album.map(Box::from),
            source: wasm_bindgen::JsValue::NULL,
        };
        let files = [
            file(0.0, Some("a")),
            file(1000.0, Some("a")),
            file(2000.0, Some("b")),
            file(2000.0 + PAUSE_MS + 1.0, Some("b")),
            file(2000.0 + PAUSE_MS + 2.0, None),
        ];
        let sizes: Vec<(Option<&str>, usize)> = blocks(&files).iter().map(|b| (b.album, b.files.len())).collect();
        assert_eq!(sizes, [(Some("a"), 2), (Some("b"), 1), (Some("b"), 1), (None, 1)]);
        assert!(blocks(&[]).is_empty());
    }
}
