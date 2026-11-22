//! A bound paint fact (`paint::binding`) beside the binding it reads.

use super::super::Em;
use exact_kernel::{NodeType, StyleId};
use exact_plan::{BindingKind, BindingsRow};
use std::fmt::Write as _;

impl Em<'_> {
    /// A bound paint fact for the CSS sibling-order rule. The expression is
    /// pure; the same effect scope as its style owns this attribute. It and
    /// the binding's own write read one getter (`share`, then named
    /// `{e}_{k}`), so the binding's code is written once; the getter to use
    /// for the write is returned.
    pub(in crate::emit) fn paint_binding(
        &mut self,
        kind: NodeType,
        b: &BindingsRow,
        e: &str,
        f: String,
        share: Option<usize>,
    ) -> String {
        if !self.paint || kind.is_svg_element() || kind.is_metadata() {
            return f;
        }
        let Some((name, value)) = crate::paint::binding(self.plan, kind, b, |parser| {
            parser.emit(self.plan, &mut self.uses)
        }) else {
            return f;
        };
        let simple = f
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'$');
        let f = match share {
            Some(k) if !simple => {
                let getter = format!("{e}_{k}");
                let _ = write!(self.out, "const {getter}={f};");
                getter
            }
            _ => f,
        };
        let read = if b.kind == BindingKind::Style && b.id == StyleId::BackdropFilter as u16 {
            format!("()=>{}(({f})(),false)", self.uses.rt("backdropValue"))
        } else {
            f.clone()
        };
        let p = self.uses.rt("P");
        let _ = write!(
            self.out,
            "{p}({e},\"{name}\",()=>{{const v=({read})();return {value}}});"
        );
        f
    }
}
