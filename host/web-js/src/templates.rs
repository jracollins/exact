//! Shared JavaScript expressions and mount functions. A call supplies the
//! operands that differ between uses of the same body in one lexical scope.
//! A mount function that reads nothing its scope binds is declared once, at
//! the root of the view, for every scope that shares it (`Hoisted`).
use std::{collections::HashMap, fmt::Write as _, rc::Rc};

#[derive(Clone, Hash, Eq, PartialEq)]
enum Value {
    Js(Rc<str>),
    /// The getter ignores its caller's instruction. Any other use may supply it.
    NoPc,
    Param(usize),
    /// A name bound within the function being rendered.
    Local(Rc<str>),
    /// A getter or state object captured from an enclosing arm.
    Binding(usize, Rc<str>),
}

impl Value {
    fn resolve<'a>(&'a self, args: &'a [Value]) -> &'a Value {
        match self {
            Self::Param(i) => &args[*i],
            value => value,
        }
    }
}

#[derive(Clone, Hash, Eq, PartialEq)]
struct Call {
    id: usize,
    base: Option<u32>,
    args: Vec<Value>,
    parent: Option<Box<str>>,
    /// A slot mount follows the DOM parent in the surrounding expression.
    takes_slot: bool,
}

#[derive(Clone, Hash, Eq, PartialEq)]
enum Part {
    Js(Box<str>),
    Site(u32),
    /// The DOM parent at which a frame mounts its caller's children.
    Slot(Box<str>),
    Value(Value),
    GetterArgs {
        shared: bool,
        pc: Value,
    },
    Call(Call),
}

impl Part {
    fn site(&mut self) -> Option<&mut u32> {
        match self {
            Self::Site(n) | Self::Call(Call { base: Some(n), .. }) => Some(n),
            _ => None,
        }
    }
    fn values(&mut self) -> &mut [Value] {
        match self {
            Self::Value(value) | Self::GetterArgs { pc: value, .. } => std::slice::from_mut(value),
            Self::Call(call) => &mut call.args,
            _ => &mut [],
        }
    }
}

struct Template {
    body: Rc<[Part]>,
    /// Mounts also take DOM parameters. An expression factory takes only its captures.
    params: Option<Rc<str>>,
    site: bool,
    columns: Vec<Column>,
}

struct Column {
    fixed: Option<Value>,
    /// First occurrence with the same argument at every call seen so far.
    first: usize,
}

impl Template {
    fn captures(&self) -> impl Iterator<Item = usize> + '_ {
        self.columns
            .iter()
            .enumerate()
            .filter_map(|(i, column)| (column.fixed.is_none() && column.first == i).then_some(i))
    }

    fn observe(&mut self, args: &[Value]) {
        let mut firsts = HashMap::new();
        for (i, (column, arg)) in self.columns.iter_mut().zip(args).enumerate() {
            if *arg != Value::NoPc {
                if column.fixed == Some(Value::NoPc) {
                    column.fixed = Some(arg.clone());
                } else if column.fixed.as_ref() != Some(arg) {
                    column.fixed = None;
                }
            }
            column.first = *firsts.entry((column.first, arg)).or_insert(i);
        }
    }
}

#[derive(Default)]
pub(super) struct Templates {
    /// Shared functions are declared here. A deeper binding must come from their caller.
    declaration_depth: usize,
    pub(super) scope_depth: usize,
    /// A shared computation takes this argument at the point it is evaluated.
    argument: Option<&'static str>,
    bodies: Vec<Template>,
    index: HashMap<Option<Rc<str>>, HashMap<Rc<[Part]>, usize>>,
    calls: Vec<Call>,
}

#[derive(Clone, Copy)]
enum Base {
    Absolute(u32),
    Enclosing(u32),
    Relative(u32),
}

impl Base {
    fn plus(self, n: u32) -> Base {
        match self {
            Self::Absolute(base) => Self::Absolute(base + n),
            Self::Enclosing(base) => Self::Enclosing(base + n),
            Self::Relative(base) => Self::Relative(base + n),
        }
    }

