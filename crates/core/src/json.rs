//! Reads JSON forgivingly, also from older versions: a text can be null, and a list can hold nulls.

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

/// For a map: null counts as missing, and nulls in it are skipped.
pub fn map<'de, T: Deserialize<'de>, D: Deserializer<'de>>(from: D) -> Result<BTreeMap<String, T>, D::Error> {
    let all = Option::<BTreeMap<String, Option<T>>>::deserialize(from)?.unwrap_or_default();
    Ok(all.into_iter().filter_map(|(key, value)| Some((key, value?))).collect())
}
