//! A `fn` call whose arguments are literals folds to the value it returns, so
//! a lookup `fn` called with a component's literal prop costs each use one
//! constant instead of a copy of its body. The runtime VM evaluates it
//! ([`crate::keyframes`]); a call it cannot finish within the fold's bounds
//! is expanded as before.

use crate::Lowerer;
use contract_syntax::{Expr, TemplatePart};
use contract_types::{records, Scope, Ty};
use exact_plan::{asm::Asm, Stdlib, Value};
use std::collections::BTreeSet;

/// Library calls whose result depends only on their arguments: no clock,
/// locale, router, geometry or document, and the same result on every host.
const PURE: &[Stdlib] = &[
    Stdlib::Length,
    Stdlib::IsEmpty,
    Stdlib::ToString,
    Stdlib::Floor,
    Stdlib::Ceil,
    Stdlib::Round,
    Stdlib::Max,
    Stdlib::Min,
    Stdlib::Includes,
    Stdlib::Trim,
    Stdlib::First,
    Stdlib::Map,
    Stdlib::Filter,
    Stdlib::Join,
    Stdlib::At,
    Stdlib::StartsWith,
    Stdlib::EndsWith,
    Stdlib::Slice,
    Stdlib::ReplaceAll,
    Stdlib::ToLowerCase,
    Stdlib::ToUpperCase,
    Stdlib::Concat,
    Stdlib::IndexOf,
    Stdlib::Split,
    Stdlib::Sum,
    Stdlib::SortBy,
    Stdlib::Range,
    Stdlib::Flat,
];

/// [`PURE`] calls whose result is a number, a bool or a string, never an option.
const SCALAR: &[Stdlib] = &[
    Stdlib::Length,
    Stdlib::IsEmpty,
    Stdlib::Floor,
    Stdlib::Ceil,
    Stdlib::Round,
    Stdlib::Max,
    Stdlib::Min,
    Stdlib::Includes,
    Stdlib::Trim,
    Stdlib::Join,
    Stdlib::StartsWith,
    Stdlib::EndsWith,
    Stdlib::Slice,
    Stdlib::ReplaceAll,
    Stdlib::ToLowerCase,
    Stdlib::ToUpperCase,
    Stdlib::Concat,
    Stdlib::IndexOf,
    Stdlib::Sum,
];

/// Emit the value of `fn` call `e` (`name(args)`) when its arguments are
/// literal and everything it reaches is pure, returning its type.
pub(crate) fn fold(
    l: &mut Lowerer<'_>,
    asm: &mut Asm,
    e: &Expr,
    name: &str,
    args: &[Expr],
) -> Option<Ty> {
    if !args.iter().all(|a| literal(l, a)) {
        return None;
    }
    let mut seen = BTreeSet::new();
    if !pure_fn(l, name, &mut seen) {
        return None;
    }
    let ty = l.types.shapes.fns[name].1.clone();
    let scope = Scope::default();
    let value = l.constants(&scope).value(e).ok()?;
    match (&ty, value) {
        (Ty::Number, Value::Number(n)) => {
            asm.number(n);
        }
        (Ty::Bool, Value::Bool(b)) => {
            asm.bool(b);
        }
        (Ty::String, v) => {
            let id = l.b.str(v.as_str()?);
            asm.str(id);
        }
        _ => return None,
    }
    Some(ty)
}

/// Emit the value of `e` when it has no names in it and is more than a
/// literal: once a component's literal props are expanded, `"symbol:icon." +
/// name` is `"symbol:icon." + "layers"`, and `t == "inbox"` is a `bool`.
/// Anything the evaluator does not finish, including a trap, compiles as
/// before, so it fails at run time as it did.
pub(crate) fn fold_literal(l: &mut Lowerer<'_>, asm: &mut Asm, e: &Expr) -> Option<Ty> {
    match folded(l, e)? {
        Value::Number(n) => {
            asm.number(n);
            Some(Ty::Number)
        }
        Value::Bool(b) => {
            asm.bool(b);
            Some(Ty::Bool)
        }
        v => {
            let id = l.b.str(v.as_str()?);
            asm.str(id);
            Some(Ty::String)
        }
    }
}

/// The text [`fold_literal`] would write for `e`, when it folds to one: an
/// image source `"symbol:icon." + "layers"` is then read as the literal
/// `"symbol:icon.layers"` is (`symbols::roles`), its icon's source form.
fn literal_text(l: &Lowerer<'_>, e: &Expr) -> Option<String> {
    match folded(l, e)? {
        Value::Number(_) | Value::Bool(_) => None,
        v => v.as_str().map(str::to_string),
    }
}

/// An image source's role (`symbols::roles`), reading a source that folds to
/// a literal (an inlined prop's `"symbol:icon." + name`) as that literal where
/// it names an icon or a role, as `roles` reads a template of literals. One
/// that names none (an arm never shown, with `name=""`) stays computed: it is
/// not checked as an authored literal would be, and draws nothing.
pub(crate) fn source_role(l: &Lowerer<'_>, e: &Expr) -> Option<Expr> {
    let text = literal_text(l, e).map(|s| Expr::Str(s, e.span()));
    crate::symbols::roles(text.as_ref().unwrap_or(e))
}

