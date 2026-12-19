use crate::pages::app::App;

mod cast;
mod components;
mod download;
mod data;
mod error;
mod filter;
mod membership;
mod login;
mod model;
mod pending;
mod pages;
mod serde;
mod utils;

#[cfg(not(debug_assertions))]
const LOG_LEVEL: log::Level = log::Level::Info;
#[cfg(debug_assertions)]
const LOG_LEVEL: log::Level = log::Level::Trace;

pub fn main() {
    // only the messages of this crate: the router logs "Notify listeners" at info level on every navigation
    wasm_logger::init(wasm_logger::Config::new(LOG_LEVEL).module_prefix(module_path!()));
    yew::Renderer::<App>::new().render();
}
