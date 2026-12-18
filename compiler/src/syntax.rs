//! viz-lang declarations and a deliberately small subset of Rust expressions.
use crate::{Body, Def, Diagnostic, Expr, Param, Program, Type, VizResult};
use proc_macro2::{Span, TokenStream, TokenTree};
use quote::ToTokens;
use std::{collections::BTreeSet, fmt};
use syn::{
    Error, Ident, LitBool, LitFloat, LitInt, LitStr, Result, Token, braced, bracketed,
    parenthesized,
    parse::{Parse, ParseStream, Parser, discouraged::Speculative},
    spanned::Spanned,
};

syn::custom_punctuation!(Pipe, |>);

mod kw {
    syn::custom_keyword!(law);
    syn::custom_keyword!(chart);
    syn::custom_keyword!(kernel);
    syn::custom_keyword!(when);
    syn::custom_keyword!(rust);
    syn::custom_keyword!(spec);
    syn::custom_keyword!(needs);
    syn::custom_keyword!(requires);
    syn::custom_keyword!(ensures);
}

const MAX_BYTES: usize = 1 << 20;
const MAX_DEPTH: usize = 48;

/// Also used to check names supplied by agent operations outside source text.
pub fn valid_name(name: &str) -> bool {
    rust_ident(name)
        && crate::builtin(name).is_none()
        && !matches!(
            name,
            "chart"
                | "kernel"
                | "when"
                | "rust"
                | "spec"
                | "law"
                | "needs"
                | "requires"
                | "ensures"
                | "result"
                | "Ok"
                | "Err"
        )
}

fn rust_ident(name: &str) -> bool {
    name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && name != "gen"
        && syn::parse_str::<Ident>(name).is_ok_and(|id| id == name)
}

fn name(id: &Ident) -> Result<String> {
    let s = id.to_string();
    if valid_name(&s) {
        Ok(s)
    } else {
        Err(Error::new(
            id.span(),
            "expected an unreserved ASCII identifier",
        ))
    }
}

fn diagnostic(span: Span, message: impl Into<String>) -> Diagnostic {
    let pos = span.start();
    let mut error = Diagnostic::new("E_PARSE", message);
    error.location = Some((pos.line, pos.column + 1));
    error
}

// Bound token trees before syn builds its recursive buffer. Comments and
// string contents are already distinguished from delimiters by proc_macro2.
fn preflight(tokens: TokenStream, depth: usize, count: &mut usize) -> Result<bool> {
    let mut has_pipe = false;
    let mut bar = false;
    for token in tokens {
        if let TokenTree::Punct(p) = &token {
            has_pipe |= bar && p.as_char() == '>';
            bar = p.as_char() == '|' && p.spacing() == proc_macro2::Spacing::Joint;
        } else {
            bar = false;
        }
        *count += 1;
        if *count > 100_000 {
            return Err(Error::new(token.span(), "source exceeds 100,000 tokens"));
        }
        match token {
            TokenTree::Group(g) => {
                if depth == 32 {
                    return Err(Error::new(g.span(), "delimiter nesting exceeds 32"));
                }
                has_pipe |= preflight(g.stream(), depth + 1, count)?;
            }
            TokenTree::Punct(p) if p.as_char() == '#' => {
                return Err(Error::new(
                    p.span(),
                    "attributes and doc comments are unsupported",
                ));
            }
            TokenTree::Literal(lit) => {
                let text = lit.to_string();
                if text.len() > 128 && text.as_bytes()[0].is_ascii_digit() {
                    return Err(Error::new(lit.span(), "numeric literal exceeds 128 bytes"));
                }
            }
            _ => {}
        }
    }
    Ok(has_pipe)
}

/// Parse one complete expression for a typed semantic edit. Trailing
/// declarations are rejected by parse2 instead of being spliced into a chart.
pub fn parse_expression(text: &str) -> VizResult<Expr> {
    if text.len() > MAX_BYTES {
        return Err(Diagnostic::new("E_PARSE", "expression exceeds 1 MiB"));
    }
    let tokens = text
        .parse::<TokenStream>()
        .map_err(|e| diagnostic(e.span(), e.to_string()))?;
    preflight(tokens.clone(), 0, &mut 0).map_err(|e| diagnostic(e.span(), e.to_string()))?;
    let parser = |stream: ParseStream| Context::new(false).expression(stream, 1).map(|n| n.value);
    parser
        .parse2(tokens)
        .map_err(|e| diagnostic(e.span(), e.to_string()))
}

pub fn parse(source: &str) -> VizResult<Program> {
    parse_with_imports(source).map(|(p, _)| p)
}

// The bundled catalogue needs to distinguish a definition declared in
// this module from its imported closure. Stored programs remain resolved.
pub(crate) fn parse_with_imports(source: &str) -> VizResult<(Program, BTreeSet<String>)> {
    if source.len() > MAX_BYTES {
        return Err(Diagnostic::new("E_PARSE", "source exceeds 1 MiB"));
    }
    let tokens = source
        .parse::<TokenStream>()
        .map_err(|e| diagnostic(e.span(), e.to_string()))?;
    let mut current = None;
    let parser = |input: ParseStream| {
        let mut program = Program::new();
        let mut imported = BTreeSet::new();
        let mut roots = BTreeSet::new();
        while !input.is_empty() {
            let position = input.span();
            let mut def = if input.peek(Token![use]) {
                input.parse::<Token![use]>()?;
                let path = input.call(syn::Path::parse_mod_style)?;
                input.parse::<Token![;]>()?;
                let parts = path
                    .segments
                    .iter()
                    .map(|p| p.ident.to_string())
                    .collect::<Vec<_>>();
                match parts.as_slice() {
                    [root, module, name] if root == "std" && path.leading_colon.is_none() => {
                        if !roots.insert(name.clone()) {
                            return Err(Error::new(position, format!("duplicate import {name}")));
                        }
                        let defs = crate::stdlib::linked(module, name)
                            .map_err(|e| Error::new(position, e.message))?;
                        for (n, d) in defs {
                            if program.contains_key(&n)
                                && (!imported.contains(&n) || program[&n] != d)
                            {
                                return Err(Error::new(
                                    position,
                                    format!("import conflicts with {n}"),
                                ));
                            }
                            imported.insert(n.clone());
                            program.insert(n, d);
                        }
                        continue;
                    }
                    _ => return Err(Error::new(position, "expected use std::module::name;")),
                }
            } else {
                definition(input, &mut current)?
            };
            // Expand the original link shorthand just like explicit imports.
            // Render references explicitly so editing a stored chart never
            // silently restores the default implementations.
            if let Body::Chart(plot) = &mut def.body
                && let Some(links) = &mut plot.links
                && links.bin.is_empty()
            {
                links.bin = "linked_bin".into();
                links.selection = "linked_selected".into();
                for name in [&links.bin, &links.selection] {
                    if imported.contains(name) {
                        continue;
                    }
                    let helper = crate::stdlib::resolve("links", name)
                        .map_err(|e| Error::new(position, e.message))?;
                    if program.contains_key(name) {
                        return Err(Error::new(
                            position,
                            format!(
                                "implicit import conflicts with {name}, specify using in the link block"
                            ),
                        ));
                    }
                    imported.insert(name.clone());
                    program.insert(name.clone(), helper);
                }
            }
            if program.contains_key(&def.name) {
                return Err(Error::new(
                    position,
                    format!("duplicate definition {}", def.name),
                ));
            }
            program.insert(def.name.clone(), def);
            current = None;
        }
        Ok((program, imported))
    };
    let piped =
        preflight(tokens.clone(), 0, &mut 0).map_err(|e| diagnostic(e.span(), e.to_string()))?;
    let (program, imported) = parser.parse2(tokens).map_err(|error| {
        let mut d = diagnostic(error.span(), error.to_string());
        d.definition = current;
        d
    })?;
    // A flat pipeline expands to nested calls. Derived columns also expand
    // once per coordinate. Keep the projection within ordinary parser limits.
    if piped {
        let canonical = render(&program);
        if canonical.len() > MAX_BYTES {
            return Err(Diagnostic::new(
                "E_PARSE",
                "expanded pipeline exceeds 1 MiB",
            ));
        }
        let expanded = canonical
            .parse::<TokenStream>()
            .map_err(|e| diagnostic(e.span(), e.to_string()))?;
        preflight(expanded, 0, &mut 0).map_err(|e| {
            Diagnostic::new("E_PARSE", format!("expanded pipeline: {e}"))
                .hint("Split a long pipeline into named helpers")
        })?;
    }
    Ok((program, imported))
}

