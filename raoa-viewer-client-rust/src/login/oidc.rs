//! Sign-in with an OpenID Connect provider by redirect: authorization code with PKCE, no client secret.
//!
//! `start` sends the browser to the provider; the provider returns to `<base>auth/callback/<provider>`, where
//! `finish` exchanges the code for the ID token. The page to return to and the PKCE verifier wait in
//! `sessionStorage` under the `state` nonce, so the address that comes back carries nothing but code and state.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use gloo::storage::{SessionStorage, Storage};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::{form_urlencoded, Url};

/// Why a sign-in with a provider failed. The text is made when it is shown.
#[derive(Debug, thiserror::Error)]
pub enum OidcError {
    #[error("no window")]
    NoWindow,
    #[error("no secure random source in this browser")]
    NoRandomSource,
    #[error("the address of the page is unknown")]
    UnknownAddress,
    #[error("invalid authorization address: {0}")]
    InvalidAuthorizationAddress(url::ParseError),
    #[error("The provider does not answer (or does not allow the browser to ask, CORS): {0}")]
    ProviderUnreachable(reqwest::Error),
    #[error("The provider answers {status} at {address}")]
    DiscoveryRefused {
        status: reqwest::StatusCode,
        address: Box<str>,
    },
    #[error("The configuration of the provider is not readable: {0}")]
    DiscoveryUnreadable(reqwest::Error),
    #[error("The browser does not store the sign-in state: {0}")]
    StateNotStored(gloo::storage::errors::StorageError),
    #[error("The browser refuses the redirect")]
    RedirectRefused,
    #[error("The sign-in was not started in this browser tab (or was already used).")]
    NotStarted,
    #[error("The answer belongs to another provider.")]
    WrongProvider,
    #[error("The provider does not answer: {0}")]
    TokenEndpointUnreachable(reqwest::Error),
    #[error("The provider refuses the code ({status}): {text}")]
    CodeRefused {
        status: reqwest::StatusCode,
        text: Box<str>,
    },
    #[error("The answer of the provider is not readable: {0}")]
    TokenAnswerUnreadable(reqwest::Error),
    #[error("The provider sent no ID token (is the scope openid allowed for the client?).")]
    NoIdToken,
}

const SCOPE: &str = "openid profile email";

#[derive(Debug, Deserialize)]
struct Discovery {
    authorization_endpoint: Box<str>,
    token_endpoint: Box<str>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Pending {
    provider: Box<str>,
    verifier: Box<str>,
    target: Box<str>,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    id_token: Option<Box<str>>,
}

fn pending_key(state: &str) -> String {
    format!("raoa.oidc.{state}")
}

/// Random text from the secure random source of the browser.
fn random_text(bytes: usize) -> Result<Box<str>, OidcError> {
    let mut buffer = vec![0u8; bytes];
    web_sys::window()
        .ok_or(OidcError::NoWindow)?
        .crypto()
        .map_err(|_| OidcError::NoRandomSource)?
        .get_random_values_with_u8_array(&mut buffer)
        .map_err(|_| OidcError::NoRandomSource)?;
    Ok(URL_SAFE_NO_PAD.encode(buffer).into())
}

/// The PKCE challenge of a verifier (method S256).
pub fn challenge(verifier: &str) -> Box<str> {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())).into()
}

/// The address of the provider where the user signs in.
pub fn authorization_url(
    endpoint: &str,
    client_id: &str,
    redirect_uri: &str,
    state: &str,
    challenge: &str,
) -> Result<Box<str>, OidcError> {
    let mut url = Url::parse(endpoint).map_err(OidcError::InvalidAuthorizationAddress)?;
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("scope", SCOPE)
        .append_pair("state", state)
        .append_pair("code_challenge", challenge)
        .append_pair("code_challenge_method", "S256");
    Ok(String::from(url).into())
}

/// The body of the request that exchanges the code for tokens.
pub fn token_request_body(client_id: &str, redirect_uri: &str, code: &str, verifier: &str) -> Box<str> {
    form_urlencoded::Serializer::new(String::new())
        .append_pair("grant_type", "authorization_code")
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("code", code)
        .append_pair("code_verifier", verifier)
        .finish()
        .into()
}

/// Where the provider sends the user back to: the callback page of this client for the provider.
pub fn redirect_uri(provider_id: &str) -> Result<Box<str>, OidcError> {
    let base = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.base_uri().ok().flatten())
        .ok_or(OidcError::UnknownAddress)?;
    Ok(callback_address(&base, provider_id))
}

fn callback_address(base: &str, provider_id: &str) -> Box<str> {
    let base = base.split(['?', '#']).next().unwrap_or(base);
    let base = if base.ends_with('/') {
        base.to_string()
    } else {
        format!("{base}/")
    };
    format!("{base}auth/callback/{provider_id}").into()
}