    fn js(self) -> String {
        match self {
            Self::Absolute(n) => n.to_string(),
            Self::Enclosing(n) => format!("\0s{n}\0"),
            Self::Relative(0) => "$site".into(),
            Self::Relative(n) => format!("$site+{n}"),
        }
    }
}

impl Templates {
    pub fn mounts(depth: usize) -> Self {
        Self {
            declaration_depth: depth,
            scope_depth: depth,
            ..Self::default()
        }
    }

    pub fn computations(depth: usize, argument: &'static str) -> Self {
        Self {
            argument: Some(argument),
            ..Self::mounts(depth)
        }
    }

    // The JS writer quotes authored strings, so source NULs arrive escaped.
    fn parts(&self, source: &str) -> Vec<Part> {
        let mut result = Vec::new();
        let mut slices = source.split('\0');
        while let Some(js) = slices.next() {
            if !js.is_empty() {
                result.push(Part::Js(js.into()));
            }
            if let Some(op) = slices.next() {
                result.push(if let Some(parent) = op.strip_prefix("slot:") {
                    Part::Slot(parent.into())
                } else if let Some(site) = op.strip_prefix('s') {
                    Part::Site(site.parse().expect("site"))
                } else if let Some(js) = op.strip_prefix("v:") {
                    Part::Value(Value::Js(js.into()))
                } else if let Some(binding) = op.strip_prefix('l') {
                    let (depth, name) = binding.split_once(':').expect("lexical binding");
                    let depth = depth.parse().expect("binding depth");
                    if self.scope_depth < depth {
                        // The surrounding arm introduces this name in its own body.
                        Part::Js(name.into())
                    } else {
                        Part::Value(Value::Binding(depth, name.into()))
                    }
                } else if let Some(pc) = op.strip_prefix("g:").or_else(|| op.strip_prefix("b:")) {
                    Part::GetterArgs {
                        shared: op.starts_with('b'),
                        pc: if pc.is_empty() {
                            Value::NoPc
                        } else {
                            Value::Js(pc.into())
                        },
                    }
                } else if op == "no-pc" {
                    Part::Value(Value::NoPc)
                } else {
                    let i: usize = op.parse().expect("template call");
                    Part::Call(self.calls[i].clone())
                });
            }
        }
        result
    }

    pub fn mount(
        &mut self,
        params: &str,
        source: String,
        parent: Option<&str>,
        parent_site: Option<u32>,
    ) -> String {
        self.intern(Some(params), source, parent, parent_site)
    }

    pub fn slot_frame(&mut self, body: String) -> String {
        let call = self.mount("p,$slot", body, Some("p"), None);
        self.calls.last_mut().unwrap().takes_slot = true;
        call
    }

    pub fn expression(&mut self, source: String) -> String {
        self.intern(None, source, None, None)
    }

    fn intern(
        &mut self,
        params: Option<&str>,
        source: String,
        parent: Option<&str>,
        parent_site: Option<u32>,
    ) -> String {
        let mut body = self.parts(&source);
        // A region subject can report its enclosing element. Two uses under
        // the same element move their descendants while keeping that site.
        if let Some(parent) = parent_site {
            for part in &mut body {
                if matches!(part, Part::Site(n) if *n == parent) {
                    *part = Part::Value(Value::Js(parent.to_string().into()));
                }
            }
        }
        let base = body.iter_mut().filter_map(Part::site).map(|n| *n).min();
        if let Some(base) = base {
            for site in body.iter_mut().filter_map(Part::site) {
                *site -= base;
            }
        }

        let mut args = Vec::new();
        for value in body.iter_mut().flat_map(Part::values) {
            if let Value::Binding(depth, name) = value {
                if *depth > self.scope_depth {
                    // The parent declares this binding before calling the child.
                    *value = Value::Local(name.clone());
                    continue;
                }
            }
            if matches!(value, Value::Local(_)) {
                continue;
            }
            let i = args.len();
            args.push(std::mem::replace(value, Value::Param(i)));
        }
        let params: Option<Rc<str>> = params.map(Into::into);
        let index = self.index.entry(params.clone()).or_default();
        let id = match index.get(body.as_slice()) {
            Some(&id) => id,
            None => {
                let id = self.bodies.len();
                let body: Rc<[Part]> = body.into();
                index.insert(body.clone(), id);
                self.bodies.push(Template {
                    body,
                    params,
                    site: base.is_some(),
                    columns: args
                        .iter()
                        .map(|js| Column {
                            fixed: match js {
                                Value::Binding(depth, _) if *depth > self.declaration_depth => None,
                                _ => Some(js.clone()),
                            },
                            first: 0,
                        })
                        .collect(),
                });
                id
            }
        };
        self.bodies[id].observe(&args);
        let call = self.calls.len();
        self.calls.push(Call {
            id,
            base,
            args,
            parent: parent.map(Into::into),
            takes_slot: false,
        });
        format!("\0{call}\0")
    }