fn definition(input: ParseStream, current: &mut Option<String>) -> Result<Def> {
    let public = input.parse::<Option<Token![pub]>>()?.is_some();
    let chart = input.peek(kw::chart);
    let kernel = input.peek(kw::kernel);
    let law = input.peek(kw::law);
    let rust = input.peek(kw::rust);
    let spec = input.peek(kw::spec);
    if public && (law || rust || spec) {
        return Err(input.error("only a viz-lang function can be public"));
    }
    if chart {
        input.parse::<kw::chart>()?;
    } else if kernel {
        input.parse::<kw::kernel>()?;
    } else if law {
        input.parse::<kw::law>()?;
    } else {
        if rust {
            input.parse::<kw::rust>()?;
        } else if spec {
            input.parse::<kw::spec>()?;
        }
        input.parse::<Token![fn]>()?;
    }
    let id = input.parse::<Ident>()?;
    let ident = name(&id)?;
    *current = Some(ident.clone());
    let args;
    parenthesized!(args in input);
    let mut params = Vec::new();
    let max_params = if law { 16 } else { 32 };
    while !args.is_empty() {
        if params.len() == max_params {
            return Err(args.error(format!("expected at most {max_params} parameters")));
        }
        let name = name(&args.parse()?)?;
        args.parse::<Token![:]>()?;
        let ty = ty(&args, 0)?;
        let range = match (&ty, law) {
            (Type::I64, true) => {
                args.parse::<Token![in]>()?;
                let low = bound(&args)?;
                args.parse::<Token![..=]>()?;
                Some((low, bound(&args)?))
            }
            (Type::Bool, true) | (_, false) => None,
            _ => return Err(args.error("law parameters must be bounded i64 or bool")),
        };
        params.push(Param { name, ty, range });
        if !args.is_empty() {
            args.parse::<Token![,]>()?;
        }
    }

    let mut needs = BTreeSet::new();
    let mut requires = Vec::new();
    let mut ensures = Vec::new();
    let (ret, body) = if chart {
        let plot = chart_body(input)?;
        (Type::Chart(plot.marks.len()), Body::Chart(plot))
    } else if law {
        (
            Type::Bool,
            Body::Law(Context::new(false).block(input)?.value),
        )
    } else {
        input.parse::<Token![->]>()?;
        let ret = ty(input, 0)?;
        if !spec && input.peek(kw::needs) {
            input.parse::<kw::needs>()?;
            let content;
            bracketed!(content in input);
            for effect in content.parse_terminated(Ident::parse, Token![,])? {
                if !needs.insert(name(&effect)?) {
                    return Err(Error::new(effect.span(), "duplicate capability"));
                }
            }
        }
        let body = if rust {
            input.parse::<Token![=]>()?;
            let path = rust_path(input)?;
            input.parse::<Token![;]>()?;
            Body::Rust(path)
        } else {
            while input.peek(kw::requires) || input.peek(kw::ensures) {
                let post = input.peek(kw::ensures);
                let clauses = if post {
                    input.parse::<kw::ensures>()?;
                    &mut ensures
                } else {
                    input.parse::<kw::requires>()?;
                    &mut requires
                };
                // With no struct literals, a following body brace always
                // terminates a complete contract expression.
                clauses.push(Context::new(post).expression(input, 1)?.value);
            }
            let body = Context::new(false).block(input)?.value;
            if spec {
                Body::Spec(body)
            } else if kernel {
                Body::Kernel(body)
            } else {
                Body::Fn(body)
            }
        };
        (ret, body)
    };
    Ok(Def {
        name: ident,
        public,
        params,
        ret,
        needs,
        requires,
        ensures,
        body,
    })
}

fn rust_path(input: ParseStream) -> Result<String> {
    let path = input.call(syn::Path::parse_mod_style)?;
    let mut parts = Vec::new();
    if let Some(colon) = path.leading_colon {
        return Err(Error::new(
            colon.span(),
            "use a crate or dependency name as the path root",
        ));
    }
    if path.segments.len() < 2 {
        return Err(Error::new(
            path.span(),
            "qualify imports with crate::, super:: or a dependency",
        ));
    }
    for (i, seg) in path.segments.iter().enumerate() {
        let part = seg.ident.to_string();
        let root = i == 0 && matches!(part.as_str(), "crate" | "super");
        if !root && !rust_ident(&part) {
            return Err(Error::new(seg.ident.span(), "invalid Rust path component"));
        }
        parts.push(part);
    }
    Ok(parts.join("::"))
}

fn ty(input: ParseStream, depth: usize) -> Result<Type> {
    let id = input.parse::<Ident>()?;
    match id.to_string().as_str() {
        "i64" => Ok(Type::I64),
        "f64" => Ok(Type::F64),
        "bool" => Ok(Type::Bool),
        "String" => Ok(Type::String),
        "Result" => {
            if depth == 16 {
                return Err(Error::new(id.span(), "Result nesting exceeds 16"));
            }
            input.parse::<Token![<]>()?;
            let ok = ty(input, depth + 1)?;
            input.parse::<Token![,]>()?;
            let err = ty(input, depth + 1)?;
            input.parse::<Token![>]>()?;
            Ok(Type::Result(Box::new(ok), Box::new(err)))
        }
        _ => Err(Error::new(
            id.span(),
            "expected i64, f64, bool, String or Result<T, E>",
        )),
    }
}

fn bound(input: ParseStream) -> Result<i64> {
    let negative = input.parse::<Option<Token![-]>>()?.is_some();
    integer(&input.parse()?, negative)
}

fn int_literal(lit: &LitInt, negative: bool) -> Result<Expr> {
    if lit.suffix() == "f64" {
        let raw = lit.to_string();
        if raw.starts_with("0x") || raw.starts_with("0b") || raw.starts_with("0o") {
            return Err(Error::new(
                lit.span(),
                "expected a decimal floating point literal",
            ));
        }
        let x = lit.base10_parse::<f64>()?;
        return float_literal(lit.span(), if negative { -x } else { x });
    }
    Ok(Expr::Int(integer(lit, negative)?))
}

fn float_literal(span: Span, x: f64) -> Result<Expr> {
    if !x.is_finite() {
        return Err(Error::new(span, "expected a finite f64 literal"));
    }
    Ok(Expr::Float(x.to_bits()))
}

fn integer(lit: &LitInt, negative: bool) -> Result<i64> {
    if !matches!(lit.suffix(), "" | "i64") {
        return Err(Error::new(lit.span(), "only the i64 suffix is supported"));
    }
    // Widen first so that the magnitude of i64::MIN is expressible.
    let n = i128::from(lit.base10_parse::<u64>()?);
    i64::try_from(if negative { -n } else { n })
        .map_err(|_| Error::new(lit.span(), "integer outside i64 range"))
}

