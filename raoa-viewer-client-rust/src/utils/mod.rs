pub mod availability;
pub mod iterator;
pub mod live;
pub mod online;
pub mod locale;
pub mod storage;
pub mod swiper;
pub mod unsaved;

pub fn host() -> String {
    let location = web_sys::window().unwrap().location();
    let host = location.host().unwrap();
    let protocol = location.protocol().unwrap();
    format!("{protocol}//{host}")
}
