//! A call's arguments checked against its signature in the spec ([`spec::Type`]) before
//! its implementation runs, and read back typed by the implementation.
//!
//! The check is the spec's: arity, types, ranges, lengths, enum values and the fields of
//! named-fields tables. What depends on the match (a unit still standing, a definition
//! that is a currency) is the implementation's to refuse.

use super::Reply;
use crate::mission::{
    sandbox::{Handle, Kind, Scalar},
    spec::{Field, Text, Type},
};
use canopy_content::placement::Owner;

/// The checked arguments of one call; a missing one reads as nil.
pub(crate) struct Args(Vec<Scalar>);

impl Args {
    pub fn get(&self, index: usize) -> Arg<'_> {
        Arg(self.0.get(index).unwrap_or(&Scalar::Nil))
    }

    pub fn values(&self) -> &[Scalar] {
        &self.0
    }
}

/// Checks `values` against a signature's parameters; `size` is the map's side in cells.
pub(super) fn decode(params: &[Field], mut values: Vec<Scalar>, size: u32) -> Result<Args, String> {
    // `{}` is as much an empty list as an empty table: lists are where it is asked.
    for value in &mut values {
        if matches!(value, Scalar::Table(t) if t.is_empty()) {
            *value = Scalar::List(Vec::new());
        }
    }
    while values.len() > params.len() && values.last().is_some_and(Scalar::is_nil) {
        values.pop();
    }
    if values.len() > params.len() {
        return Err(match params.len() {
            0 => "takes no arguments".to_string(),
            1 => "takes 1 argument".to_string(),
            n => format!("takes at most {n} arguments"),
        });
    }
    for (index, param) in params.iter().enumerate() {
        let value = values.get(index).unwrap_or(&Scalar::Nil);
        field(param, value, param.name, size)?;
    }
    Ok(Args(values))
}

fn field(field: &Field, value: &Scalar, path: &str, size: u32) -> Result<(), String> {
    if value.is_nil() {
        return if field.optional || field.ty == Type::Any {
            Ok(())
        } else {
            Err(format!("{path} is missing"))
        };
    }
    check(&field.ty, value, path, size)
}

fn check(ty: &Type, value: &Scalar, path: &str, size: u32) -> Result<(), String> {
    match ty {
        Type::Union(options) => {
            if options.iter().any(|t| check(t, value, path, size).is_ok()) {
                Ok(())
            } else {
                Err(format!("{path} must be {}", phrase(ty, size)))
            }
        }
        Type::List(item) => {
            let Scalar::List(items) = value else {
                return Err(format!("{path} must be a list"));
            };
            for (i, value) in items.iter().enumerate() {
                check(item, value, &format!("{path}[{}]", i + 1), size)?;
            }
            Ok(())
        }
        Type::Record(fields) => {
            let entries: &[(String, Scalar)] = match value {
                Scalar::Table(entries) => entries,
                Scalar::List(items) if items.is_empty() => &[],
                _ => return Err(format!("{path} must be a table of named fields")),
            };
            if let Some((key, _)) = entries
                .iter()
                .find(|(k, _)| !fields.iter().any(|f| f.name == k))
            {
                let known: Vec<&str> = fields.iter().map(|f| f.name).collect();
                return Err(format!(
                    "Unknown option {key} (known: {})",
                    known.join(", ")
                ));
            }
            for f in fields {
                self::field(f, value.field(f.name), &format!("{path}.{}", f.name), size)?;
            }
            Ok(())
        }
        ty if fits(ty, value, size) => Ok(()),
        ty => Err(format!("{path} must be {}", phrase(ty, size))),
    }
}