    pub fn render(self, view: String, enclosing: bool, prefix: &str) -> (String, String) {
        self.render_hoisting(view, enclosing, prefix, None)
    }

    /// The function shared body `i` is declared as, taking its captures as `env`.
    fn function(&self, i: usize, names: &[Option<String>], enclosing: bool, env: &str) -> String {
        let render = Render {
            templates: self,
            names,
            enclosing,
        };
        let t = &self.bodies[i];
        let mut params = Vec::new();
        if t.site {
            params.push("$site".to_string());
        }
        let mut captures = HashMap::new();
        let single = t.captures().take(2).count() == 1;
        let values: Vec<_> = t
            .columns
            .iter()
            .map(|column| {
                if let Some(value) = &column.fixed {
                    value.clone()
                } else {
                    let next = captures.len();
                    let index = captures.entry(column.first).or_insert(next);
                    let operand = if single {
                        env.to_string()
                    } else {
                        format!("{env}[{index}]")
                    };
                    Value::Local(operand.into())
                }
            })
            .collect();
        if !captures.is_empty() {
            params.push(env.to_string());
        }
        params.extend(self.argument.map(str::to_owned));
        params.extend(t.params.iter().map(ToString::to_string));
        let mut out = format!("({})=>", params.join(","));
        if t.params.is_some() {
            out.push('{');
        }
        render.expand(&t.body, Base::Relative(0), &values, &mut out);
        if t.params.is_some() {
            out.push('}');
        }
        out
    }