// Parsing depth bounds recursion even for invalid input. Height also catches
// flat chains such as a + b + c or x???? that build deep trees in a loop.
#[derive(Clone)]
struct Node {
    value: Expr,
    height: usize,
}

type Binding = (Span, String, Node);

impl Node {
    fn new(span: Span, value: Expr, child_height: usize) -> Result<Self> {
        if child_height >= MAX_DEPTH {
            return Err(Error::new(span, "expression depth exceeds 48"));
        }
        Ok(Self {
            value,
            height: child_height + 1,
        })
    }

    fn with_bindings(mut self, bindings: impl DoubleEndedIterator<Item = Binding>) -> Result<Self> {
        for (span, var, init) in bindings.rev() {
            let height = init.height.max(self.height);
            self = Self::new(
                span,
                Expr::Let(var, init.value.into(), self.value.into()),
                height,
            )?;
        }
        Ok(self)
    }
}

#[derive(Clone, Copy)]
struct Context {
    post: bool,
    depth: usize,
}

impl Context {
    fn new(post: bool) -> Self {
        Self { post, depth: 0 }
    }

    fn nested(self, input: ParseStream) -> Result<Self> {
        if self.depth >= MAX_DEPTH {
            return Err(input.error("expression nesting exceeds 48"));
        }
        Ok(Self {
            depth: self.depth + 1,
            ..self
        })
    }

    // Lower statements to nested Let(name, value, remainder) expressions.
    fn block(self, input: ParseStream) -> Result<Node> {
        let content;
        braced!(content in input);
        let mut bindings = Vec::new();
        while content.peek(Token![let]) {
            if bindings.len() >= MAX_DEPTH {
                return Err(content.error("too many let bindings"));
            }
            let span = content.parse::<Token![let]>()?.span;
            let var = name(&content.parse()?)?;
            content.parse::<Token![=]>()?;
            let init = self.expression(&content, 1)?;
            content.parse::<Token![;]>()?;
            bindings.push((span, var, init));
        }
        let tail = self.expression(&content, 1)?;
        if !content.is_empty() {
            return Err(content.error("end the block with a value without a semicolon"));
        }
        tail.with_bindings(bindings.into_iter())
    }

    // Precedence climbing keeps infix chains left-associative. Rust requires
    // explicit grouping when one comparison consumes another.
    fn expression(self, input: ParseStream, min: u8) -> Result<Node> {
        let mut left = self.prefix(input)?;
        let mut compared = false;
        loop {
            // A pipe consumes the whole expression on its left. Its only
            // allowed destination is a named call, with an optional '?'.
            if input.peek(Pipe) {
                if min > 1 {
                    break;
                }
                input.parse::<Pipe>()?;
                let id = input.parse::<Ident>()?;
                let piped = self.call(input, id, Some(left))?;
                left = Self::postfix(input, piped)?;
                compared = false;
                continue;
            }
            let ahead = input.fork();
            let Ok(token) = ahead.parse::<syn::BinOp>() else {
                break;
            };
            let op = token.to_token_stream().to_string();
            let Some(prec) = precedence(&op) else {
                return Err(Error::new(token.span(), "unsupported binary operator"));
            };
            if prec < min {
                break;
            }
            if prec == 3 {
                if compared {
                    return Err(input.error("parenthesize nested comparisons"));
                }
                compared = true;
            }
            input.advance_to(&ahead);
            let right = self.nested(input)?.expression(input, prec + 1)?;
            let height = left.height.max(right.height);
            left = Node::new(
                token.span(),
                Expr::Binary(op, left.value.into(), right.value.into()),
                height,
            )?;
        }
        Ok(left)
    }

    fn prefix(self, input: ParseStream) -> Result<Node> {
        let span = input.span();
        if input.peek(Token![-]) || input.peek(Token![!]) {
            let op = if input.peek(Token![-]) {
                input.parse::<Token![-]>()?;
                // Parse the signed literal as one unit, including i64::MIN.
                if !input.peek(Token![-]) && input.peek(LitInt) && !input.peek2(Token![?]) {
                    return Node::new(span, int_literal(&input.parse()?, true)?, 0);
                }
                "-"
            } else {
                input.parse::<Token![!]>()?;
                "!"
            };
            let arg = self.nested(input)?.prefix(input)?;
            if op == "-"
                && let Expr::Int(v) = arg.value
                && v >= 0
            {
                return Node::new(span, Expr::Int(-v), 0);
            }
            if op == "-"
                && let Expr::Float(bits) = arg.value
            {
                return Node::new(span, Expr::Float((-f64::from_bits(bits)).to_bits()), 0);
            }
            return Node::new(span, Expr::Unary(op.into(), arg.value.into()), arg.height);
        }
        Self::postfix(input, self.atom(input)?)
    }

    fn postfix(input: ParseStream, mut value: Node) -> Result<Node> {
        while let Some(question) = input.parse::<Option<Token![?]>>()? {
            value = Node::new(question.span, Expr::Try(value.value.into()), value.height)?;
        }
        Ok(value)
    }

    fn call(self, input: ParseStream, id: Ident, first: Option<Node>) -> Result<Node> {
        let callee = if id == "Ok" || id == "Err" || crate::builtin(&id.to_string()).is_some() {
            id.to_string()
        } else {
            name(&id)?
        };
        let mut args = Vec::new();
        let mut height = 0;
        if let Some(arg) = first {
            height = arg.height;
            args.push(arg.value);
        }
        let inner;
        parenthesized!(inner in input);
        while !inner.is_empty() {
            let arg = self.nested(&inner)?.expression(&inner, 1)?;
            height = height.max(arg.height);
            args.push(arg.value);
            if !inner.is_empty() {
                inner.parse::<Token![,]>()?;
            }
        }
        Node::new(id.span(), Expr::Call(callee, args), height)
    }

    fn atom(self, input: ParseStream) -> Result<Node> {
        let span = input.span();
        if input.peek(syn::token::Paren) {
            let inner;
            parenthesized!(inner in input);
            let result = self.nested(&inner)?.expression(&inner, 1)?;
            if !inner.is_empty() {
                return Err(inner.error("expected one expression"));
            }
            return Ok(result);
        }
        if input.peek(syn::token::Brace) {
            return self.nested(input)?.block(input);
        }
        if input.peek(Token![if]) {
            input.parse::<Token![if]>()?;
            let inner = self.nested(input)?;
            let test = inner.expression(input, 1)?;
            let yes = inner.block(input)?;
            input.parse::<Token![else]>()?;
            let no = if input.peek(Token![if]) {
                inner.atom(input)?
            } else {
                inner.block(input)?
            };
            let height = test.height.max(yes.height).max(no.height);
            return Node::new(
                span,
                Expr::If(test.value.into(), yes.value.into(), no.value.into()),
                height,
            );
        }
        let value = if input.peek(LitInt) {
            int_literal(&input.parse()?, false)?
        } else if input.peek(LitFloat) {
            let lit = input.parse::<LitFloat>()?;
            if !matches!(lit.suffix(), "" | "f64") {
                return Err(Error::new(lit.span(), "only the f64 suffix is supported"));
            }
            float_literal(lit.span(), lit.base10_parse()?)?
        } else if input.peek(LitBool) {
            Expr::Bool(input.parse::<LitBool>()?.value)
        } else if input.peek(LitStr) {
            let s = input.parse::<LitStr>()?;
            if !s.suffix().is_empty() {
                return Err(Error::new(s.span(), "unexpected string suffix"));
            }
            Expr::Str(s.value())
        } else if input.peek(Ident) {
            let id = input.parse::<Ident>()?;
            if input.peek(syn::token::Paren) {
                return self.call(input, id, None);
            }
            Expr::Var(if self.post && id == "result" {
                "result".into()
            } else {
                name(&id)?
            })
        } else {
            return Err(input.error("expected a literal, name, call, if or block expression"));
        };
        Node::new(span, value, 0)
    }
}

