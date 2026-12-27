//! Reads JSON forgivingly, also from older versions: a text can be null, and a list can hold nulls.

use serde::de::IgnoredAny;
use serde::{Deserialize, Deserializer};
use std::collections::BTreeMap;

/// For `#[serde(default, deserialize_with = "json::or_default")]`: null counts as missing.
pub fn or_default<'de, T: Deserialize<'de> + Default, D: Deserializer<'de>>(from: D) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(from)?.unwrap_or_default())
}

/// For a list: null counts as missing, and nulls in it are skipped.
pub fn list<'de, T: Deserialize<'de>, D: Deserializer<'de>>(from: D) -> Result<Vec<T>, D::Error> {
    Ok(optional_list(from)?.unwrap_or_default())
}

/// For an optional list: nulls in it are skipped.
pub fn optional_list<'de, T: Deserialize<'de>, D: Deserializer<'de>>(from: D) -> Result<Option<Vec<T>>, D::Error> {
    Ok(Option::<Vec<Option<T>>>::deserialize(from)?.map(|list| list.into_iter().flatten().collect()))
}

/// What a newer version has written can hold something that this one does not know. That costs only the part which has it.
#[derive(Deserialize)]
#[serde(untagged)]
enum Maybe<T> {
    Known(T),
    Other(IgnoredAny),
}

impl<T> Maybe<T> {
    fn known(self) -> Option<T> {
        match self {
            Maybe::Known(value) => Some(value),
            Maybe::Other(_) => None,
        }
    }
}

/// For a list in our own files: null counts as missing, and what is not understood in it is skipped.
pub fn known<'de, T: Deserialize<'de>, D: Deserializer<'de>>(from: D) -> Result<Vec<T>, D::Error> {
    Ok(Option::<Vec<Maybe<T>>>::deserialize(from)?.unwrap_or_default().into_iter().filter_map(Maybe::known).collect())
}

/// The same for a map.
pub fn known_map<'de, T: Deserialize<'de>, D: Deserializer<'de>>(from: D) -> Result<BTreeMap<String, T>, D::Error> {
    let all = Option::<BTreeMap<String, Maybe<T>>>::deserialize(from)?.unwrap_or_default();
    Ok(all.into_iter().filter_map(|(key, value)| Some((key, value.known()?))).collect())
}