    /// As `render`, moving each shared function that reads nothing of its
    /// lexical scope to `hoist`, which declares each distinct one once.
    pub fn render_hoisting(
        self,
        view: String,
        enclosing: bool,
        prefix: &str,
        mut hoist: Option<Hoist<'_>>,
    ) -> (String, String) {
        if self.bodies.is_empty() && !view.contains('\0') {
            return (String::new(), view);
        }
        let view = self.parts(&view);
        let mut uses = vec![0usize; self.bodies.len()];
        for part in &view {
            if let Part::Call(call) = part {
                uses[call.id] += 1;
            }
        }
        // Children are interned first. An inlined parent copies its children
        // to every use. A shared parent emits them once.
        let all_names: Vec<_> = (0..self.bodies.len())
            .map(|i| Some(format!("{prefix}{i}")))
            .collect();
        let called = Render {
            templates: &self,
            names: &all_names,
            enclosing: false,
        };
        let mut names = vec![None; self.bodies.len()];
        for (i, t) in self.bodies.iter().enumerate().rev() {
            let n = uses[i];
            let name = all_names[i].as_ref().unwrap();
            if n > 1 {
                let threshold = (8 + (n + 1) * name.len()) / (n - 1);
                let literal: usize = t
                    .body
                    .iter()
                    .map(|p| if let Part::Js(js) = p { js.len() } else { 1 })
                    .sum();
                let share = literal > threshold
                    || t.body.iter().any(|p| matches!(p, Part::Call(_))) && {
                        // A small adapter may call several other mounts. Count what
                        // those calls emit, including their bindings and site offsets.
                        let values: Vec<_> = t
                            .columns
                            .iter()
                            .map(|c| c.fixed.clone().unwrap_or_else(|| Value::Local("$c".into())))
                            .collect();
                        let mut js = String::new();
                        called.expand(&t.body, Base::Relative(0), &values, &mut js);
                        js.len() > threshold
                    };
                if share {
                    names[i] = Some(name.clone());
                }
            }
            for part in t.body.iter() {
                if let Part::Call(call) = part {
                    uses[call.id] += if names[i].is_some() { 1 } else { n };
                }
            }
        }
        let mut declarations = String::new();
        for i in 0..names.len() {
            let Some(name) = names[i].clone() else {
                continue;
            };
            // A callee's name is settled before its callers render.
            if let Some(hoist) = hoist.as_mut() {
                if let Some(global) = hoist.adopt(|| self.function(i, &names, false, "$c0")) {
                    names[i] = Some(global);
                    continue;
                }
            }
            let env = format!("$c{}", self.declaration_depth);
            let function = self.function(i, &names, enclosing, &env);
            write!(declarations, "const {name}={function};").unwrap();
        }
        let render = Render {
            templates: &self,
            names: &names,
            enclosing,
        };
        let base = if enclosing {
            Base::Enclosing(0)
        } else {
            Base::Absolute(0)
        };
        let mut expanded = String::new();
        render.expand(&view, base, &[], &mut expanded);
        (declarations, expanded)
    }
}

/// Slot operands and diagnostic sites resolve in the caller, including when the frame is inlined.
#[derive(Clone, Copy)]
struct Slot<'a> {
    call: &'a Call,
    base: Base,
    args: &'a [Value],
}

struct Render<'a> {
    templates: &'a Templates,
    names: &'a [Option<String>],
    enclosing: bool,
}

