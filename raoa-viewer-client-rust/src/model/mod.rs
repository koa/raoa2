use serde::{Deserialize, Serialize};

/// The answer of `/config`.
///
/// Today the server only knows `googleClientId`. `loginProviders` is the list for several providers
/// (see docs/routing-next.md §6); as long as it is missing, the Google client id is the only provider.
#[derive(Serialize, Deserialize, Debug, Clone, Hash, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ClientProperties {
    pub google_client_id: Box<str>,
    #[serde(default)]
    pub login_providers: Box<[ProviderConfig]>,
}

/// One entry of `loginProviders`.
#[derive(Serialize, Deserialize, Debug, Clone, Hash, Eq, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProviderConfig {
    pub id: Box<str>,
    pub title: Box<str>,
    /// How the client signs in: `google` (Google Identity Services) or `oidc` (redirect with the authorization code).
    pub kind: Box<str>,
    pub client_id: Box<str>,
    /// Address of the identity provider (`oidc`); Google does not need it.
    #[serde(default)]
    pub issuer: Box<str>,
}
