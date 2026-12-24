//! The parts every layered record shares (slotledger `kgtded`): what the app
//! works out, what the school and subscription sources publish, and the
//! person's changes are three independent layers, stacked field by field.
//! A record declares its fields once with [`layered_fields!`]; the macro
//! writes the published row, the person's draft and difference, the field
//! names and the field-by-field rules, so a field added to the list cannot be
//! left out of any of them.
use crate::error::RuleError;
use crate::text::merge::{three_way, Changed};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A published layer, lowest first. Neither a cloud copy nor the person's
/// change is a published source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    Derived,
    Subscription,
    School,
}

/// Missing means this source makes no assertion. Value(None) deliberately
/// empties an optional field and blocks a lower-priority value.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Input<T> {
    #[default]
    Missing,
    Value(T),
}

/// What a form does to one field: leaves it, sets the person's value, or
/// follows the published one again.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Edit<T> {
    #[default]
    Leave,
    Set(T),
    Follow,
}

/// 'base' and 'mine' are one merge unit. A missing Difference means follow
/// the source, including changes that happen after the form closes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Difference<T> {
    pub base: T,
    pub mine: T,
}

/// The published rows of one record by source; None is a withdrawal.
pub(crate) type Sources<P> = BTreeMap<Source, Option<P>>;

/// The first value the sources assert in `order`, highest priority first.
pub(crate) fn first<P, T: Clone>(
    sources: &Sources<P>,
    order: &[Source],
    field: impl Fn(&P) -> &Input<T>,
) -> Option<T> {
    order
        .iter()
        .find_map(|source| match field(sources.get(source)?.as_ref()?) {
            Input::Missing => None,
            Input::Value(v) => Some(v.clone()),
        })
}

pub(crate) fn against<T: Eq>(base: T, mine: T) -> Option<Difference<T>> {
    (mine != base).then_some(Difference { base, mine })
}

pub(crate) fn rebase<T: Eq + Clone>(d: &mut Option<Difference<T>>, base: &T) {
    *d = d.take().and_then(|d| against(base.clone(), d.mine));
}

/// Whether the published value moved away from what the person changed and
/// from their value too.
pub(crate) fn conflict<T: Eq>(d: &Option<Difference<T>>, new: &T) -> bool {
    d.as_ref()
        .is_some_and(|v| three_way(&v.base, &v.mine, new) == Changed::Conflict)
}

/// Sets a field from a form. Refused when another device changed the
/// person's value since the form opened.
pub(crate) fn apply_edit<T: Eq + Clone>(
    value: &mut Option<Difference<T>>,
    edit: Edit<T>,
    seen: &T,
    previous: &Option<Difference<T>>,
) -> Result<(), RuleError> {
    if edit == Edit::Leave {
        return Ok(());
    }
    if value != previous {
        return Err(RuleError::conflict(
            "The edited field changed on another device",
        ));
    }
    *value = match edit {
        Edit::Set(mine) if &mine != seen => Some(Difference {
            base: seen.clone(),
            mine,
        }),
        _ => None,
    };
    Ok(())
}

/// The person's answer to a conflict on one field: keep their value over the
/// latest published one, or follow it. Refused when either moved since the
/// conflict was shown.
pub(crate) fn choose<T: Clone + Eq>(
    d: &mut Option<Difference<T>>,
    prior: &Option<Difference<T>>,
    seen: &T,
    latest: &T,
    keep: bool,
) -> Result<(), RuleError> {
    if d != prior || seen != latest {
        return Err(stale());
    }
    if keep {
        rebase(d, latest);
    } else {
        *d = None;
    }
    Ok(())
}

pub(crate) fn stale() -> RuleError {
    RuleError::conflict("Review the updated record before deciding")
}