impl Render<'_> {
    fn operand(&self, value: &Value) -> Rc<str> {
        match value {
            Value::Js(js) if self.enclosing => format!("\0v:{js}\0").into(),
            Value::Binding(depth, js)
                if self.enclosing && self.templates.declaration_depth > *depth =>
            {
                crate::code::lexical_operand(js, *depth).into()
            }
            Value::Binding(_, js) => js.clone(),
            Value::Js(js) | Value::Local(js) => js.clone(),
            Value::NoPc if self.enclosing => "\0no-pc\0".into(),
            Value::NoPc => "null".into(),
            Value::Param(_) => unreachable!("unresolved template parameter"),
        }
    }

    fn expand(&self, body: &[Part], base: Base, args: &[Value], out: &mut String) {
        self.expand_with_slot(body, base, args, None, out);
    }

    fn expand_with_slot(
        &self,
        body: &[Part],
        base: Base,
        args: &[Value],
        slot: Option<Slot<'_>>,
        out: &mut String,
    ) {
        let mut parts = body.iter();
        while let Some(part) = parts.next() {
            match part {
                Part::Slot(parent) => match slot {
                    Some(slot) => {
                        self.call(slot.call, slot.base, slot.args, Some(parent), None, out)
                    }
                    None => write!(out, "$slot({parent});").unwrap(),
                },
                Part::Js(js) => out.push_str(js),
                Part::Site(n) => out.push_str(&base.plus(*n).js()),
                Part::Value(value) => out.push_str(&self.operand(value.resolve(args))),
                Part::GetterArgs { shared, pc } => {
                    let (capture, pc) = match pc.resolve(args) {
                        Value::Js(js) => (self.enclosing, Some(js.as_ref())),
                        Value::Local(js) => (false, Some(js.as_ref())),
                        Value::NoPc => (self.enclosing, None),
                        Value::Param(_) | Value::Binding(..) => {
                            unreachable!("invalid getter instruction")
                        }
                    };
                    out.push_str(&crate::code::getter_args(capture, *shared, pc));
                }
                Part::Call(call) => {
                    let content = call.takes_slot.then(|| {
                        let Some(Part::Call(content)) = parts.next() else {
                            unreachable!("a slot frame takes a mount")
                        };
                        Slot {
                            call: content,
                            base,
                            args,
                        }
                    });
                    self.call(call, base, args, call.parent.as_deref(), content, out);
                }
            }
        }
    }

    fn call(
        &self,
        call: &Call,
        base: Base,
        args: &[Value],
        parent: Option<&str>,
        slot: Option<Slot<'_>>,
        out: &mut String,
    ) {
        let t = &self.templates.bodies[call.id];
        if let Some(name) = &self.names[call.id] {
            out.push_str(name);
            let mut inputs: Vec<_> = call.base.map(|n| base.plus(n).js()).into_iter().collect();
            let captures: Vec<_> = t
                .captures()
                .map(|i| self.operand(call.args[i].resolve(args)))
                .collect();
            match captures.as_slice() {
                [] => {}
                [one] => inputs.push(one.to_string()),
                many => inputs.push(format!("[{}]", many.join(","))),
            }
            if let Some(parent) = parent {
                inputs.push(parent.to_string());
                write!(out, "({}", inputs.join(",")).unwrap();
                if let Some(slot) = slot {
                    out.push(',');
                    self.call(slot.call, slot.base, slot.args, None, None, out);
                }
                out.push_str(");");
            } else if t.params.is_none() {
                inputs.extend(self.templates.argument.map(str::to_owned));
                write!(out, "({})", inputs.join(",")).unwrap();
            } else if !inputs.is_empty() {
                write!(out, ".bind(null,{})", inputs.join(",")).unwrap();
            }
        } else {
            let values: Vec<_> = call.args.iter().map(|v| v.resolve(args).clone()).collect();
            let base = base.plus(call.base.unwrap_or(0));
            let Some(params) = &t.params else {
                self.expand(&t.body, base, &values, out);
                return;
            };
            match parent {
                Some("p") => out.push('{'),
                // The parent can have the same local name as a child.
                Some(parent) => write!(out, "{{const p={parent};{{").unwrap(),
                None => write!(out, "({params})=>{{").unwrap(),
            }
            self.expand_with_slot(&t.body, base, &values, slot, out);
            out.push('}');
            if parent.is_some_and(|p| p != "p") {
                out.push('}');
            }
        }
    }
}

/// Shared mount functions declared once at the root of the view, for every
/// scope whose function reads nothing that scope binds.
#[derive(Default)]
pub(super) struct Hoisted {
    by_function: HashMap<String, String>,
    names: std::collections::HashSet<String>,
    declarations: String,
}

impl Hoisted {
    /// The declarations so far, for the root scope to make first.
    pub fn take(&mut self) -> String {
        self.by_function.clear();
        self.names.clear();
        std::mem::take(&mut self.declarations)
    }
}

pub(super) struct Hoist<'a> {
    pub table: &'a mut Hoisted,
    /// Whether a name is bound where the root's declarations are made.
    pub root: &'a dyn Fn(&str) -> bool,
}

impl Hoist<'_> {
    /// The root's name for a scope's shared function, when it reads only
    /// its parameters, its own bindings and the root's. `canonical()` is
    /// the function with the operands an enclosing shared body would take
    /// written in, and its captures named independently of the scope's
    /// depth; the root declares each distinct one once.
    fn adopt(&mut self, canonical: impl FnOnce() -> String) -> Option<String> {
        let canonical = canonical();
        // A site or operand left for an enclosing shared body to supply.
        if canonical.contains('\0') {
            return None;
        }
        let free = free_names(&canonical)?;
        let table = &*self.table;
        if !free
            .iter()
            .all(|name| table.names.contains(*name) || (self.root)(name))
        {
            return None;
        }
        if let Some(name) = self.table.by_function.get(&canonical) {
            return Some(name.clone());
        }
        let name = format!("$V{}", self.table.by_function.len());
        write!(self.table.declarations, "const {name}={canonical};").unwrap();
        self.table.names.insert(name.clone());
        self.table.by_function.insert(canonical, name.clone());
        Some(name)
    }
}

