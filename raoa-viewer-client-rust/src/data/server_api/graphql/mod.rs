use ::reqwest::{header::HeaderMap, Client};
use graphql_client::GraphQLQuery;
use lazy_static::lazy_static;
use log::warn;
use reqwest::header::{InvalidHeaderValue, AUTHORIZATION};
use std::{
    any::type_name,
    fmt::{Debug, Display, Formatter},
    rc::Rc,
};
use thiserror::Error;

use crate::utils::host;

pub mod model;

lazy_static! {
    static ref GRAPHQL_URL: String = format!("{}/graphql", host());
}
#[derive(Error, Clone)]
pub struct GraphqlAccessError<Q: GraphQLQuery> {
    request: Q::Variables,
    detail: GraphqlAccessErrorDetail,
}

impl<Q: GraphQLQuery> GraphqlAccessError<Q> {
    /// The server refused the token, a new sign-in helps.
    pub fn is_unauthorized(&self) -> bool {
        matches!(self.detail, GraphqlAccessErrorDetail::Unauthorized)
    }
    /// The server answered and refused the request (an error in the answer): sending it again does not help.
    pub fn is_refused(&self) -> bool {
        matches!(self.detail, GraphqlAccessErrorDetail::Response(_))
    }
}

impl<Q> Debug for GraphqlAccessError<Q>
where
    Q: GraphQLQuery,
    Q::Variables: Debug,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "GraphqlAccessError(request: {}, variables: {:?}, detail: {:?})",
            type_name::<Q>(),
            self.request,
            self.detail
        )?;
        Ok(())
    }
}
impl<Q: GraphQLQuery> Display for GraphqlAccessError<Q> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Error Querying graphql {}: detail: {:})",
            type_name::<Q>(),
            self.detail
        )?;
        Ok(())
    }
}

#[derive(Debug, Error, Clone)]
pub enum GraphqlAccessErrorDetail {
    InvalidHeaderValue(Rc<InvalidHeaderValue>),
    Reqwest(Rc<reqwest::Error>),
    Response(Box<[graphql_client::Error]>),
    /// the server does not accept the token (http 401): expired, revoked or not known
    Unauthorized,
}
impl From<InvalidHeaderValue> for GraphqlAccessErrorDetail {
    fn from(value: InvalidHeaderValue) -> Self {
        GraphqlAccessErrorDetail::InvalidHeaderValue(Rc::new(value))
    }
}
impl From<reqwest::Error> for GraphqlAccessErrorDetail {
    fn from(value: reqwest::Error) -> Self {
        GraphqlAccessErrorDetail::Reqwest(Rc::new(value))
    }
}

impl Display for GraphqlAccessErrorDetail {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            GraphqlAccessErrorDetail::InvalidHeaderValue(error) => {
                write!(f, "Invalid http header: ")?;
                std::fmt::Display::fmt(&error, f)
            }
            GraphqlAccessErrorDetail::Reqwest(error) => {
                write!(f, "Error on http layer: ")?;
                std::fmt::Display::fmt(&error, f)
            }
            GraphqlAccessErrorDetail::Unauthorized => write!(f, "Not signed in (the server refused the token)"),
            GraphqlAccessErrorDetail::Response(errors) => {
                write!(f, "Error from server:")?;
                for error in errors.iter() {
                    write!(f, " ")?;
                    std::fmt::Display::fmt(&error, f)?;
                }
                Ok(())
            }
        }
    }
}

/// Send Graphql-Query to server
pub async fn query<Q>(access_token: &str, request: Q::Variables) -> Result<Q::ResponseData, GraphqlAccessError<Q>>
where
    Q: GraphQLQuery,
    Q::Variables: Clone,
{
    /*
    let (session_data, _) = scope
        .context::<UserSessionData>(Default::default())
        .expect("Missing Session in Context");
    let access_token = session_data.jwt().ok_or(FrontendError::NotLoggedIn)?;*/
    let mut headers = HeaderMap::new();
    headers.insert(
        AUTHORIZATION,
        format!("Bearer {access_token}")
            .parse()
            .map_err(|e: InvalidHeaderValue| GraphqlAccessError {
                request: request.clone(),
                detail: e.into(),
            })?,
    );
    let client = Client::builder()
        .default_headers(headers)
        .build()
        .map_err(|error| GraphqlAccessError {
            request: request.clone(),
            detail: error.into(),
        })?;
    let http = client
        .post(GRAPHQL_URL.as_str())
        .json(&Q::build_query(request.clone()))
        .send()
        .await
        .map_err(|error| GraphqlAccessError {
            request: request.clone(),
            detail: error.into(),
        })?;
    if http.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Err(GraphqlAccessError {
            request,
            detail: GraphqlAccessErrorDetail::Unauthorized,
        });
    }
    let response: graphql_client::Response<Q::ResponseData> =
        http.json().await.map_err(|error| GraphqlAccessError {
            request: request.clone(),
            detail: error.into(),
        })?;
    let mutation = is_mutation(Q::build_query(request.clone()).query);
    // a mutation that reports errors did not do what was asked, even if the answer has a (null) `data`
    if let Some(data) = response
        .data
        .filter(|_| !(mutation && response.errors.as_ref().is_some_and(|e| !e.is_empty())))
    {
        if let Some(errors) = response.errors {
            let query_type_name = type_name::<Q>();
            for error in errors {
                warn!("Graphql-Error on {query_type_name}: {error}");
            }
        }
        Ok(data)
    } else {
        Err(GraphqlAccessError {
            request,
            detail: GraphqlAccessErrorDetail::Response(response.errors.map(Vec::into_boxed_slice).unwrap_or_default()),
        })
    }
}

/// Whether the text of the operation is a mutation (not a query or a subscription).
fn is_mutation(query: &str) -> bool {
    query.trim_start().starts_with("mutation")
}

#[cfg(test)]
mod test {
    use chrono::{TimeZone, Utc};
    use graphql_client::Response;

    use crate::data::server_api::graphql::model::{get_album_details, DateTime};

    #[test]
    fn tells_a_mutation_from_a_query() {
        assert!(super::is_mutation(
            "\n  mutation AlbumManageUpdate($id: ID!) { updateAlbum }"
        ));
        assert!(!super::is_mutation("query UserPermissions { currentUser { id } }"));
    }

    #[test]
    fn test_deserialize() {
        let value = r#"{
    "data": {
        "albumById": {
            "id": "ca0d0f61-dde7-5949-d941-691d352f4537",
            "name": "Donaueschingen 2013",
            "entryCount": 387,
            "albumTime": "2013-09-14T11:47:04.000Z",
            "version": "80e87ad232bde5989f6a813915e1368499c7d4c4",
            "labels": []
        }
    }
}"#;
        let result: Response<get_album_details::ResponseData> = serde_json::from_str(value).unwrap();
        //println!("Result: {result:?}");
        let album_by_id = result.data.unwrap().album_by_id.unwrap();
        assert_eq!(album_by_id.name.as_deref(), Some("Donaueschingen 2013"));
        assert_eq!(
            album_by_id.album_time,
            Some(DateTime::from(Utc.with_ymd_and_hms(2013, 9, 14, 11, 47, 4).unwrap()))
        );
    }
}
