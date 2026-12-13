//! Sign-in providers.
//!
//! The sign-in window lists the providers of the server. Each provider has a [`LoginMethod`] that says how the
//! user signs in with it. Only Google exists today; a provider that signs in with a redirect (OpenID Connect, route
//! `/auth/callback/:provider`) is a further variant of [`LoginMethod`] plus a button for it in the window.

use crate::model::{ClientProperties, ProviderConfig};
use log::warn;

pub mod google;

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
}

impl LoginProvider {
    fn from_config(config: &ProviderConfig) -> Option<Self> {
        let method = match &*config.kind {
            "google" => LoginMethod::GoogleIdentity {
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
    fn unknown_kinds_are_skipped() {
        let found = providers(&properties(
            r#"{"googleClientId":"abc","loginProviders":[
                {"id":"a","title":"A","kind":"oidc","clientId":"1"},
                {"id":"g","title":"G","kind":"google","clientId":"2"}]}"#,
        ));
        assert_eq!(found.len(), 1);
        assert_eq!(&*found[0].id, "g");
    }
}