/// Keywords and the globals generated code reads.
const KNOWN: &[&str] = &[
    "break",
    "case",
    "catch",
    "const",
    "continue",
    "default",
    "delete",
    "do",
    "else",
    "false",
    "finally",
    "for",
    "if",
    "in",
    "instanceof",
    "let",
    "new",
    "null",
    "of",
    "return",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typeof",
    "undefined",
    "var",
    "void",
    "while",
    "NaN",
    "Infinity",
    "Array",
    "BigInt",
    "Boolean",
    "Date",
    "Error",
    "Intl",
    "JSON",
    "Map",
    "Math",
    "Number",
    "Object",
    "Promise",
    "RegExp",
    "Set",
    "String",
    "Symbol",
    "globalThis",
    "isFinite",
    "isNaN",
    "parseFloat",
    "parseInt",
    "encodeURIComponent",
    "decodeURIComponent",
];

#[derive(Clone, Copy, PartialEq)]
enum Tok<'a> {
    Id(&'a str),
    Punct(u8),
    Literal,
}

/// The JavaScript of generated code as tokens; `None` where a template
/// literal or anything this reading does not follow appears.
fn tokens(js: &str) -> Option<Vec<Tok<'_>>> {
    let b = js.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c == b'$';
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() {
            i += 1;
        } else if c == b'"' || c == b'\'' {
            i += 1;
            while i < b.len() && b[i] != c {
                i += if b[i] == b'\\' { 2 } else { 1 };
            }
            if i >= b.len() {
                return None;
            }
            i += 1;
            out.push(Tok::Literal);
        } else if c == b'`' || c >= 0x80 {
            return None;
        } else if c.is_ascii_digit() || (c == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit))
        {
            while i < b.len() && (ident(b[i]) || b[i] == b'.') {
                i += 1;
            }
            out.push(Tok::Literal);
        } else if ident(c) {
            let start = i;
            while i < b.len() && ident(b[i]) {
                i += 1;
            }
            out.push(Tok::Id(&js[start..i]));
        } else if c == b'/' {
            if b.get(i + 1).is_some_and(|&n| n == b'/' || n == b'*') {
                return None;
            }
            let regex = match out.last() {
                None => true,
                Some(Tok::Punct(p)) => b"(,=:[!&|?{};+-*%<>~^".contains(p),
                Some(Tok::Id(k)) => matches!(*k, "return" | "typeof" | "void" | "in" | "of"),
                Some(Tok::Literal) => false,
            };
            i += 1;
            if regex {
                let mut class = false;
                while i < b.len() && (class || b[i] != b'/') {
                    match b[i] {
                        b'\\' => i += 1,
                        b'[' => class = true,
                        b']' => class = false,
                        _ => {}
                    }
                    i += 1;
                }
                if i >= b.len() {
                    return None;
                }
                i += 1;
                while i < b.len() && b[i].is_ascii_alphabetic() {
                    i += 1;
                }
                out.push(Tok::Literal);
            } else {
                out.push(Tok::Punct(c));
            }
        } else {
            out.push(Tok::Punct(c));
            i += 1;
        }
    }
    Some(out)
}