/// Whether a value is of a type that is neither a list, a table of fields nor a union.
fn fits(ty: &Type, value: &Scalar, size: u32) -> bool {
    let within = |n: f64, range: &Option<(f64, f64)>| {
        n.is_finite() && range.is_none_or(|(low, high)| n >= low && n <= high)
    };
    match (ty, value) {
        (Type::Handle(kind), Scalar::Handle(h)) => h.kind == *kind,
        (Type::Number(range), Scalar::Integer(i)) => within(*i as f64, range),
        (Type::Number(range), Scalar::Number(n)) => within(*n, range),
        (Type::Integer(range), Scalar::Integer(i)) => within(*i as f64, range),
        (Type::Integer(range), Scalar::Number(n)) => n.fract() == 0.0 && within(*n, range),
        (Type::Cell, Scalar::Integer(_) | Scalar::Number(_)) => {
            let n = number(value).unwrap_or(f64::NAN);
            within(n, &Some((0.0, f64::from(size.saturating_sub(1)))))
        }
        (Type::Text(kind, most), Scalar::String(s)) => {
            !s.is_empty()
                && s.encode_utf16().count() <= *most
                && (*kind != Text::Name || is_name(s))
        }
        (Type::Boolean, Scalar::Boolean(_)) => true,
        (Type::Table, Scalar::Table(_) | Scalar::List(_)) => true,
        (Type::Any, _) => true,
        (Type::Enum(_, values), Scalar::String(s)) => values.contains(&s.as_str()),
        _ => false,
    }
}

/// Letters, digits and underscores, not starting with a digit.
fn is_name(text: &str) -> bool {
    text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !text.starts_with(|c: char| c.is_ascii_digit())
}

/// What a value of the type is, for an error: "an integer in 1..32".
fn phrase(ty: &Type, size: u32) -> String {
    let range = |range: &Option<(f64, f64)>| {
        range.map_or(String::new(), |(low, high)| format!(" in {low}..{high}"))
    };
    match ty {
        Type::Handle(kind) => format!("a {}", kind.name()),
        Type::Number(r) => format!("a number{}", range(r)),
        Type::Integer(r) => format!("an integer{}", range(r)),
        Type::Cell => format!("a cell on the map (0..{})", size.saturating_sub(1)),
        Type::Text(Text::String, most) => format!("text of 1 to {most} characters"),
        Type::Text(Text::Id, _) => "a content id".into(),
        Type::Text(Text::Key, most) => format!("a text key (at most {most} characters)"),
        Type::Text(Text::Name, most) => {
            format!("a name of letters, digits and underscores (at most {most})")
        }
        Type::Boolean => "true or false".into(),
        Type::Table => "a table".into(),
        Type::Any => "a value".into(),
        Type::Enum(name, values) => format!("Enum.{name} ({})", values.join(", ")),
        Type::List(_) => "a list".into(),
        Type::Record(_) => "a table of named fields".into(),
        Type::Union(options) => options
            .iter()
            .map(|t| phrase(t, size))
            .collect::<Vec<_>>()
            .join(" or "),
    }
}

fn number(value: &Scalar) -> Option<f64> {
    match value {
        Scalar::Integer(i) => Some(*i as f64),
        Scalar::Number(n) => Some(*n),
        _ => None,
    }
}

/// What an implementation reads where the spec typed its argument otherwise: a bug in the
/// spec or the implementation, never in a script.
const MISMATCH: &str = "the spec types this argument otherwise";

/// One argument (or a field of one), already checked against the spec: its readers fail
/// only where the implementation reads it as another type than the spec gives.
#[derive(Clone, Copy)]
pub(crate) struct Arg<'a>(&'a Scalar);

impl<'a> Arg<'a> {
    /// A value read as an argument (an entry of a list or table the spec types loosely).
    pub fn of(value: &'a Scalar) -> Self {
        Arg(value)
    }

