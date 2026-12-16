#![forbid(unsafe_code)]
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub definition: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<(usize, usize)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<Box<str>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<Box<serde_json::Value>>,
}
impl Diagnostic {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            definition: None,
            location: None,
            hint: None,
            details: None,
        }
    }
    pub fn at(mut self, name: &str) -> Self {
        self.definition = Some(name.into());
        self
    }
    pub fn hint(mut self, s: impl Into<String>) -> Self {
        self.hint = Some(s.into().into_boxed_str());
        self
    }
    pub fn details(mut self, value: serde_json::Value) -> Self {
        self.details = Some(Box::new(value));
        self
    }
}
impl std::fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.code)?;
        if let Some(n) = &self.definition {
            write!(f, " in {n}")?;
        }
        if let Some((l, c)) = self.location {
            write!(f, " at {l}:{c}")?;
        }
        write!(f, ": {}", self.message)?;
        if let Some(h) = &self.hint {
            write!(f, " ({h})")?;
        }
        Ok(())
    }
}
impl std::error::Error for Diagnostic {}
pub type VizResult<T> = Result<T, Diagnostic>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum Type {
    Chart(usize),
    I64,
    F64,
    Bool,
    String,
    Result(Box<Type>, Box<Type>),
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Param {
    pub name: String,
    pub ty: Type,
    pub range: Option<(i64, i64)>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum Expr {
    Int(i64),
    Float(u64),
    Bool(bool),
    Str(String),
    Var(String),
    Call(String, Vec<Expr>),
    Binary(String, Box<Expr>, Box<Expr>),
    Unary(String, Box<Expr>),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
    Let(String, Box<Expr>, Box<Expr>),
    Try(Box<Expr>),
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
// `Plot` is intentionally stored inline to preserve the public enum shape and
// serialized representation of `Body`.
#[allow(clippy::large_enum_variant)]
pub enum Body {
    Chart(Plot),
    Kernel(Expr),
    Fn(Expr),
    Spec(Expr),
    Rust(String),
    Law(Expr),
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Def {
    pub name: String,
    pub public: bool,
    pub params: Vec<Param>,
    pub ret: Type,
    pub needs: BTreeSet<String>,
    pub requires: Vec<Expr>,
    pub ensures: Vec<Expr>,
    pub body: Body,
}
pub type Program = BTreeMap<String, Def>;

mod chart;
pub use chart::*;
mod check;
mod eval;
mod graph;
mod numeric;
pub use numeric::OrderedPair;
mod numeric_ir;
pub use numeric_ir::*;
mod resident_expression;
mod rust;
mod syntax;
pub use eval::*;
pub use graph::*;
pub use rust::*;
pub use syntax::*;

/// Fixed names have no edges in the program graph. Their semantics travel
/// with the checker fingerprint, while their names remain in canonical ASTs.
pub(crate) fn builtin(name: &str) -> Option<&'static [Type]> {
    match name {
        "sqrt" | "floor" | "ceil" | "fabs" => Some(&[Type::F64]),
        "fmin" | "fmax" => Some(&[Type::F64, Type::F64]),
        "to_float" => Some(&[Type::I64]),
        _ => None,
    }
}

mod kernel;
pub mod prove;
pub use kernel::*;

mod flow;
pub use flow::*;
mod gpu;
pub use gpu::*;
mod data;
pub use data::*;

mod wasm;
pub use wasm::*;

mod reduce;
pub mod stdlib;
pub mod webgpu;
pub use reduce::*;

mod visual_graph;
pub use visual_graph::*;
mod links;
pub use links::*;
mod mesh;
pub use mesh::*;

mod plan;
pub use plan::*;

pub mod editor;

pub mod volume;
pub use volume::*;