fn precedence(op: &str) -> Option<u8> {
    Some(match op {
        "||" => 1,
        "&&" => 2,
        "==" | "!=" | "<" | "<=" | ">" | ">=" => 3,
        "+" | "-" => 4,
        "*" | "/" | "%" => 5,
        _ => return None,
    })
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Type::Chart(n) => write!(f, "chart[{n}]"),
            Type::I64 => f.write_str("i64"),
            Type::F64 => f.write_str("f64"),
            Type::Bool => f.write_str("bool"),
            Type::String => f.write_str("String"),
            Type::Result(ok, err) => write!(f, "Result<{ok}, {err}>"),
        }
    }
}

/// Produce a deterministic, readable projection for review and reimport.
pub fn render(program: &Program) -> String {
    program
        .values()
        .map(render_def)
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn render_def(d: &Def) -> String {
    let keyword = match d.body {
        Body::Chart(_) if d.public => "pub chart",
        Body::Chart(_) => "chart",
        Body::Kernel(_) if d.public => "pub kernel",
        Body::Kernel(_) => "kernel",
        Body::Fn(_) if d.public => "pub fn",
        Body::Fn(_) => "fn",
        Body::Spec(_) => "spec fn",
        Body::Rust(_) => "rust fn",
        Body::Law(_) => "law",
    };
    let params = d
        .params
        .iter()
        .map(|p| {
            let mut s = format!("{}: {}", p.name, p.ty);
            if let Some((lo, hi)) = p.range {
                s.push_str(&format!(" in {lo}..={hi}"));
            }
            s
        })
        .collect::<Vec<_>>()
        .join(", ");
    let mut out = format!("{keyword} {}({params})", d.name);
    if let Body::Chart(plot) = &d.body {
        return render_chart(out, plot);
    }
    if !matches!(d.body, Body::Law(_)) {
        out.push_str(&format!(" -> {}", d.ret));
    }
    if !d.needs.is_empty() {
        let needs = d.needs.iter().cloned().collect::<Vec<_>>().join(", ");
        out.push_str(&format!(" needs [{needs}]"));
    }
    if let Body::Rust(path) = &d.body {
        return format!("{out} = {path};\n");
    }
    for (kind, clauses) in [("requires", &d.requires), ("ensures", &d.ensures)] {
        for clause in clauses {
            out.push_str(&format!("\n    {kind} {}", print_expr(clause, 1, 0)));
        }
    }
    out.push(if d.requires.is_empty() && d.ensures.is_empty() {
        ' '
    } else {
        '\n'
    });
    if let Body::Fn(e) | Body::Kernel(e) | Body::Spec(e) | Body::Law(e) = &d.body {
        out.push_str(&print_block(e, 0));
    }
    out.push('\n');
    out
}

fn print_block(mut e: &Expr, indent: usize) -> String {
    let pad = "    ".repeat(indent);
    let mut out = String::from("{\n");
    while let Expr::Let(var, value, body) = e {
        out.push_str(&format!(
            "{pad}    let {var} = {};\n",
            print_expr(value, indent + 1, 0)
        ));
        e = body;
    }
    out.push_str(&format!(
        "{pad}    {}\n{pad}}}",
        print_expr(e, indent + 1, 0)
    ));
    out
}

// Preserve grouping even when reassociation is mathematically valid.
// Different groupings can encounter different checked arithmetic failures.
fn print_expr(e: &Expr, indent: usize, min: u8) -> String {
    let part = |arg: &Expr, prec| print_expr(arg, indent, prec);
    let (text, prec) = match e {
        Expr::Int(x) => (x.to_string(), if *x < 0 { 6 } else { 8 }),
        Expr::Float(bits) => {
            let x = f64::from_bits(*bits);
            (format!("{x:?}"), if x.is_sign_negative() { 6 } else { 8 })
        }
        Expr::Bool(x) => (x.to_string(), 8),
        Expr::Str(s) => (format!("{s:?}"), 8),
        Expr::Var(n) => (n.clone(), 8),
        Expr::Call(n, args) => {
            let items = args
                .iter()
                .map(|a| part(a, 0))
                .collect::<Vec<_>>()
                .join(", ");
            (format!("{n}({items})"), 8)
        }
        Expr::Try(x) => (format!("{}?", part(x, 7)), 7),
        Expr::Unary(op, x) => {
            let arg = part(x, 6);
            let gap = if op == "-" && arg.starts_with('-') {
                " "
            } else {
                ""
            };
            (format!("{op}{gap}{arg}"), 6)
        }
        Expr::Binary(op, a, b) => {
            let p = precedence(op).unwrap_or_default();
            let left = part(a, p + u8::from(p == 3));
            let right = part(b, p + 1);
            (format!("{left} {op} {right}"), p)
        }
        Expr::Let(..) => (print_block(e, indent), 0),
        Expr::If(c, a, b) => {
            let cond = part(c, 1);
            let yes = print_block(a, indent);
            let no = if matches!(b.as_ref(), Expr::If(..)) {
                part(b, 0)
            } else {
                print_block(b, indent)
            };
            (format!("if {cond} {yes} else {no}"), 0)
        }
    };
    if prec < min {
        format!("({text})")
    } else {
        text
    }
}

// These names have meaning only at the start of a chart mark. The final
// stage is parsed by the ordinary mark parser, including its labels and limits.
#[derive(Default)]
struct RowPipeline {
    filter: Option<Expr>,
    bindings: Vec<Binding>,
}

impl RowPipeline {
    fn parse(&mut self, input: ParseStream) -> Result<Ident> {
        let mut columns = BTreeSet::new();
        loop {
            input.parse::<Pipe>()?;
            let step = input.parse::<Ident>()?;
            if step != "mutate" && step != "filter" {
                return Ok(step);
            }
            let args;
            parenthesized!(args in input);
            if step == "filter" {
                if self.filter.is_some() || !self.bindings.is_empty() {
                    return Err(Error::new(
                        step.span(),
                        "filter must be the first stage and appear only once",
                    ));
                }
                self.filter = Some(Context::new(false).expression(&args, 1)?.value);
            } else {
                if self.bindings.len() >= MAX_DEPTH {
                    return Err(Error::new(step.span(), "too many mutate stages"));
                }
                let id = args.parse::<Ident>()?;
                let column = name(&id)?;
                if !columns.insert(column.clone()) {
                    return Err(Error::new(id.span(), "duplicate derived column"));
                }
                args.parse::<Token![=]>()?;
                let init = Context::new(false).expression(&args, 1)?;
                self.bindings.push((step.span(), column, init));
            }
            if !args.is_empty() {
                return Err(args.error("expected one expression per pipeline stage"));
            }
        }
    }
}

fn chart_body(input: ParseStream) -> Result<crate::Plot> {
    use crate::{Kind, Mark, Plot};
    let content;
    braced!(content in input);
    let mut title = None;
    let mut missing = None;
    let mut gpu = false;
    let mut summary = None;
    let mut axes = None;
    let mut units = None;
    let mut bins = None;
    let mut performance = None;
    let mut sampling = None;
    let mut facet = None;
    let mut uncertainty = None;
    let mut interaction = None;
    let mut links = None;
    let mut kind = None;
    let mut marks = Vec::new();
    let mut names = BTreeSet::new();
    while !content.is_empty() {
        let kw: Ident = content.parse()?;
        match kw.to_string().as_str() {
            "missing" if missing.is_none() => {
                let id: Ident = content.parse()?;
                missing = Some(match id.to_string().as_str() {
                    "reject" => crate::Missing::Reject,
                    "gap" => crate::Missing::Gap,
                    "drop" => crate::Missing::Drop,
                    _ => {
                        return Err(Error::new(
                            id.span(),
                            "choose missing reject, missing drop or missing gap",
                        ));
                    }
                });
            }
            "compute" if !gpu => {
                let id: Ident = content.parse()?;
                if id != "gpu" {
                    return Err(Error::new(id.span(), "expected compute gpu"));
                }
                gpu = true;
            }
            "data" if summary.is_none() => summary = Some(summary_body(&content)?),
            "interact" | "callout" | "animate" | "rule" | "region" => {
                interaction_clause(
                    &content,
                    &kw,
                    interaction.get_or_insert_with(Default::default),
                )?;
            }
            "title" if title.is_none() => title = Some(chart_string(&content)?),
            "axes" if axes.is_none() => axes = Some(axis_strings(&content)?),
            "units" if units.is_none() => units = Some(axis_strings(&content)?),
            "bins" if bins.is_none() => {
                let lit: LitInt = content.parse()?;
                let n = integer(&lit, false)?;
                if !(1..=200).contains(&n) {
                    return Err(Error::new(lit.span(), "bins must be in 1..=200"));
                }
                bins = Some(n as usize);
            }
            "link" if links.is_none() => {
                let body;
                braced!(body in content);
                let axis = || -> Result<crate::Axis> {
                    let a: Ident = body.parse()?;
                    crate::Axis::from_name(&a.to_string())
                        .map_err(|e| Error::new(a.span(), e.message))
                };
                let expect = |keyword: &str| -> Result<()> {
                    let k: Ident = body.parse()?;
                    if k != keyword {
                        return Err(Error::new(k.span(), format!("expected {keyword}")));
                    }
                    Ok(())
                };
                expect("projection")?;
                let x = axis()?;
                body.parse::<Token![,]>()?;
                let y = axis()?;
                body.parse::<Token![;]>()?;
                expect("histogram")?;
                let histogram = axis()?;
                body.parse::<Token![,]>()?;
                let n: LitInt = body.parse()?;
                let count = integer(&n, false)?;
                let bins = u32::try_from(count)
                    .map_err(|_| Error::new(n.span(), "invalid number of histogram bins"))?;
                body.parse::<Token![;]>()?;
                let (bin, selection, normalization) = if body.is_empty() {
                    (String::new(), String::new(), None)
                } else {
                    expect("using")?;
                    let bin: Ident = body.parse()?;
                    body.parse::<Token![,]>()?;
                    let selection: Ident = body.parse()?;
                    let normalization = if body.peek(Token![,]) {
                        body.parse::<Token![,]>()?;
                        Some(body.parse::<Ident>()?.to_string())
                    } else {
                        None
                    };
                    body.parse::<Token![;]>()?;
                    (bin.to_string(), selection.to_string(), normalization)
                };
                if !body.is_empty() {
                    return Err(body.error("expected end of link block"));
                }
                links = Some(crate::LinkedViews {
                    projection: [x, y],
                    histogram,
                    bins,
                    bin,
                    selection,
                    normalization,
                });
                content.parse::<Option<Token![;]>>()?;
                continue;
            }
            "facet" if facet.is_none() => {
                let method: Ident = content.parse()?;
                if method != "by" {
                    return Err(Error::new(method.span(), "expected facet by(column)"));
                }
                let args;
                parenthesized!(args in content);
                facet = Some(args.parse::<Ident>()?.to_string());
                if !args.is_empty() {
                    return Err(args.error("expected one facet column"));
                }
            }
            "uncertainty" if uncertainty.is_none() => {
                let args;
                parenthesized!(args in content);
                uncertainty = Some(uncertainty_bounds(&args)?);
            }
            "sample" if sampling.is_none() => {
                let method: Ident = content.parse()?;
                if method != "minmax" {
                    return Err(Error::new(method.span(), "expected sample minmax(budget)"));
                }
                let args;
                parenthesized!(args in content);
                let literal: LitInt = args.parse()?;
                let budget = integer(&literal, false)?;
                if !(1..=crate::webgpu::MAX_PAIRS as i64).contains(&budget) || !args.is_empty() {
                    return Err(Error::new(
                        literal.span(),
                        "sample minmax expects one budget from 1 through 50,000",
                    ));
                }
                sampling = Some(crate::Sampling {
                    budget: budget as usize,
                });
            }
            "performance" if performance.is_none() => {
                performance = Some(performance_body(&content)?);
                content.parse::<Option<Token![;]>>()?;
                continue;
            }
            _ => {
                let mut pipeline = RowPipeline::default();
                let kw = if kw == "rows" {
                    pipeline.parse(&content)?
                } else {
                    kw
                };
                let s = kw.to_string();
                let canonical = if s == "points" { "scatter" } else { &s };
                let k = serde_json::from_value::<Kind>(serde_json::Value::String(
                    canonical.to_string(),
                ))
                .map_err(|_| Error::new(kw.span(), "unknown chart mark or duplicate option"))?;
                if kind.is_some_and(|old| k != old) {
                    return Err(Error::new(kw.span(), "use one mark kind per chart"));
                }
                if marks.len() == 4 || (k.single() && !marks.is_empty()) {
                    return Err(Error::new(kw.span(), "too many series for this chart kind"));
                }
                kind = Some(k);
                let args;
                parenthesized!(args in content);
                let mut coordinates = Vec::new();
                for i in 0..k.dimensions() {
                    if i != 0 {
                        args.parse::<Token![,]>()?;
                    }
                    let coord = Context::new(false).expression(&args, 1)?;
                    coordinates.push(
                        coord
                            .with_bindings(pipeline.bindings.iter().cloned())?
                            .value,
                    );
                }
                if !args.is_empty() {
                    return Err(args.error(format!("{} needs {} coordinates", s, k.dimensions())));
                }
                let label = if content.peek(Token![as]) {
                    content.parse::<Token![as]>()?;
                    chart_string(&content)?
                } else {
                    format!("Series {}", marks.len() + 1)
                };
                if !names.insert(label.clone()) {
                    return Err(Error::new(kw.span(), "duplicate series name"));
                }
                let when = if content.peek(kw::when) {
                    if pipeline.filter.is_some() {
                        return Err(content.error("use either filter or when for one mark"));
                    }
                    content.parse::<kw::when>()?;
                    Some(Context::new(false).expression(&content, 1)?.value)
                } else {
                    pipeline.filter
                };
                marks.push(Mark {
                    name: label,
                    coordinates,
                    when,
                });
            }
        }
        content.parse::<Token![;]>()?;
    }
    let kind = kind.ok_or_else(|| content.error("a chart needs at least one mark"))?;
    if bins.is_some() && kind != Kind::Histogram {
        return Err(content.error("bins applies only to histogram"));
    }
    let missing = missing.ok_or_else(|| {
        content.error(
            "chart needs a missing-value policy. Add missing reject; missing gap; or missing drop;",
        )
    })?;
    Ok(Plot {
        kind,
        missing,
        gpu,
        summary,
        title: title.unwrap_or_default(),
        axes: axes.unwrap_or_default(),
        units,
        bins: bins.unwrap_or(12),
        sampling,
        facet,
        uncertainty,
        interaction,
        marks,
        performance,
        links,
    })
}

fn interaction_integer<T: std::str::FromStr>(input: ParseStream) -> Result<T>
where
    T::Err: std::fmt::Display,
{
    let literal: LitInt = input.parse()?;
    if !literal.suffix().is_empty() {
        return Err(Error::new(literal.span(), "expected an unsuffixed integer"));
    }
    literal.base10_parse()
}

fn guide_number(input: ParseStream) -> Result<crate::GuideNumber> {
    let negative = input.parse::<Option<Token![-]>>()?.is_some();
    if !negative {
        input.parse::<Option<Token![+]>>()?;
    }
    // syn also accepts a leading minus in LitFloat and LitInt. A guide is a
    // signed literal, so a second sign must be rejected before parsing it.
    if input.peek(Token![-]) || input.peek(Token![+]) {
        return Err(input.error("expected a guide coordinate with at most one sign"));
    }
    let (value, span) = if input.peek(LitFloat) {
        let literal: LitFloat = input.parse()?;
        if !matches!(literal.suffix(), "" | "f64") {
            return Err(Error::new(
                literal.span(),
                "expected a decimal f64 guide coordinate",
            ));
        }
        (literal.base10_parse::<f64>()?, literal.span())
    } else {
        let literal: LitInt = input.parse()?;
        let spelling = literal.to_string();
        if !matches!(literal.suffix(), "" | "f64")
            || ["0x", "0b", "0o"]
                .iter()
                .any(|&prefix| spelling.starts_with(prefix))
        {
            return Err(Error::new(
                literal.span(),
                "expected a decimal f64 guide coordinate",
            ));
        }
        (literal.base10_parse::<f64>()?, literal.span())
    };
    crate::GuideNumber::new(if negative { -value } else { value })
        .map_err(|error| Error::new(span, error.message))
}

fn interaction_clause(
    input: ParseStream,
    keyword: &Ident,
    interaction: &mut crate::Interaction,
) -> Result<()> {
    use crate::{Callout, CalloutAnchor, Easing, GuideBrush, SelectionAnimation, Timeline};
    match keyword.to_string().as_str() {
        "interact" => {
            let kind: Ident = input.parse()?;
            match kind.to_string().as_str() {
                "select" => {
                    if interaction.select {
                        return Err(Error::new(kind.span(), "duplicate interaction declaration"));
                    }
                    interaction.select = true;
                    if !input.peek(Token![;]) {
                        let by: Ident = input.parse()?;
                        if by != "by" {
                            return Err(Error::new(by.span(), "expected by before selection key"));
                        }
                        interaction.key = Some(name(&input.parse::<Ident>()?)?);
                    }
                }
                "brush" => {
                    if interaction.brush.is_some() {
                        return Err(Error::new(kind.span(), "duplicate brush interaction"));
                    }
                    let label = unsuffixed_string(input)?;
                    let step: Ident = input.parse()?;
                    if step != "step" {
                        return Err(Error::new(
                            step.span(),
                            "expected step before the brush increment",
                        ));
                    }
                    interaction.brush = Some(GuideBrush {
                        label,
                        step: guide_number(input)?,
                    });
                }
                _ => {
                    return Err(Error::new(
                        kind.span(),
                        "expected interact select or interact brush",
                    ));
                }
            }
        }
        "callout" => {
            let label = unsuffixed_string(input)?;
            let at: Ident = input.parse()?;
            if at != "at" {
                return Err(Error::new(at.span(), "expected at before callout anchor"));
            }
            let anchor: Ident = input.parse()?;
            let anchor = match anchor.to_string().as_str() {
                "mark" => {
                    let args;
                    parenthesized!(args in input);
                    let series = interaction_integer(&args)?;
                    args.parse::<Token![,]>()?;
                    let index = interaction_integer(&args)?;
                    if !args.is_empty() {
                        return Err(args.error("mark expects a series and slot"));
                    }
                    CalloutAnchor::Mark { series, index }
                }
                "selection" => CalloutAnchor::Selection,
                _ => {
                    return Err(Error::new(
                        anchor.span(),
                        "expected mark(series, index) or selection",
                    ));
                }
            };
            interaction.callouts.push(Callout { label, anchor });
        }
        "rule" | "region" => {
            use crate::{Guide, GuideAxis};
            let label = unsuffixed_string(input)?;
            let at: Ident = input.parse()?;
            if at != "at" {
                return Err(Error::new(at.span(), "expected at before guide axis"));
            }
            let axis: Ident = input.parse()?;
            let axis = match axis.to_string().as_str() {
                "x" => GuideAxis::X,
                "y" => GuideAxis::Y,
                _ => return Err(Error::new(axis.span(), "expected guide axis x or y")),
            };
            let bounds;
            parenthesized!(bounds in input);
            let start = guide_number(&bounds)?;
            let end = if keyword == "region" {
                bounds.parse::<Token![,]>()?;
                Some(guide_number(&bounds)?)
            } else {
                None
            };
            if !bounds.is_empty() {
                return Err(bounds.error("unexpected input after guide coordinates"));
            }
            interaction.guides.push(Guide {
                label,
                axis,
                start,
                end,
            });
        }
        "animate" => {
            let target: Ident = input.parse()?;
            if target == "timeline" {
                if interaction.timeline.is_some() {
                    return Err(Error::new(target.span(), "duplicate timeline animation"));
                }
                let by: Ident = input.parse()?;
                if by != "by" {
                    return Err(Error::new(by.span(), "expected by before timeline column"));
                }
                let column = name(&input.parse::<Ident>()?)?;
                let every: Ident = input.parse()?;
                if every != "every" {
                    return Err(Error::new(
                        every.span(),
                        "expected every before timeline period",
                    ));
                }
                let period_ms = interaction_integer(input)?;
                let unit: Ident = input.parse()?;
                if unit != "ms" {
                    return Err(Error::new(unit.span(), "timeline period must use ms"));
                }
                interaction.timeline = Some(Timeline { column, period_ms });
                return Ok(());
            }
            let animation = match target.to_string().as_str() {
                "selection" => &mut interaction.animation,
                "update" => &mut interaction.update,
                _ => {
                    return Err(Error::new(
                        target.span(),
                        "expected animate selection, update or timeline",
                    ));
                }
            };
            if animation.is_some() {
                return Err(Error::new(
                    target.span(),
                    format!("duplicate {target} animation"),
                ));
            }
            let duration_ms = interaction_integer(input)?;
            let unit: Ident = input.parse()?;
            if unit != "ms" {
                return Err(Error::new(unit.span(), "animation duration must use ms"));
            }
            let easing: Ident = input.parse()?;
            let easing = match easing.to_string().as_str() {
                "linear" => Easing::Linear,
                "smoothstep" => Easing::Smoothstep,
                _ => {
                    return Err(Error::new(
                        easing.span(),
                        "choose linear or smoothstep easing",
                    ));
                }
            };
            *animation = Some(SelectionAnimation {
                duration_ms,
                easing,
            });
        }
        _ => {
            return Err(Error::new(
                keyword.span(),
                "expected interact, callout, animate, rule or region",
            ));
        }
    }
    Ok(())
}

pub(crate) fn parse_interaction(text: &str) -> VizResult<Option<crate::Interaction>> {
    let parse = |input: ParseStream| {
        let mut interaction = None;
        while !input.is_empty() {
            let keyword: Ident = input.parse()?;
            interaction_clause(
                input,
                &keyword,
                interaction.get_or_insert_with(Default::default),
            )?;
            input.parse::<Token![;]>()?;
        }
        Ok(interaction)
    };
    parse
        .parse_str(text)
        .map_err(|error| Diagnostic::new("E_PARSE", error.to_string()))
}

pub(crate) fn render_interaction(interaction: &crate::Interaction) -> String {
    use crate::CalloutAnchor;
    let mut source = String::new();
    if interaction.select {
        source.push_str("interact select");
        if let Some(key) = &interaction.key {
            source.push_str(" by ");
            source.push_str(key);
        }
        source.push_str(";\n");
    }
    if let Some(brush) = &interaction.brush {
        let step = render_expr(&Expr::Float(brush.step.get().to_bits()));
        source.push_str(&format!("interact brush {:?} step {step};\n", brush.label));
    }
    for callout in &interaction.callouts {
        let anchor = match callout.anchor {
            CalloutAnchor::Mark { series, index } => format!("mark({series}, {index})"),
            CalloutAnchor::Selection => "selection".into(),
        };
        source.push_str(&format!("callout {:?} at {anchor};\n", callout.label));
    }
    for (target, animation) in [
        ("selection", interaction.animation),
        ("update", interaction.update),
    ] {
        if let Some(animation) = animation {
            source.push_str(&format!(
                "animate {target} {} ms {};\n",
                animation.duration_ms,
                animation.easing.name(),
            ));
        }
    }
    if let Some(timeline) = &interaction.timeline {
        source.push_str(&format!(
            "animate timeline by {} every {} ms;\n",
            timeline.column, timeline.period_ms,
        ));
    }
    for guide in &interaction.guides {
        let start = render_expr(&Expr::Float(guide.start.get().to_bits()));
        if let Some(end) = guide.end {
            let end = render_expr(&Expr::Float(end.get().to_bits()));
            source.push_str(&format!(
                "region {:?} at {}({}, {});\n",
                guide.label,
                guide.axis.name(),
                start,
                end,
            ));
        } else {
            source.push_str(&format!(
                "rule {:?} at {}({});\n",
                guide.label,
                guide.axis.name(),
                start,
            ));
        }
    }
    source
}

pub(crate) fn parse_uncertainty_bounds(text: &str) -> VizResult<Option<[Expr; 2]>> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    uncertainty_bounds
        .parse_str(text)
        .map(Some)
        .map_err(|error| Diagnostic::new("E_PARSE", error.to_string()))
}