/// The value of `e` when it has no names in it and is more than a literal,
/// of a form whose value is never an option, so the value's kind is the type.
fn folded(l: &Lowerer<'_>, e: &Expr) -> Option<Value> {
    let folds = match e {
        Expr::Binary(..) | Expr::Unary(..) | Expr::Template(..) => true,
        Expr::Member(_, field, _) => field == "length",
        Expr::Call(name, ..) => {
            !l.fns.contains_key(name.as_str())
                && Stdlib::from_name(name).is_some_and(|f| SCALAR.contains(&f))
        }
        _ => false,
    };
    if !folds || !literal(l, e) || writes_a_number(e) {
        return None;
    }
    let scope = Scope::default();
    l.constants(&scope).value(e).ok()
}

/// Whether `e` turns a number into text, which each host writes itself:
/// a template's or a concatenation's number, or `toString`.
fn writes_a_number(e: &Expr) -> bool {
    match e {
        Expr::Template(parts, _) => parts.iter().any(|p| match p {
            TemplatePart::Text(_) => false,
            TemplatePart::Expr(x) => !matches!(x, Expr::Str(..)) || writes_a_number(x),
        }),
        Expr::Binary(_, a, b, _) => {
            matches!(**a, Expr::Number(..))
                || matches!(**b, Expr::Number(..))
                || writes_a_number(a)
                || writes_a_number(b)
        }
        Expr::Call(name, args, _) => name == "toString" || args.iter().any(writes_a_number),
        Expr::Some(x, _) | Expr::Unary(_, x, _) | Expr::Typed(x, _, _) | Expr::Member(x, _, _) => {
            writes_a_number(x)
        }
        Expr::Ternary(c, a, b, _) => writes_a_number(c) || writes_a_number(a) || writes_a_number(b),
        Expr::List(items, _) => items.iter().any(writes_a_number),
        _ => false,
    }
}

/// An expression with no names in it, calling only what [`pure`] allows: a
/// literal once a component's literal props are expanded, such as
/// `"i3-fill".endsWith("-fill")`.
fn literal<'e>(l: &'e Lowerer<'_>, e: &'e Expr) -> bool {
    match e {
        Expr::Number(..) | Expr::Str(..) | Expr::Bool(..) | Expr::None(..) => true,
        Expr::Some(x, _) | Expr::Unary(_, x, _) | Expr::Typed(x, _, _) | Expr::Member(x, _, _) => {
            literal(l, x)
        }
        Expr::List(items, _) => items.iter().all(|x| literal(l, x)),
        Expr::Template(parts, _) => parts.iter().all(|p| match p {
            TemplatePart::Text(_) => true,
            TemplatePart::Expr(x) => literal(l, x),
        }),
        Expr::Binary(_, a, b, _) => literal(l, a) && literal(l, b),
        Expr::Ternary(c, a, b, _) => literal(l, c) && literal(l, a) && literal(l, b),
        Expr::Call(_, args, _) => {
            args.iter().all(|x| literal(l, x)) && pure(l, e, &mut BTreeSet::new())
        }
        _ => false,
    }
}

fn pure_fn<'e>(l: &'e Lowerer<'_>, name: &str, seen: &mut BTreeSet<&'e str>) -> bool {
    let Some((f, _)) = l.fns.get_key_value(name).map(|(k, v)| (*k, *v)) else {
        return false;
    };
    if !seen.insert(f) {
        return true;
    }
    let (decl, _) = l.fns[f];
    pure(l, &decl.body, seen)
}

/// Whether `e` calls only `fn`s, record constructors and [`PURE`] library
/// calls. A `fn` body names only its parameters, so its names are bound.
fn pure<'e>(l: &'e Lowerer<'_>, e: &'e Expr, seen: &mut BTreeSet<&'e str>) -> bool {
    match e {
        Expr::Number(..) | Expr::Str(..) | Expr::Bool(..) | Expr::None(..) | Expr::Ident(..) => {
            true
        }
        Expr::Some(x, _)
        | Expr::Unary(_, x, _)
        | Expr::Typed(x, _, _)
        | Expr::Member(x, _, _)
        | Expr::NamedArg(_, x, _)
        | Expr::Arrow { body: x, .. } => pure(l, x, seen),
        Expr::List(items, _) => items.iter().all(|x| pure(l, x, seen)),
        Expr::Template(parts, _) => parts.iter().all(|p| match p {
            TemplatePart::Text(_) => true,
            TemplatePart::Expr(x) => pure(l, x, seen),
        }),
        Expr::Binary(_, a, b, _) => pure(l, a, seen) && pure(l, b, seen),
        Expr::Ternary(c, a, b, _) => pure(l, c, seen) && pure(l, a, seen) && pure(l, b, seen),
        Expr::Match {
            subject,
            some,
            none,
            ..
        } => pure(l, subject, seen) && pure(l, some, seen) && pure(l, none, seen),
        Expr::Let { value, body, .. } => pure(l, value, seen) && pure(l, body, seen),
        Expr::Call(name, args, _) => {
            let callee = if l.fns.contains_key(name.as_str()) {
                pure_fn(l, name, seen)
            } else if records::is_record_call(name, &l.types.shapes) {
                true
            } else {
                Stdlib::from_name(name).is_some_and(|f| PURE.contains(&f))
            };
            callee && args.iter().all(|x| pure(l, x, seen))
        }
    }
}
