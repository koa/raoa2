use js_sys::Reflect;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

/// What the browser keeps for this page: used and available bytes (None if the browser does not tell).
pub async fn storage_estimate() -> Option<(f64, f64)> {
    let storage = Reflect::get(&web_sys::window()?.navigator(), &"storage".into()).ok()?;
    let estimate = Reflect::get(&storage, &"estimate".into()).ok()?;
    let promise = estimate.dyn_ref::<js_sys::Function>()?.call0(&storage).ok()?;
    let result = JsFuture::from(js_sys::Promise::from(promise)).await.ok()?;
    let number = |name: &str| Reflect::get(&result, &JsValue::from_str(name)).ok()?.as_f64();
    Some((number("usage")?, number("quota")?))
}

pub fn size(bytes: f64) -> String {
    const UNITS: [&str; 4] = ["B", "kB", "MB", "GB"];
    let mut value = bytes;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

/// Rough size of a JPEG preview whose longer side is `length` pixels.
pub fn preview_bytes(length: u16) -> f64 {
    let length = f64::from(length);
    length * length * 0.12
}

/// Rough size of the offline copy of `photos` photos with the two preview sizes.
pub fn album_bytes(photos: usize, sizes: &[u16]) -> f64 {
    photos as f64 * sizes.iter().map(|s| preview_bytes(*s)).sum::<f64>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimate_grows_with_photos_and_size() {
        assert!(album_bytes(2000, &[200, 1600]) > album_bytes(1000, &[200, 1600]));
        assert!(preview_bytes(1600) > preview_bytes(800));
        // 1000 photos with 200 px and 1600 px previews: a few hundred megabytes
        let mb = album_bytes(1000, &[200, 1600]) / 1e6;
        assert!((200.0..500.0).contains(&mb), "{mb}");
    }
}