fn uncertainty_bounds(args: ParseStream) -> Result<[Expr; 2]> {
    let lower = Context::new(false).expression(args, 1)?.value;
    args.parse::<Token![,]>()?;
    let upper = Context::new(false).expression(args, 1)?.value;
    if !args.is_empty() {
        return Err(args.error("expected lower and upper uncertainty expressions"));
    }
    Ok([lower, upper])
}

fn axis_strings(content: ParseStream) -> Result<[String; 3]> {
    let mut values = std::array::from_fn(|_| String::new());
    for (index, value) in values.iter_mut().enumerate() {
        if index > 0 {
            if !content.peek(Token![,]) {
                break;
            }
            content.parse::<Token![,]>()?;
        }
        *value = chart_string(content)?;
    }
    Ok(values)
}

pub(crate) fn parse_axis_units(text: &str) -> VizResult<Option<[String; 3]>> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    let parser = |input: ParseStream| axis_strings(input);
    parser
        .parse_str(text)
        .map(Some)
        .map_err(|e| Diagnostic::new("E_UNITS", e.to_string()))
}

pub(crate) fn axis_units_text(units: &[String; 3]) -> String {
    units
        .iter()
        .filter(|unit| !unit.is_empty())
        .map(|unit| format!("{unit:?}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn performance_body(input: ParseStream) -> Result<crate::Performance> {
    use crate::Performance;
    let content;
    braced!(content in input);
    let mut result = Performance::default();
    let mut seen = BTreeSet::new();
    while !content.is_empty() {
        let key: Ident = content.parse()?;
        let field = key.to_string();
        if !seen.insert(field.clone()) {
            return Err(Error::new(key.span(), "duplicate performance clause"));
        }
        match field.as_str() {
            "resident" => {
                let value: Ident = content.parse()?;
                if value != "gpu" {
                    return Err(Error::new(value.span(), "expected resident gpu"));
                }
                result.resident = true;
            }
            "complexity" => {
                let value: Ident = content.parse()?;
                if value != "linear" {
                    return Err(Error::new(value.span(), "expected complexity linear"));
                }
                result.linear = true;
            }
            "max_readback" | "max_upload" | "max_storage" => {
                let lit: LitInt = content.parse()?;
                let value = performance_bytes(&content, &lit)?;
                match field.as_str() {
                    "max_readback" => result.max_readback = Some(value),
                    "max_upload" => result.max_upload = Some(value),
                    _ => result.max_storage = Some(value),
                }
            }
            "max_allocations" => {
                let lit: LitInt = content.parse()?;
                if !lit.suffix().is_empty() {
                    return Err(Error::new(lit.span(), "expected an allocation count"));
                }
                result.max_allocations = Some(lit.base10_parse::<usize>()?);
            }
            _ => return Err(Error::new(key.span(), "unknown performance clause")),
        }
        content.parse::<Token![;]>()?;
    }
    if seen.is_empty() {
        return Err(Error::new(
            content.span(),
            "performance block cannot be empty",
        ));
    }
    Ok(result)
}

fn performance_bytes(input: ParseStream, lit: &LitInt) -> Result<usize> {
    if !lit.suffix().is_empty() {
        return Err(Error::new(lit.span(), "byte limits need the .bytes unit"));
    }
    input.parse::<Token![.]>()?;
    let unit: Ident = input.parse()?;
    if unit != "bytes" {
        return Err(Error::new(unit.span(), "byte limits need the .bytes unit"));
    }
    lit.base10_parse::<usize>()
}

fn unsuffixed_string(input: ParseStream) -> Result<String> {
    let s: LitStr = input.parse()?;
    if !s.suffix().is_empty() {
        return Err(Error::new(s.span(), "unexpected string suffix"));
    }
    Ok(s.value())
}

fn chart_string(input: ParseStream) -> Result<String> {
    let s: LitStr = input.parse()?;
    let v = s.value();
    if !s.suffix().is_empty()
        || v.trim().is_empty()
        || v.len() > 256
        || v.chars().any(char::is_control)
    {
        return Err(Error::new(
            s.span(),
            "expected a nonempty single-line label of up to 256 bytes",
        ));
    }
    Ok(v)
}

fn render_chart(mut out: String, plot: &crate::Plot) -> String {
    out.push_str(" {\n");
    let policy = match plot.missing {
        crate::Missing::Reject => "reject",
        crate::Missing::Gap => "gap",
        crate::Missing::Drop => "drop",
    };
    out.push_str(&format!("    missing {policy};\n"));
    if plot.gpu {
        out.push_str("    compute gpu;\n");
    }
    if let Some(summary) = &plot.summary {
        out.push_str("    data rows");
        if let Some(key) = &summary.group {
            out.push_str(&format!(" |> group_by({key})"));
        }
        let aggs = summary
            .aggregates
            .iter()
            .map(|a| {
                if let crate::Statistic::Quantile(bits) = a.kind {
                    return format!(
                        "{} = quantile({}, {:?})",
                        a.alias,
                        a.column.as_deref().unwrap_or(""),
                        f64::from_bits(bits)
                    );
                }
                let kind = serde_json::to_value(a.kind).unwrap();
                format!(
                    "{} = {}({})",
                    a.alias,
                    kind.as_str().unwrap(),
                    a.column.as_deref().unwrap_or("")
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!(" |> summarize({aggs})"));
        if let Some(sort) = &summary.sort {
            out.push_str(&format!(" |> arrange({sort})"));
        }
        out.push_str(";\n");
    }
    if !plot.title.is_empty() {
        out.push_str(&format!("    title {:?};\n", plot.title));
    }
    if !plot.axes[0].is_empty() {
        out.push_str("    axes ");
        out.push_str(
            &plot
                .axes
                .iter()
                .filter(|s| !s.is_empty())
                .map(|s| format!("{s:?}"))
                .collect::<Vec<_>>()
                .join(", "),
        );
        out.push_str(";\n");
    }
    if let Some(units) = &plot.units {
        out.push_str("    units ");
        out.push_str(&axis_units_text(units));
        out.push_str(";\n");
    }
    if plot.bins != 12 {
        out.push_str(&format!("    bins {};\n", plot.bins));
    }
    if let Some(l) = &plot.links {
        out.push_str(&format!(
            "    link {{\n        projection {}, {};\n        histogram {}, {};\n{}    }}\n",
            l.projection[0].name(),
            l.projection[1].name(),
            l.histogram.name(),
            l.bins,
            if l.bin.is_empty() {
                String::new()
            } else {
                let normalization = l
                    .normalization
                    .as_ref()
                    .map(|name| format!(", {name}"))
                    .unwrap_or_default();
                format!(
                    "        using {}, {}{};\n",
                    l.bin, l.selection, normalization
                )
            }
        ));
    }
    if let Some(interaction) = &plot.interaction {
        for clause in render_interaction(interaction).lines() {
            out.push_str("    ");
            out.push_str(clause);
            out.push('\n');
        }
    }
    if let Some(key) = &plot.facet {
        out.push_str(&format!("    facet by({key});\n"));
    }
    if let Some([lower, upper]) = &plot.uncertainty {
        out.push_str(&format!(
            "    uncertainty({}, {});\n",
            render_expr(lower),
            render_expr(upper)
        ));
    }
    if let Some(sampling) = plot.sampling {
        out.push_str(&format!("    sample minmax({});\n", sampling.budget));
    }
    if let Some(p) = &plot.performance {
        out.push_str("    performance {\n");
        if p.resident {
            out.push_str("        resident gpu;\n");
        }
        if let Some(n) = p.max_readback {
            out.push_str(&format!("        max_readback {n}.bytes;\n"));
        }
        if let Some(n) = p.max_upload {
            out.push_str(&format!("        max_upload {n}.bytes;\n"));
        }
        if let Some(n) = p.max_allocations {
            out.push_str(&format!("        max_allocations {n};\n"));
        }
        if let Some(n) = p.max_storage {
            out.push_str(&format!("        max_storage {n}.bytes;\n"));
        }
        if p.linear {
            out.push_str("        complexity linear;\n");
        }
        out.push_str("    }\n");
    }
    for m in &plot.marks {
        let coordinates = m
            .coordinates
            .iter()
            .map(|x| print_expr(x, 1, 1))
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!(
            "    {}({coordinates}) as {:?}",
            plot.kind.name(),
            m.name
        ));
        if let Some(when) = &m.when {
            out.push_str(&format!(" when {}", print_expr(when, 1, 1)));
        }
        out.push_str(";\n");
    }
    out.push_str("}\n");
    out
}

fn parse_probability(input: ParseStream) -> Result<f64> {
    let negative = input.peek(Token![-]);
    if negative {
        input.parse::<Token![-]>()?;
    }
    let value = match input.parse::<syn::Lit>()? {
        syn::Lit::Int(lit) => integer(&lit, false)? as f64,
        syn::Lit::Float(lit) if lit.suffix().is_empty() => lit.base10_parse::<f64>()?,
        lit => {
            return Err(Error::new(
                lit.span(),
                "expected a constant numeric probability",
            ));
        }
    };
    Ok(if negative { -value } else { value })
}

fn summary_body(input: ParseStream) -> Result<crate::Summary> {
    use crate::{Aggregate, Statistic, Summary};
    let rows = input.parse::<Ident>()?;
    if rows != "rows" {
        return Err(Error::new(
            rows.span(),
            "expected data rows |> summarize(...)",
        ));
    }
    input.parse::<Pipe>()?;
    let mut stage = input.parse::<Ident>()?;
    let group = if stage == "group_by" {
        let args;
        parenthesized!(args in input);
        let key = name(&args.parse()?)?;
        if !args.is_empty() {
            return Err(args.error("expected one grouping column"));
        }
        input.parse::<Pipe>()?;
        stage = input.parse()?;
        Some(key)
    } else {
        None
    };
    if stage != "summarize" {
        return Err(Error::new(stage.span(), "expected summarize"));
    }
    let args;
    parenthesized!(args in input);
    let mut aggregates = Vec::new();
    while !args.is_empty() {
        let alias = name(&args.parse()?)?;
        args.parse::<Token![=]>()?;
        let op = args.parse::<Ident>()?;
        let col;
        parenthesized!(col in args);
        let (kind, column) = if op == "quantile" {
            let column = name(&col.parse()?)?;
            col.parse::<Token![,]>()?;
            let probability = parse_probability(&col)?;
            (
                Statistic::quantile(probability).map_err(|e| Error::new(op.span(), e.message))?,
                Some(column),
            )
        } else {
            let kind: Statistic = serde_json::from_value(serde_json::Value::String(op.to_string()))
                .map_err(|_| {
                    Error::new(
                        op.span(),
                        "expected count, sum, mean, min, max, median, q1, q3, quantile, sd or se",
                    )
                })?;
            let column = if kind == Statistic::Count {
                None
            } else {
                Some(name(&col.parse()?)?)
            };
            (kind, column)
        };
        if !col.is_empty() {
            return Err(
                col.error("expected count(), summary(column), or quantile(column, probability)")
            );
        }
        aggregates.push(Aggregate {
            alias,
            kind,
            column,
        });
        if !args.is_empty() {
            args.parse::<Token![,]>()?;
        }
    }
    if aggregates.is_empty() || aggregates.len() > 16 {
        return Err(args.error("expected 1–16 named summary fields"));
    }
    let sort = if input.peek(Pipe) {
        input.parse::<Pipe>()?;
        let verb: Ident = input.parse()?;
        if verb != "arrange" {
            return Err(Error::new(verb.span(), "expected arrange(column)"));
        }
        let col;
        parenthesized!(col in input);
        let key = name(&col.parse()?)?;
        if !col.is_empty() {
            return Err(col.error("expected one sort column"));
        }
        Some(key)
    } else {
        None
    };
    Ok(Summary {
        group,
        aggregates,
        sort,
    })
}

/// Canonical expression for semantic inspection and channel edits.
pub fn render_expr(e: &Expr) -> String {
    if matches!(e, Expr::Let(..)) {
        print_block(e, 0)
    } else {
        print_expr(e, 1, 0)
    }
}

/// Account for the source budget by definition. A viz-lang definition ends
/// at its own delimiter, so token and byte counts add across projections
/// with just the newline separator inserted by render().
pub fn projection_cost(d: &Def) -> VizResult<(usize, usize)> {
    let source = render_def(d);
    let mut count = 0;
    let tokens = source
        .parse::<TokenStream>()
        .map_err(|e| diagnostic(e.span(), e.to_string()))?;
    preflight(tokens, 0, &mut count).map_err(|e| diagnostic(e.span(), e.to_string()))?;
    if parse(&source)?.get(&d.name) != Some(d) {
        return Err(
            Diagnostic::new("E_STORE", "source projection changed the program").at(&d.name),
        );
    }
    Ok((source.len(), count))
}
pub fn check_projection_cost(bytes: usize, tokens: usize) -> VizResult<()> {
    if bytes > MAX_BYTES {
        return Err(Diagnostic::new("E_PARSE", "source exceeds 1 MiB"));
    }
    if tokens > 100_000 {
        return Err(Diagnostic::new("E_PARSE", "source exceeds 100,000 tokens"));
    }
    Ok(())
}