/// The names `js` reads that it does not bind itself. A name it binds
/// anywhere counts as bound throughout, which suits generated code: a
/// nested binding never shadows a name of an enclosing scope.
fn free_names(js: &str) -> Option<Vec<&str>> {
    let t = tokens(js)?;
    let mut bound = std::collections::HashSet::new();
    let mut skip = vec![false; t.len()];
    let id = |k: usize| match t.get(k) {
        Some(Tok::Id(n)) => Some(*n),
        _ => None,
    };
    let punct = |k: usize, p: u8| t.get(k) == Some(&Tok::Punct(p));
    let arrow = |k: usize| punct(k, b'=') && punct(k + 1, b'>');
    for k in 0..t.len() {
        match t[k] {
            Tok::Id("function" | "class" | "var" | "with" | "eval" | "arguments") => return None,
            Tok::Id("const" | "let") => {
                // Each declarator: a name at the start or after a comma, until the `;`.
                let (mut n, mut depth, mut name_next) = (k + 1, 0usize, true);
                while n < t.len() {
                    match t[n] {
                        Tok::Id(name) if depth == 0 && name_next => {
                            bound.insert(name);
                            skip[n] = true;
                        }
                        Tok::Punct(b'(' | b'[' | b'{') => depth += 1,
                        Tok::Punct(b')' | b']' | b'}') if depth == 0 => break,
                        Tok::Punct(b')' | b']' | b'}') => depth -= 1,
                        Tok::Punct(b';') if depth == 0 => break,
                        _ => {}
                    }
                    name_next = depth == 0 && t[n] == Tok::Punct(b',');
                    n += 1;
                }
            }
            Tok::Id("catch") if punct(k + 1, b'(') => {
                if let Some(name) = id(k + 2) {
                    bound.insert(name);
                    skip[k + 2] = true;
                }
            }
            Tok::Id("break" | "continue") => {
                if id(k + 1).is_some() {
                    skip[k + 1] = true;
                }
            }
            Tok::Id(name) if arrow(k + 1) => {
                bound.insert(name);
                skip[k] = true;
            }
            Tok::Id(_) if punct(k + 1, b':') => {
                // A property name or a label.
                if k == 0 || matches!(t[k - 1], Tok::Punct(b'{' | b',' | b';' | b'}')) {
                    skip[k] = true;
                }
            }
            // A member, not a spread.
            Tok::Id(_) if k > 0 && punct(k - 1, b'.') && !(k > 1 && punct(k - 2, b'.')) => {
                skip[k] = true
            }
            Tok::Punct(b')') if arrow(k + 1) => {
                let mut n = k;
                while n > 0 && !punct(n - 1, b'(') {
                    n -= 1;
                    match t[n] {
                        Tok::Id(name) => {
                            bound.insert(name);
                            skip[n] = true;
                        }
                        Tok::Punct(b',') => {}
                        _ => return None,
                    }
                }
            }
            _ => {}
        }
    }
    let mut free: Vec<&str> = t
        .iter()
        .zip(&skip)
        .filter_map(|(tok, &skipped)| match tok {
            Tok::Id(name) if !skipped && !bound.contains(name) && !KNOWN.contains(name) => {
                Some(*name)
            }
            _ => None,
        })
        .collect();
    free.sort_unstable();
    free.dedup();
    Some(free)
}

#[cfg(test)]
mod tests {
    use super::free_names;

    #[test]
    fn free_names_leave_out_parameters_bindings_keys_and_labels() {
        let js = r#"($site,$c,p)=>{const v0=h(p,"img",5,{"a":"b"},0);let s0,s1;const $f=(a,b)=>a,$n=q.length;let $k=1,$b=f(1,2);L3:{if(!x_endsWith($c[0],"-f"))break L3;s0={s:0,n:i0()};}P(v0,"src",()=>cc("a/b",$c,10)?.x);q.map(l0=>l0+r_1()).y;g({...$a1});}"#;
        assert_eq!(
            free_names(js).unwrap(),
            [
                "$a1",
                "P",
                "cc",
                "f",
                "g",
                "h",
                "i0",
                "q",
                "r_1",
                "x_endsWith"
            ]
        );
    }

    #[test]
    fn free_names_follow_regex_literals_and_refuse_template_literals() {
        assert_eq!(
            free_names(r#"(v)=>/"[^"/]*"/i.test(v)?a:b"#).unwrap(),
            ["a", "b"]
        );
        assert_eq!(free_names("(v)=>`${v}`"), None);
    }
}
