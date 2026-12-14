//! Sign-in providers.
//!
//! The sign-in window lists the providers of the server. Each provider has a [`LoginMethod`] that says how the
//! user signs in with it: Google with its own button, any other OpenID Connect provider with a redirect (`oidc`,
//! route `/auth/callback/:provider`, see [`oidc`]).

use crate::model::{ClientProperties, ProviderConfig};
use log::warn;

pub mod google;
pub mod oidc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginProvider {
    pub id: Box<str>,
    pub title: Box<str>,
    pub method: LoginMethod,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoginMethod {
    /// Google Identity Services: the button of Google delivers an ID token.
    GoogleIdentity { client_id: Box<str> },
    /// OpenID Connect with the authorization code (PKCE): redirect to the provider and back.
    Redirect { issuer: Box<str>, client_id: Box<str> },
}

impl LoginProvider {
    fn from_config(config: &ProviderConfig) -> Option<Self> {
        let method = match &*config.kind {
            "google" => LoginMethod::GoogleIdentity {
                client_id: config.client_id.clone(),
            },
            "oidc" if !config.issuer.is_empty() => LoginMethod::Redirect {
                issuer: config.issuer.clone(),
                client_id: config.client_id.clone(),
            },
            other => {
                warn!("Ignoring login provider {}: unknown kind {other}", config.id);
                return None;
            }
        };
        Some(Self {
            id: config.id.clone(),
            title: config.title.clone(),
            method,
        })
    }
}

/// The providers the user can choose from.
pub fn providers(properties: &ClientProperties) -> Vec<LoginProvider> {
    if properties.login_providers.is_empty() {
        return vec![LoginProvider {
            id: "google".into(),
            title: "Google".into(),
            method: LoginMethod::GoogleIdentity {
                client_id: properties.google_client_id.clone(),
            },
        }];
    }
    properties
        .login_providers
        .iter()
        .filter_map(LoginProvider::from_config)
        .collect()
}

#[cfg(test)]
mod test {
    use super::*;

    fn properties(json: &str) -> ClientProperties {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn the_old_config_has_only_google() {
        let found = providers(&properties(r#"{"googleClientId":"abc"}"#));
        assert_eq!(
            found,
            vec![LoginProvider {
                id: "google".into(),
                title: "Google".into(),
                method: LoginMethod::GoogleIdentity {
                    client_id: "abc".into()
                }
            }]
        );
    }
    #[test]
    fn the_list_of_the_server_replaces_the_default() {
        let found = providers(&properties(
            r#"{"googleClientId":"abc","loginProviders":[
                {"id":"work","title":"Firma","kind":"google","clientId":"xyz"}]}"#,
        ));
        assert_eq!(found.len(), 1);
        assert_eq!(&*found[0].id, "work");
        assert_eq!(
            found[0].method,
            LoginMethod::GoogleIdentity {
                client_id: "xyz".into()
            }
        );
    }
    #[test]
    fn oidc_providers_sign_in_by_redirect() {
        let found = providers(&properties(
            r#"{"googleClientId":"abc","loginProviders":[
                {"id":"pocket","title":"Pocket","kind":"oidc","issuer":"https://login.example","clientId":"1"},
                {"id":"broken","title":"B","kind":"oidc","clientId":"2"}]}"#,
        ));
        assert_eq!(found.len(), 1);
        assert_eq!(
            found[0].method,
            LoginMethod::Redirect {
                issuer: "https://login.example".into(),
                client_id: "1".into()
            }
        );
    }
    #[test]
    fn unknown_kinds_are_skipped() {
        let found = providers(&properties(
            r#"{"googleClientId":"abc","loginProviders":[
                {"id":"a","title":"A","kind":"saml","clientId":"1"},
                {"id":"g","title":"G","kind":"google","clientId":"2"}]}"#,
        ));
        assert_eq!(found.len(), 1);
        assert_eq!(&*found[0].id, "g");
    }
}
