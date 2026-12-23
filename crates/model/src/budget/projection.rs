// Copyright 2026 Asim Ihsan
// SPDX-License-Identifier: MPL-2.0

//! Passive retained budget with the same family and scope as the solver request.

use std::{fmt, marker::PhantomData, num::NonZeroU64, time::Duration};

use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{self, IgnoredAny, MapAccess, Visitor, value::MapAccessDeserializer},
};

use super::{CpSolveBudget, CpSolveBudgetValue, SearchCycleLimits, SolveBudgetScope};
use crate::BudgetKind;

/// Canonical typed budget projection for root configuration and evidence.
///
/// The recorded family and scope are derived from the budget. Decoding checks
/// their wire fields against those same derivations.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CpSolveBudgetProjection(CpSolveBudget);

impl CpSolveBudgetProjection {
    pub(super) const fn from_budget(budget: CpSolveBudget) -> Self {
        Self(budget)
    }

    /// Budget family.
    #[must_use]
    pub const fn kind(self) -> BudgetKind {
        self.0.kind()
    }

    /// Variant-owned value.
    #[must_use]
    pub const fn value(self) -> CpSolveBudgetValue {
        self.0.value()
    }

    /// Default request or pool application scope.
    #[must_use]
    pub const fn scope(self) -> SolveBudgetScope {
        self.0.scope()
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectionWire<Value> {
    #[serde(deserialize_with = "named_token")]
    kind: BudgetKind,
    value: Value,
    #[serde(deserialize_with = "named_token")]
    scope: SolveBudgetScope,
}

impl Serialize for CpSolveBudgetProjection {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        ProjectionWire {
            kind: self.kind(),
            value: self.value(),
            scope: self.scope(),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for CpSolveBudgetProjection {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire: ProjectionWire<RecordedValue> = named_fields(deserializer)?;
        let projection = wire.value.0.projection();
        if (wire.kind, wire.scope) != (projection.kind(), projection.scope()) {
            return Err(de::Error::custom(format_args!(
                "budget value {:?} requires family {:?} and scope {:?}, found {:?} and {:?}",
                projection.value(),
                projection.kind(),
                projection.scope(),
                wire.kind,
                wire.scope,
            )));
        }
        Ok(projection)
    }
}

fn named_token<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    let token = String::deserialize(deserializer)?;
    T::deserialize(de::value::StringDeserializer::new(token))
}

fn named_fields<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct Fields<T>(PhantomData<T>);

    impl<'de, T: Deserialize<'de>> Visitor<'de> for Fields<T> {
        type Value = T;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("an object with named fields")
        }

        fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<T, A::Error> {
            T::deserialize(MapAccessDeserializer::new(map))
        }
    }

    deserializer.deserialize_map(Fields(PhantomData))
}

fn variant<'de, A: MapAccess<'de>>(map: &mut A) -> Result<String, A::Error> {
    map.next_key()?
        .ok_or_else(|| de::Error::custom("expected one named budget variant"))
}

fn end_variant<'de, A: MapAccess<'de>>(map: &mut A) -> Result<(), A::Error> {
    if map.next_key::<IgnoredAny>()?.is_some() {
        return Err(de::Error::custom(
            "expected exactly one named budget variant",
        ));
    }
    Ok(())
}

struct RecordedValue(CpSolveBudget);

impl<'de> Deserialize<'de> for RecordedValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Value;

        impl<'de> Visitor<'de> for Value {
            type Value = RecordedValue;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("Unbounded or one named budget value with its operands")
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                if v == "Unbounded" {
                    Ok(RecordedValue(CpSolveBudget::Unbounded))
                } else {
                    Err(E::unknown_variant(v, &["Unbounded"]))
                }
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let budget = match variant(&mut map)?.as_str() {
                    "Assignments" => CpSolveBudget::AssignmentLimit(map.next_value()?),
                    "SearchCycles" => {
                        CpSolveBudget::SearchCycleLimit(map.next_value::<RecordedCycles>()?.0)
                    }
                    "Time" => CpSolveBudget::TimeLimit(map.next_value::<RecordedTime>()?.0),
                    other => {
                        return Err(de::Error::unknown_variant(
                            other,
                            &["Assignments", "SearchCycles", "Time"],
                        ));
                    }
                };
                end_variant(&mut map)?;
                Ok(RecordedValue(budget))
            }
        }

        deserializer.deserialize_any(Value)
    }
}

struct RecordedCycles(SearchCycleLimits);

impl<'de> Deserialize<'de> for RecordedCycles {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Cycles;

        impl<'de> Visitor<'de> for Cycles {
            type Value = RecordedCycles;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a Total or Split search-cycle budget")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let limits = match variant(&mut map)?.as_str() {
                    "Total" => SearchCycleLimits::Total(map.next_value()?),
                    "Split" => {
                        let Named { fields } = map.next_value::<Named<SplitCycles>>()?;
                        SearchCycleLimits::Split {
                            branching: fields.branching,
                            propagation: fields.propagation,
                        }
                    }
                    other => return Err(de::Error::unknown_variant(other, &["Total", "Split"])),
                };
                end_variant(&mut map)?;
                Ok(RecordedCycles(limits))
            }
        }

        deserializer.deserialize_map(Cycles)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SplitCycles {
    branching: NonZeroU64,
    propagation: NonZeroU64,
}

#[derive(Deserialize)]
#[serde(transparent, bound(deserialize = "T: Deserialize<'de>"))]
struct Named<T> {
    #[serde(deserialize_with = "named_fields")]
    fields: T,
}

struct RecordedTime(Duration);

impl<'de> Deserialize<'de> for RecordedTime {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct TimeFields {
            secs: u64,
            nanos: u32,
        }

        let fields: TimeFields = named_fields(deserializer)?;
        let time = Duration::new(fields.secs, 0)
            .checked_add(Duration::from_nanos(u64::from(fields.nanos)))
            .filter(|time| time.as_secs() == fields.secs)
            .ok_or_else(|| {
                de::Error::custom(format_args!(
                    "noncanonical duration operands: {} seconds and {} nanoseconds",
                    fields.secs, fields.nanos
                ))
            })?;
        Ok(Self(time))
    }
}
