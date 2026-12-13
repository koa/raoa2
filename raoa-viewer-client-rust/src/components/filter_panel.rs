use crate::{
    filter::{Facets, REDUCE_STEPS},
    pages::app::{
        params::{FilterParams, MediaKind},
        routing::AppRoute,
    },
};
use chrono::{DateTime, Locale, Local, Utc};
use std::rc::Rc;
use wasm_bindgen::JsCast;
use web_sys::{HtmlSelectElement};
use yew::{function_component, html, Callback, Event, Html, MouseEvent, Properties, TargetCast};
use yew_nested_router::prelude::use_router;

#[derive(Properties, PartialEq)]
pub struct FilterPanelProps {
    pub filter: FilterParams,
    pub facets: Rc<Facets>,
}

fn day_label(start: i64) -> String {
    DateTime::<Utc>::from_timestamp_millis(start)
        .map(|t| {
            let local: DateTime<Local> = t.into();
            local.format_localized("%a, %-d. %B %Y", Locale::de_CH).to_string()
        })
        .unwrap_or_default()
}

/// The settings that narrow the album down. Every change replaces the address (the filter lives in the URL), the
/// album page and the single view read it from there.
#[function_component]
pub fn FilterPanel(props: &FilterPanelProps) -> Html {
    let router = use_router::<AppRoute>();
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

    let media_button = |label: &str, kind: Option<MediaKind>, count: usize| {
        let active = filter.media == kind;
        let apply = change(Rc::new(move |f: FilterParams| f.with_media(kind)));
        let onclick = Callback::from(move |_: MouseEvent| apply.emit(()));
        let class = if active { "pf-v6-c-button pf-m-primary pf-m-small" } else { "pf-v6-c-button pf-m-secondary pf-m-small" };
        html! {<button type="button" {class} {onclick}>{format!("{label} ({count})")}</button>}
    };
    let media = if facets.photos > 0 && facets.videos > 0 || filter.media.is_some() {
        html! {
            <div class="filter-group" role="group" aria-label="Medientyp">
                {media_button("Alle", None, facets.photos + facets.videos)}
                {media_button("Fotos", Some(MediaKind::Photo), facets.photos)}
                {media_button("Videos", Some(MediaKind::Video), facets.videos)}
            </div>
        }
    } else {
        html! {}
    };

    let day = {
        let apply = change.clone();
        let selected = filter.day();
        let onchange = Callback::from(move |e: Event| {
            let value = e.target_unchecked_into::<HtmlSelectElement>().value();
            let day = value.parse::<i64>().ok();
            apply(Rc::new(move |f: FilterParams| f.with_day(day))).emit(());
        });
        html! {
            <label class="filter-group">{"Tag "}
                <select {onchange}>
                    <option value="" selected={selected.is_none()}>{format!("Alle Tage ({})", facets.days.iter().map(|d| d.1).sum::<usize>())}</option>
                    {for facets.days.iter().map(|(start, count)| html!{
                        <option value={start.to_string()} selected={selected == Some(*start)}>{format!("{} ({count})", day_label(*start))}</option>
                    })}
                </select>
            </label>
        }
    };
    let day = if facets.days.len() > 1 || filter.day().is_some() { day } else { html! {} };

    let reduce = {
        let apply = change.clone();
        let current = filter.reduce.unwrap_or(0);
        let onchange = Callback::from(move |e: Event| {
            let step = e.target_unchecked_into::<HtmlSelectElement>().value().parse::<u32>().unwrap_or(0);
            apply(Rc::new(move |f: FilterParams| f.with_reduce(step))).emit(());
        });
        html! {
            <label class="filter-group">{"Anzahl Fotos reduzieren: höchstens eines pro "}
                <select {onchange}>
                    {for REDUCE_STEPS.iter().map(|(step, label)| html!{
                        <option value={step.to_string()} selected={current == *step}>{*label}</option>
                    })}
                </select>
            </label>
        }
    };

    let tags = if facets.keywords.is_empty() {
        html! {}
    } else {
        let selected = filter.keyword_list().to_vec();
        let combine = {
            let apply = change.clone();
            let or = filter.combine_or();
            let onchange = Callback::from(move |e: Event| {
                let or = e.target_unchecked_into::<HtmlSelectElement>().value() == "o";
                apply(Rc::new(move |f: FilterParams| f.with_combine_or(or))).emit(());
            });
            if selected.len() > 1 {
                html! {
                    <select {onchange} aria-label="Verknüpfung der Tags">
                        <option value="a" selected={!or}>{"alle gewählten"}</option>
                        <option value="o" selected={or}>{"mindestens eines"}</option>
                    </select>
                }
            } else {
                html! {}
            }
        };
        html! {
            <div class="filter-group" role="group" aria-label="Tags">
                {for facets.keywords.iter().map(|(keyword, count)| {
                    let active = selected.contains(keyword);
                    let name = keyword.clone();
                    let apply = change(Rc::new(move |f: FilterParams| f.toggle_keyword(&name)));
                    let onclick = Callback::from(move |_: MouseEvent| apply.emit(()));
                    let class = if active { "pf-v6-c-button pf-m-primary pf-m-small" } else { "pf-v6-c-button pf-m-secondary pf-m-small" };
                    html! {<button type="button" {class} {onclick} aria-pressed={active.to_string()}>{format!("{keyword} ({count})")}</button>}
                })}
                {combine}
            </div>
        }
    };

    let reset = if filter.is_empty() {
        html! {}
    } else {
        let apply = change(Rc::new(|_| FilterParams::default()));
        let onclick = Callback::from(move |_: MouseEvent| apply.emit(()));
        html! {<button type="button" class="pf-v6-c-button pf-m-link pf-m-small" {onclick}>{"Filter zurücksetzen"}</button>}
    };
    let active = filter.active();
    let summary = if active == 0 { "Filter".to_string() } else { format!("Filter ({active} aktiv)") };
    html! {
        <details class="filter-panel" open={active > 0}>
            <summary>{summary}</summary>
            <div class="filter-body">
                {media}
                {day}
                {tags}
                {reduce}
                {reset}
            </div>
        </details>
    }
}
