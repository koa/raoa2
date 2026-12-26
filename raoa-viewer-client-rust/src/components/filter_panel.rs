use crate::{
    filter::{Facets, REDUCE_STEPS},
    pages::app::{
        params::{FilterParams, MediaKind},
        routing::AppRoute,
    },
};
use patternfly_yew::prelude::{
    Button, ButtonSize, ButtonVariant, Flex, FlexItem, FlexModifier, FormSelect, FormSelectOption, SpaceItems,
    ToggleGroup, ToggleGroupItem,
};
use std::rc::Rc;
use yew::{html, html_nested, Callback, Component, Context, ContextHandle, Html, MouseEvent, Properties};
use yew_nested_router::prelude::RouterContext;

#[derive(Properties, PartialEq)]
pub struct FilterPanelProps {
    pub filter: FilterParams,
    pub facets: Rc<Facets>,
}

fn day_label(start: i64) -> String {
    crate::utils::locale::day_short(start)
}

/// The settings that narrow the album down. Every change replaces the address (the filter lives in the URL), the
/// album page and the single view read it from there.
pub struct FilterPanel {
    router: Option<RouterContext<AppRoute>>,
    _router: Option<ContextHandle<RouterContext<AppRoute>>>,
}

pub enum FilterPanelMessage {
    Router(RouterContext<AppRoute>),
}

impl Component for FilterPanel {
    type Message = FilterPanelMessage;
    type Properties = FilterPanelProps;

    fn create(ctx: &Context<Self>) -> Self {
        let (router, handle) = match ctx
            .link()
            .context::<RouterContext<AppRoute>>(ctx.link().callback(FilterPanelMessage::Router))
        {
            Some((router, handle)) => (Some(router), Some(handle)),
            None => (None, None),
        };
        Self {
            router,
            _router: handle,
        }
    }

    fn update(&mut self, _ctx: &Context<Self>, msg: Self::Message) -> bool {
        let FilterPanelMessage::Router(router) = msg;
        self.router = Some(router);
        true
    }

    fn view(&self, ctx: &Context<Self>) -> Html {
        self.draw(ctx.props())
    }
}

