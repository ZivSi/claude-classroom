//! Reads JSON forgivingly, also from older versions: a text can be null, and a list can hold nulls.

use serde::de::{IgnoredAny, Visitor};
use serde::{forward_to_deserialize_any, Deserialize, Deserializer};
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

/// Like `list`, for large structs. Serde could also read each from a list of its values. Nobody writes them like that, and for a session the code
/// for it takes as much room in the page as all the rest of the reading.
pub fn objects<'de, T: Deserialize<'de>, D: Deserializer<'de>>(from: D) -> Result<Vec<T>, D::Error> {
    Ok(list::<Object<T>, D>(from)?.into_iter().map(|object| object.0).collect())
}

struct Object<T>(T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        T::deserialize(OnlyMap(from)).map(Object)
    }
}

struct OnlyMap<D>(D);

impl<'de, D: Deserializer<'de>> Deserializer<'de> for OnlyMap<D> {
    type Error = D::Error;

    fn deserialize_struct<V: Visitor<'de>>(self, _: &'static str, _: &'static [&'static str], visitor: V) -> Result<V::Value, D::Error> {
        self.0.deserialize_map(visitor)
    }

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, D::Error> {
        self.0.deserialize_any(visitor)
    }

    forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf option unit unit_struct newtype_struct seq tuple tuple_struct map enum
        identifier ignored_any
    }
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