async fn discover(issuer: &str) -> Result<Discovery, OidcError> {
    let address = format!("{}/.well-known/openid-configuration", issuer.trim_end_matches('/'));
    let response = reqwest::get(&address).await.map_err(OidcError::ProviderUnreachable)?;
    if !response.status().is_success() {
        return Err(OidcError::DiscoveryRefused {
            status: response.status(),
            address: address.into(),
        });
    }
    response.json().await.map_err(OidcError::DiscoveryUnreadable)
}

/// Sends the browser to the provider. The page to come back to is the current one.
pub async fn start(provider_id: &str, issuer: &str, client_id: &str) -> Result<(), OidcError> {
    let discovery = discover(issuer).await?;
    let state = random_text(24)?;
    let verifier = random_text(48)?;
    let window = web_sys::window().ok_or(OidcError::NoWindow)?;
    let target = window.location().href().map_err(|_| OidcError::UnknownAddress)?;
    SessionStorage::set(
        pending_key(&state),
        Pending {
            provider: provider_id.into(),
            verifier: verifier.clone(),
            target: target.into(),
        },
    )
    .map_err(OidcError::StateNotStored)?;
    let address = authorization_url(
        &discovery.authorization_endpoint,
        client_id,
        &redirect_uri(provider_id)?,
        &state,
        &challenge(&verifier),
    )?;
    window
        .location()
        .assign(&address)
        .map_err(|_| OidcError::RedirectRefused)
}

/// The second half: checks `state`, exchanges the code. Returns the ID token and the page to go back to.
pub async fn finish(
    provider_id: &str,
    issuer: &str,
    client_id: &str,
    code: &str,
    state: &str,
) -> Result<(Box<str>, Box<str>), OidcError> {
    let key = pending_key(state);
    let pending: Pending = SessionStorage::get(&key).map_err(|_| OidcError::NotStarted)?;
    SessionStorage::delete(&key);
    if &*pending.provider != provider_id {
        return Err(OidcError::WrongProvider);
    }
    let discovery = discover(issuer).await?;
    let body = token_request_body(client_id, &redirect_uri(provider_id)?, code, &pending.verifier);
    let response = reqwest::Client::new()
        .post(&*discovery.token_endpoint)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(String::from(body))
        .send()
        .await
        .map_err(OidcError::TokenEndpointUnreachable)?;
    if !response.status().is_success() {
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        return Err(OidcError::CodeRefused {
            status,
            text: text.into(),
        });
    }
    let tokens: TokenResponse = response.json().await.map_err(OidcError::TokenAnswerUnreadable)?;
    let token = tokens.id_token.ok_or(OidcError::NoIdToken)?;
    Ok((token, pending.target))
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn challenge_of_the_example_in_rfc_7636() {
        assert_eq!(
            &*challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }
    #[test]
    fn authorization_address_has_every_parameter() {
        let url = authorization_url(
            "https://login.example.org/authorize",
            "client 1",
            "https://viewer.example.org/next/auth/callback/pocket",
            "s1",
            "c1",
        )
        .unwrap();
        let url = Url::parse(&url).unwrap();
        let query: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(url.path(), "/authorize");
        assert_eq!(query["response_type"], "code");
        assert_eq!(query["client_id"], "client 1");
        assert_eq!(
            query["redirect_uri"],
            "https://viewer.example.org/next/auth/callback/pocket"
        );
        assert_eq!(query["scope"], "openid profile email");
        assert_eq!(query["state"], "s1");
        assert_eq!(query["code_challenge"], "c1");
        assert_eq!(query["code_challenge_method"], "S256");
    }
    #[test]
    fn authorization_address_keeps_existing_parameters() {
        let url = authorization_url("https://p.example/auth?tenant=a", "c", "r", "s", "x").unwrap();
        assert!(url.contains("tenant=a&response_type=code"));
    }
    #[test]
    fn token_request_is_form_encoded() {
        let body = token_request_body("c", "https://v/cb?x", "a b", "v");
        assert!(body.contains("grant_type=authorization_code"));
        assert!(body.contains("redirect_uri=https%3A%2F%2Fv%2Fcb%3Fx"));
        assert!(body.contains("code=a+b"));
        assert!(body.contains("code_verifier=v"));
    }
    #[test]
    fn callback_address_follows_the_base() {
        assert_eq!(
            &*callback_address("https://v.example/next/", "pocket"),
            "https://v.example/next/auth/callback/pocket"
        );
        assert_eq!(
            &*callback_address("https://v.example/next?x#y", "p"),
            "https://v.example/next/auth/callback/p"
        );
    }
}
