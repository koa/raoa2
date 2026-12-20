use crate::data::{DataAccess, DataAccessError};
use patternfly_yew::prelude::{Spinner, SpinnerSize};
use std::rc::Rc;
use yew::{html, Callback, Component, Context, ContextHandle, Html, Properties};

#[derive(Clone, PartialEq, Properties)]
pub struct AlbumHeaderProps {
    pub id: String,
}

pub enum AlbumHeaderMessage {
    /// the name of the album with this id (or `None` when the album is not found or not loadable)
    Loaded { id: String, title: Option<Box<str>> },
}

/// The name of the album (the id as long as the album is not known).
pub struct AlbumHeader {
    access: Option<Rc<DataAccess>>,
    title: Option<Box<str>>,
    loading: bool,
    _context: Option<ContextHandle<Rc<DataAccess>>>,
}

impl AlbumHeader {
    fn load(&mut self, ctx: &Context<Self>) {
        self.title = None;
        self.loading = true;
        let id = ctx.props().id.clone();
        let access = self.access.clone();
        ctx.link().send_future(async move {
            let name: Result<Option<Box<str>>, DataAccessError> = match access {
                Some(access) => access
                    .album_data(&id)
                    .await
                    .map(|details| details.map(|d| d.name.clone())),
                None => Ok(None),
            };
            AlbumHeaderMessage::Loaded {
                title: name.ok().flatten(),
                id,
            }
        });
    }
}

impl Component for AlbumHeader {
    type Message = AlbumHeaderMessage;
    type Properties = AlbumHeaderProps;

    fn create(ctx: &Context<Self>) -> Self {
        let (access, context) = match ctx.link().context::<Rc<DataAccess>>(Callback::noop()) {
            Some((access, handle)) => (Some(access), Some(handle)),
            None => (None, None),
        };
        let mut this = Self {
            access,
            title: None,
            loading: false,
            _context: context,
        };
        this.load(ctx);
        this
    }

    fn changed(&mut self, ctx: &Context<Self>, old_props: &Self::Properties) -> bool {
        if old_props.id != ctx.props().id {
            self.load(ctx);
        }
        true
    }

    fn update(&mut self, ctx: &Context<Self>, msg: Self::Message) -> bool {
        let AlbumHeaderMessage::Loaded { id, title } = msg;
        if id != ctx.props().id {
            // the answer for an album that is not shown any more
            return false;
        }
        self.loading = false;
        self.title = Some(title.unwrap_or_else(|| id.into()));
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        match &self.title {
            Some(title) => html! {title.to_string()},
            None if self.loading => html! {<Spinner size={SpinnerSize::Sm}/>},
            None => html! {ctx.props().id.clone()},
        }
    }
}