    pub fn raw(self) -> &'a Scalar {
        self.0
    }

    /// The argument, unless it is nil.
    pub fn opt(self) -> Option<Self> {
        (!self.0.is_nil()).then_some(self)
    }

    /// A named field of a table argument (nil when absent).
    pub fn field(self, name: &str) -> Arg<'a> {
        Arg(self.0.field(name))
    }

    fn handle(self, kind: Kind) -> Result<&'a str, String> {
        match self.0 {
            Scalar::Handle(Handle { kind: k, key }) if *k == kind => Ok(key),
            _ => Err(MISMATCH.into()),
        }
    }

    /// A unit's name.
    pub fn unit(self) -> Result<&'a str, String> {
        self.handle(Kind::Unit)
    }

    pub fn player(self) -> Result<Owner, String> {
        owner(self.handle(Kind::Player)?).ok_or_else(|| MISMATCH.into())
    }

    /// A team's number, from 1.
    pub fn team(self) -> Result<u8, String> {
        self.handle(Kind::Team)?
            .parse()
            .map_err(|_| MISMATCH.into())
    }

    /// A region's id.
    pub fn region(self) -> Result<&'a str, String> {
        self.handle(Kind::Region)
    }

    /// A timer's name.
    pub fn timer(self) -> Result<&'a str, String> {
        self.handle(Kind::Timer)
    }

    /// A doodad's id.
    pub fn doodad(self) -> Result<&'a str, String> {
        self.handle(Kind::Doodad)
    }

    pub fn number(self) -> Result<f64, String> {
        number(self.0).ok_or_else(|| MISMATCH.into())
    }

    pub fn integer(self) -> Result<i64, String> {
        self.number().map(|n| n as i64)
    }

    pub fn text(self) -> Result<&'a str, String> {
        match self.0 {
            Scalar::String(s) => Ok(s),
            _ => Err(MISMATCH.into()),
        }
    }

    pub fn flag(self) -> Result<bool, String> {
        match self.0 {
            Scalar::Boolean(b) => Ok(*b),
            _ => Err(MISMATCH.into()),
        }
    }

    pub fn list(self) -> Result<&'a [Scalar], String> {
        match self.0 {
            Scalar::List(items) => Ok(items),
            _ => Err(MISMATCH.into()),
        }
    }

    /// Each item of a list argument.
    pub fn items(self) -> Result<impl Iterator<Item = Arg<'a>>, String> {
        Ok(self.list()?.iter().map(Arg))
    }
}

/// The owner a player handle names: `none`, or a player's number.
pub(super) fn owner(key: &str) -> Option<Owner> {
    match key {
        "none" => Some(Owner::Nobody),
        n => n
            .parse::<u8>()
            .ok()
            .and_then(|n| n.checked_sub(1))
            .map(Owner::Player),
    }
}

/// An implementation's answer of one value.
pub(super) fn one(value: Scalar) -> Reply {
    Ok(vec![value])
}

/// An implementation's answer of nothing.
pub(super) fn none() -> Reply {
    Ok(Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mission::spec;

    fn decoded(name: &str, values: Vec<Scalar>) -> Result<(), String> {
        let params = &spec::entry(name).expect("a function").params;
        decode(params, values, 128).map(drop)
    }

    #[test]
    fn the_signature_decides_what_a_call_takes() {
        let unit = Scalar::Handle(Handle::new(Kind::Unit, "hero"));
        assert_eq!(decoded("Player.Get", vec![Scalar::Integer(3)]), Ok(()));
        assert_eq!(decoded("Player.Get", vec![Scalar::Number(3.0)]), Ok(()));
        assert_eq!(
            decoded("Player.Get", vec![Scalar::Number(1.5)]),
            Err("number must be an integer in 1..32".into())
        );
        assert_eq!(
            decoded("Player.Get", vec![]),
            Err("number is missing".into())
        );
        assert_eq!(
            decoded(
                "Unit.IssueMove",
                vec![unit.clone(), Scalar::Integer(1), Scalar::Integer(200)]
            ),
            Err("y must be a cell on the map (0..127)".into())
        );
        assert_eq!(
            decoded("Unit.Kill", vec![unit.clone(), Scalar::Integer(1)]),
            Err("takes 1 argument".into())
        );
        assert_eq!(
            decoded("Unit.Kill", vec![unit.clone(), Scalar::Nil]),
            Ok(())
        );
        assert_eq!(
            decoded(
                "Unit.Create",
                vec![
                    Scalar::String("unit.x".into()),
                    Scalar::Handle(Handle::new(Kind::Player, "1")),
                    Scalar::Integer(1),
                    Scalar::Integer(1),
                    Scalar::table(vec![("colour".into(), Scalar::Integer(1))]),
                ]
            ),
            Err("Unknown option colour (known: facing, camp)".into())
        );
        assert_eq!(
            decoded(
                "Unit.IssueRoute",
                vec![unit.clone(), Scalar::List(vec![unit.clone()])]
            ),
            Err("regions[1] must be a Region".into())
        );
        assert_eq!(
            decoded("Scene.Play", vec![Scalar::String("2nd".into())]),
            Err("name must be a name of letters, digits and underscores (at most 64)".into())
        );
        assert_eq!(
            decoded(
                "Camera.Shot",
                vec![Scalar::String("Close".into()), Scalar::List(vec![])]
            ),
            Err("kind must be Enum.Shot (Single, Over, Two, Wide)".into())
        );
        assert_eq!(
            decoded("Store.Set", vec![Scalar::String("k".into())]),
            Ok(())
        );
    }
}
