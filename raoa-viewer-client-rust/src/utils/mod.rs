pub mod availability;
pub mod exif_thumb;
pub mod fs;
pub mod git_id;
pub mod live;
pub mod locale;
pub mod online;
pub mod shared;
pub mod storage;
pub mod swiper;
pub mod unsaved;
pub mod watch;

pub fn host() -> String {
    let location = web_sys::window().unwrap().location();
    let host = location.host().unwrap();
    let protocol = location.protocol().unwrap();
    format!("{protocol}//{host}")
}
