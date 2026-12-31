//! A field with a fixed set of values, as a synced record has it.
use serde::de::value::{Error, StrDeserializer};
use serde::{de::DeserializeOwned, Deserialize, Deserializer, Serialize, Serializer};

/// A value that is stored under its name.
pub trait Named: Copy {
    fn name(self) -> &'static str;
}

/// One of the values this version knows, or the name of one that a newer
/// version wrote. The name is kept as it is: a record that could not be read for
/// it would be missing from the lists and backups, and be made a second time.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OrNewer<T> {
    Known(T),
    Newer(String),
}

impl<T: Named> OrNewer<T> {
    pub fn known(&self) -> Option<T> {
        match self {
            Self::Known(value) => Some(*value),
            Self::Newer(_) => None,
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::Known(value) => value.name(),
            Self::Newer(name) => name,
        }
    }
}

impl<T> From<T> for OrNewer<T> {
    fn from(value: T) -> Self {
        Self::Known(value)
    }
}

impl<T: PartialEq> PartialEq<T> for OrNewer<T> {
    fn eq(&self, other: &T) -> bool {
        matches!(self, Self::Known(value) if value == other)
    }
}

impl<T: Named> Serialize for OrNewer<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.as_str().serialize(serializer)
    }
}

impl<'de, T: DeserializeOwned> Deserialize<'de> for OrNewer<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        let known = T::deserialize(StrDeserializer::<Error>::new(&name));
        Ok(known.map_or(Self::Newer(name), Self::Known))
    }
}
