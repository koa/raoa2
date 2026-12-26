//! Query parameters of the pages. The names and formats of the filter are those of the classic
//! client (`keyword`, `c`, `tf`, `tu`, `tr`, `t`), so a filter survives switching between the clients.

use percent_encoding::{percent_decode_str, utf8_percent_encode, NON_ALPHANUMERIC};
use std::borrow::Cow;
use yew_nested_router::prelude::{parameter_value::SimpleParameterValue, TargetParamSet};

/// Comma separated list; every item is percent encoded, like the classic client does with `encodeURI`.
fn parse_list(value: &str) -> Box<[Box<str>]> {
    value
        .split(',')
        .filter(|item| !item.is_empty())
        .map(|item| Box::from(&*percent_decode_str(item).decode_utf8_lossy()))
        .collect()
}

fn render_list(items: &[Box<str>]) -> String {
    items
        .iter()
        .map(|item| utf8_percent_encode(item, NON_ALPHANUMERIC).to_string())
        .collect::<Vec<_>>()
        .join(",")
}

macro_rules! list_type {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Debug, Default, PartialEq, Eq)]
        pub struct $name(pub Box<[Box<str>]>);
        impl SimpleParameterValue for $name {
            fn from_parameter_value(value: &str) -> Option<Self> {
                Some(Self(parse_list(value)))
            }
            fn to_parameter_value(&self) -> Cow<'_, str> {
                render_list(&self.0).into()
            }
        }
    };
}

list_type!(
    /// Selected tags (`keyword`).
    KeywordList
);
list_type!(
    /// Selected entries in the selection mode (`select`). An empty value means: mode on, nothing selected.
    IdList
);

/// How several tags are combined (`c`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Combine {
    #[default]
    And,
    Or,
}
impl SimpleParameterValue for Combine {
    fn from_parameter_value(value: &str) -> Option<Self> {
        match value {
            "a" => Some(Self::And),
            "o" => Some(Self::Or),
            _ => None,
        }
    }
    fn to_parameter_value(&self) -> Cow<'_, str> {
        match self {
            Self::And => "a",
            Self::Or => "o",
        }
        .into()
    }
}

/// Kind of media (`t`); missing means all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Photo,
    Video,
}
impl SimpleParameterValue for MediaKind {
    fn from_parameter_value(value: &str) -> Option<Self> {
        match value {
            "p" => Some(Self::Photo),
            "v" => Some(Self::Video),
            _ => None,
        }
    }
    fn to_parameter_value(&self) -> Cow<'_, str> {
        match self {
            Self::Photo => "p",
            Self::Video => "v",
        }
        .into()
    }
}

/// The filter of an album, carried from the grid to the single view.
#[derive(Clone, Debug, Default, PartialEq, Eq, TargetParamSet)]
pub struct FilterParams {
    #[target(query = "keyword")]
    pub keywords: Option<KeywordList>,
    #[target(query = "c")]
    pub combine: Option<Combine>,
    #[target(query = "tf")]
    pub from: Option<i64>,
    #[target(query = "tu")]
    pub until: Option<i64>,
    #[target(query = "tr")]
    pub reduce: Option<u32>,
    #[target(query = "t")]
    pub media: Option<MediaKind>,
    /// only the entries the signed-in person starred (`star=true`; the classic client does not know it)
    #[target(query = "star")]
    pub starred: Option<bool>,
}
