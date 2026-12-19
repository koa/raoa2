//! The signed-in session: the raw ID token and its expiry.
//!
//! The browser does not check the signature (the server does); it only needs `exp` to know when to sign in
//! again. The payload is read on its own with `serde_json`: a library that parses the whole header and all
//! registered claims refuses tokens of some providers (an `aud` that is a list, an algorithm like `EdDSA`),
//! which showed as a sign-in that is dropped at once.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::Deserialize;

/// Seconds since 1970, as in the claim `exp`.
pub type SecondsSinceEpoch = u64;

#[derive(Debug, Clone, PartialEq)]
pub struct UserSessionData {
    token: Box<str>,
    valid_until: Option<SecondsSinceEpoch>,
}

#[derive(Deserialize)]
struct Payload {
    /// Some providers write a whole number as `1.7e9` or with decimals.
    exp: Option<f64>,
}

/// The expiry of a token without checking anything else; `None` if it is not a token or has no `exp`.
fn expiry(token: &str) -> Option<SecondsSinceEpoch> {
    let payload = token.split('.').nth(1)?;
    let bytes = URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;
    let exp = serde_json::from_slice::<Payload>(&bytes).ok()?.exp?;
    (exp.is_finite() && exp >= 0.0).then_some(exp as SecondsSinceEpoch)
}

impl UserSessionData {
    pub fn new(token: Box<str>) -> Self {
        let valid_until = expiry(&token);
        UserSessionData { token, valid_until }
    }
    pub fn is_token_valid(&self) -> bool {
        match (
            self.valid_until,
            wasm_timer::SystemTime::now().duration_since(wasm_timer::SystemTime::UNIX_EPOCH),
        ) {
            (Some(valid_until), Ok(now)) => now.as_secs_f64() < valid_until as f64,
            _ => false,
        }
    }

    pub fn jwt(&self) -> &str {
        &self.token
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn token(payload: &str) -> String {
        format!(
            "{}.{}.sig",
            URL_SAFE_NO_PAD.encode(r#"{"alg":"EdDSA","typ":"JWT"}"#),
            URL_SAFE_NO_PAD.encode(payload)
        )
    }

    #[test]
    fn reads_exp_whatever_else_the_token_holds() {
        // aud as a list and an algorithm that the jwt crate does not know: both made the former parser refuse it
        let t = token(r#"{"iss":"https://id","aud":["client"],"sub":"u","exp":1900000000,"iat":1.5e9,"email":"a@b"}"#);
        assert_eq!(expiry(&t), Some(1_900_000_000));
    }
    #[test]
    fn token_without_exp_or_garbage_has_no_expiry() {
        assert_eq!(expiry(&token(r#"{"sub":"u"}"#)), None);
        assert_eq!(expiry("abc"), None);
        assert_eq!(expiry("a.!!!.c"), None);
        assert!(!UserSessionData::new("abc".into()).is_token_valid());
    }
    #[test]
    fn a_token_in_the_past_is_not_valid() {
        assert!(!UserSessionData::new(token(r#"{"exp":1000}"#).into()).is_token_valid());
        assert!(UserSessionData::new(token(r#"{"exp":4000000000}"#).into()).is_token_valid());
    }
}