/// Declares a layered record's published fields once. Each field names its
/// type, its value when nothing is published, its variant in the field enum
/// and its sources, highest priority first. The record keeps an identity
/// field of its own; the other structs take extra fields or variants for
/// what only that record has.
macro_rules! layered_fields {
    (
        fields {
            $( $name:ident : $ty:ty = $default:expr, $Variant:ident, [$($source:ident),+ $(,)?] );+ $(;)?
        }
        $(#[$vm:meta])* value $Value:ident { $id:ident : $id_ty:ty }
        $(#[$pm:meta])* published $Published:ident;
        $(#[$dm:meta])* draft $Draft:ident { $($draft_fixed:tt)* }
        $(#[$fm:meta])* field $Field:ident { $($field_fixed:ident),* $(,)? }
        $(#[$xm:meta])* difference $Diff:ident { $($diff_fixed:tt)* }
    ) => {
        $(#[$vm])*
        pub struct $Value {
            pub $id: $id_ty,
            $(pub $name: $ty,)+
        }

        impl $Value {
            /// The record with nothing published for any field.
            pub(super) fn empty($id: $id_ty) -> Self {
                Self { $id, $($name: $default,)+ }
            }

            /// The record as its sources publish it, each field from the
            /// first source in its order that asserts one.
            pub(super) fn published(
                $id: $id_ty,
                sources: &$crate::layered::Sources<$Published>,
            ) -> Self {
                use $crate::layered::Source::*;
                Self {
                    $id,
                    $($name: $crate::layered::first(sources, &[$($source),+], |s| &s.$name)
                        .unwrap_or($default),)+
                }
            }
        }

        $(#[$pm])*
        pub struct $Published {
            $(pub $name: $crate::layered::Input<$ty>,)+
        }

        $(#[$dm])*
        pub struct $Draft {
            $($draft_fixed)*
            $(pub $name: $crate::layered::Edit<$ty>,)+
        }

        $(#[$fm])*
        pub enum $Field {
            $($field_fixed,)*
            $($Variant,)+
        }

        impl $Field {
            /// The published field's name; empty for one of the record's own.
            pub fn name(self) -> &'static str {
                match self {
                    $($Field::$Variant => stringify!($name),)+
                    #[allow(unreachable_patterns)]
                    _ => "",
                }
            }
        }

        impl $Published {
            /// The fields two rows of one source state differently.
            fn differing(&self, other: &Self) -> Vec<$Field> {
                let mut fields = Vec::new();
                $(if self.$name != other.$name {
                    fields.push($Field::$Variant);
                })+
                fields
            }
        }

        $(#[$xm])*
        pub struct $Diff {
            $($diff_fixed)*
            $(
                #[serde(skip_serializing_if = "Option::is_none")]
                pub $name: Option<$crate::layered::Difference<$ty>>,
            )+
        }

        /// The names the published fields sync under.
        pub(crate) const FIELD_UNITS: &[&str] = &[$(stringify!($name)),+];

        impl $Diff {
            /// Whether the person changed any published field.
            fn fields_changed(&self) -> bool {
                false $(|| self.$name.is_some())+
            }

            /// Whether the person holds a value for the published field
            /// `name`.
            fn has_field(&self, name: &str) -> bool {
                match name {
                    $(stringify!($name) => self.$name.is_some(),)+
                    _ => false,
                }
            }

            /// Takes the published field `name` from `from`.
            fn copy_field(&mut self, name: &str, from: &Self) {
                match name {
                    $(stringify!($name) => self.$name.clone_from(&from.$name),)+
                    _ => {}
                }
            }

            /// Puts the person's values over the record's.
            fn apply_fields(&self, value: &mut $Value) {
                $(if let Some(d) = &self.$name {
                    value.$name.clone_from(&d.mine);
                })+
            }

            /// Restates each change against `to`, dropping one it matches.
            fn rebase_fields(&mut self, to: &$Value) {
                $($crate::layered::rebase(&mut self.$name, &to.$name);)+
            }

            /// Each field of `value` as the person's against nothing
            /// published.
            fn own_fields(&mut self, value: $Value) {
                $(self.$name = $crate::layered::against($default, value.$name);)+
            }

            /// The fields whose published value moved away from both what
            /// the person changed and their value.
            fn field_conflicts(&self, new: &$Value) -> Vec<$Field> {
                let mut fields = Vec::new();
                $(if $crate::layered::conflict(&self.$name, &new.$name) {
                    fields.push($Field::$Variant);
                })+
                fields
            }

            /// Whether a field the person changed is published differently
            /// in `current` than in `seen`.
            fn fields_drifted(&self, seen: &$Value, current: &$Value) -> bool {
                false $(|| (self.$name.is_some() && seen.$name != current.$name))+
            }

            /// Applies a form's published fields; the record's own fields
            /// are the caller's.
            fn edit_fields(
                &mut self,
                draft: &$Draft,
                seen: &$Value,
                previous: &Self,
            ) -> Result<(), $crate::error::RuleError> {
                $($crate::layered::apply_edit(
                    &mut self.$name,
                    draft.$name.clone(),
                    &seen.$name,
                    &previous.$name,
                )?;)+
                Ok(())
            }

            /// The person's answer to a conflict on `field`; None for a
            /// field that is not a published one.
            fn choose_field(
                &mut self,
                field: $Field,
                prior: &Self,
                seen: &$Value,
                latest: &$Value,
                keep: bool,
            ) -> Option<Result<(), $crate::error::RuleError>> {
                match field {
                    $($Field::$Variant => Some($crate::layered::choose(
                        &mut self.$name,
                        &prior.$name,
                        &seen.$name,
                        &latest.$name,
                        keep,
                    )),)+
                    #[allow(unreachable_patterns)]
                    _ => None,
                }
            }
        }
    };
}
pub(crate) use layered_fields;
