// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Shape checks shared by the phase cause envelope and its operand objects.

use std::{fmt, marker::PhantomData};

use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{
        self, DeserializeSeed, MapAccess, Visitor,
        value::{MapAccessDeserializer, StringDeserializer},
    },
    ser::SerializeMap as _,
};

use super::PhaseDecisionMismatchOperands;

/// Named operands retained by one exploration phase validation cause.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct PhaseCauseOperands<T>(NamedOperands<T>);

impl<T> From<T> for PhaseCauseOperands<T> {
    fn from(operands: T) -> Self {
        Self(NamedOperands { operands })
    }
}

impl<T> PhaseCauseOperands<T> {
    /// Returns the typed operands retained by this cause.
    #[must_use]
    pub const fn get(&self) -> &T {
        &self.0.operands
    }
}

impl<T: fmt::Display> fmt::Display for PhaseCauseOperands<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.get().fmt(f)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, bound(deserialize = "T: Deserialize<'de>"))]
struct NamedOperands<T> {
    #[serde(deserialize_with = "map")]
    operands: T,
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for PhaseCauseOperands<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        map(deserializer).map(Self)
    }
}

/// Deserializes only a named object, preserving original entries for Serde's
/// field and duplicate checks.
pub(super) fn map<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    deserializer.deserialize_map(NamedMap::<T, false>(PhantomData))
}

/// Requires a cause map and a string token for its discriminator.
pub(super) fn cause_map<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    deserializer.deserialize_map(NamedMap::<T, true>(PhantomData))
}

struct NamedMap<T, const CHECK_KIND: bool>(PhantomData<T>);

impl<'de, T: Deserialize<'de>, const CHECK_KIND: bool> Visitor<'de> for NamedMap<T, CHECK_KIND> {
    type Value = T;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an object with named fields")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        if CHECK_KIND {
            T::deserialize(MapAccessDeserializer::new(StringKindEntries {
                entries: map,
                reading_kind: false,
            }))
        } else {
            T::deserialize(MapAccessDeserializer::new(map))
        }
    }
}

// Keep map entries in source order, including repeated fields. Only the kind
// token needs a narrower decoder than Serde's generic enum identifier visitor.
struct StringKindEntries<A> {
    entries: A,
    reading_kind: bool,
}

impl<'de, A: MapAccess<'de>> MapAccess<'de> for StringKindEntries<A> {
    type Error = A::Error;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, Self::Error> {
        let Some(key) = self.entries.next_key::<String>()? else {
            return Ok(None);
        };
        self.reading_kind = key == "kind";
        seed.deserialize(StringDeserializer::new(key)).map(Some)
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(
        &mut self,
        seed: V,
    ) -> Result<V::Value, Self::Error> {
        if std::mem::take(&mut self.reading_kind) {
            let tag = self.entries.next_value::<String>()?;
            seed.deserialize(StringDeserializer::new(tag))
        } else {
            self.entries.next_value_seed(seed)
        }
    }
}

/// Requires a string token before delegating to the original decision decoder.
pub(super) fn decision<'de, D>(
    deserializer: D,
) -> Result<super::LnsExplorationPhaseDecision, D::Error>
where
    D: Deserializer<'de>,
{
    deserializer.deserialize_str(DecisionText)
}

struct DecisionText;

impl Visitor<'_> for DecisionText {
    type Value = super::LnsExplorationPhaseDecision;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an exploration phase decision string")
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
        Self::Value::deserialize(de::value::StrDeserializer::new(v))
    }
}

impl Serialize for PhaseDecisionMismatchOperands {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_map(Some(0))?.end()
    }
}

impl<'de> Deserialize<'de> for PhaseDecisionMismatchOperands {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(EmptyOperands)
    }
}

struct EmptyOperands;

impl<'de> Visitor<'de> for EmptyOperands {
    type Value = PhaseDecisionMismatchOperands;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an empty operand object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        if let Some(key) = map.next_key::<String>()? {
            return Err(de::Error::unknown_field(&key, &[]));
        }
        Ok(PhaseDecisionMismatchOperands)
    }
}