impl FilterPanel {
    fn draw(&self, props: &FilterPanelProps) -> Html {
        let router = self.router.clone();
        let filter = props.filter.clone();
        let facets = &props.facets;
        let change = {
            let router = router.clone();
            move |update: Rc<dyn Fn(FilterParams) -> FilterParams>| {
                let router = router.clone();
                Callback::from(move |_: ()| {
                    if let Some(router) = &router {
                        if let Some(route) = router.active_target.as_ref().and_then(|r| r.with_filter(|f| update(f))) {
                            router.replace(route);
                        }
                    }
                })
            }
        };

        let media_item = |label: &str, kind: Option<MediaKind>, count: usize| {
            let apply = change(Rc::new(move |f: FilterParams| f.with_media(kind)));
            let onchange = Callback::from(move |_: ()| apply.emit(()));
            html_nested! {<ToggleGroupItem text={format!("{label} ({count})")} selected={filter.media == kind} {onchange}/>}
        };
        let media = if facets.photos > 0 && facets.videos > 0 || filter.media.is_some() {
            Some(html_nested! {
                <FlexItem>
                    <ToggleGroup>
                        {media_item("Alle", None, facets.photos + facets.videos)}
                        {media_item("Fotos", Some(MediaKind::Photo), facets.photos)}
                        {media_item("Videos", Some(MediaKind::Video), facets.videos)}
                    </ToggleGroup>
                </FlexItem>
            })
        } else {
            None
        };

        let day_chips = {
            let selected = filter.day();
            let chip = |label: String, value: Option<i64>| {
                let apply = change(Rc::new(move |f: FilterParams| f.with_day(value)));
                let onclick = Callback::from(move |_: MouseEvent| apply.emit(()));
                let variant = if selected == value {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Secondary
                };
                html! {<Button {variant} size={ButtonSize::Small} {onclick} label={label}/>}
            };
            (facets.days.len() > 1 || filter.day().is_some()).then(|| {
                html! {<>
                    {chip("Alle Tage".to_string(), None)}
                    {for facets.days.iter().map(|(start, _)| chip(day_label(*start), Some(*start)))}
                </>}
            })
        };

        let reduce = {
            let apply = change.clone();
            let current = filter.reduce.unwrap_or(0);
            let onchange = Callback::from(move |value: Option<String>| {
                let step = value.and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
                apply(Rc::new(move |f: FilterParams| f.with_reduce(step))).emit(());
            });
            html_nested! {
                <FlexItem>
                    <label for="filter-reduce">{"Anzahl Fotos reduzieren: höchstens eines pro "}</label>
                    <FormSelect<String> id="filter-reduce" value={Some(current.to_string())} {onchange}>
                        {for REDUCE_STEPS.iter().map(|(step, label)| html_nested!{
                            <FormSelectOption<String> value={step.to_string()} description={label.to_string()}/>
                        })}
                    </FormSelect<String>>
                </FlexItem>
            }
        };

        // the own stars: shown once there is one (or while the filter is on, so it can be switched off)
        let star_chip = (facets.starred > 0 || filter.only_starred()).then(|| {
            let only = filter.only_starred();
            let apply = change(Rc::new(move |f: FilterParams| f.with_only_starred(!only)));
            let onclick = Callback::from(move |_: MouseEvent| apply.emit(()));
            let variant = if only {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Secondary
            };
            html! {
                <Button {variant} size={ButtonSize::Small} {onclick}
                    label={format!("\u{2605} Nur mit Stern ({})", facets.starred)}/>
            }
        });

        let selected_keywords = filter.keyword_list().to_vec();
        let tag_chips = (!facets.keywords.is_empty()).then(|| {
        html! {<>
            {for facets.keywords.iter().map(|(keyword, count)| {
                let active = selected_keywords.contains(keyword);
                let name = keyword.clone();
                let apply = change(Rc::new(move |f: FilterParams| f.toggle_keyword(&name)));
                let onclick = Callback::from(move |_: MouseEvent| apply.emit(()));
                let variant = if active { ButtonVariant::Primary } else { ButtonVariant::Secondary };
                html! {<Button {variant} size={ButtonSize::Small} {onclick} label={format!("{keyword} ({count})")}/>}
            })}
        </>}
    });
        let combine = (selected_keywords.len() > 1).then(|| {
        let apply = change.clone();
        let or = filter.combine_or();
        let onchange = Callback::from(move |value: Option<String>| {
            let or = value.as_deref() == Some("o");
            apply(Rc::new(move |f: FilterParams| f.with_combine_or(or))).emit(());
        });
        html_nested! {
            <FlexItem>
                <label for="filter-combine">{"Mehrere Tags: "}</label>
                <FormSelect<String> id="filter-combine" value={Some(if or { "o" } else { "a" }.to_string())} {onchange}>
                    <FormSelectOption<String> value="a" description="alle gewählten"/>
                    <FormSelectOption<String> value="o" description="mindestens eines"/>
                </FormSelect<String>>
            </FlexItem>
        }
    });

        let reset = if filter.is_empty() {
            None
        } else {
            let apply = change(Rc::new(|_| FilterParams::default()));
            let onclick = Callback::from(move |_: MouseEvent| apply.emit(()));
            Some(
                html_nested! {<FlexItem><Button variant={ButtonVariant::Link} size={ButtonSize::Small} {onclick} label="Filter zurücksetzen"/></FlexItem>},
            )
        };
        let total = facets.photos + facets.videos;
        html! {
            <div class="filter-panel">
                <p class="filter-count">{format!("{total} Medien im Album")}</p>
                <div class="chip-row">
                    {star_chip}
                    {day_chips}
                    {tag_chips}
                </div>
                <Flex space_items={[SpaceItems::Medium]} modifiers={[FlexModifier::Column]}>
                    {for media}
                    {for combine}
                    {for Some(reduce)}
                </Flex>
                {reset.map(|item| html! {<Flex>{item}</Flex>})}
            </div>
        }
    }
}
