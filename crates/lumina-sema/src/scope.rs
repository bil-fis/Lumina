use std::collections::HashMap;

use crate::ty::SemTy;

#[derive(Debug, Clone, Default)]
struct Scope {
    vars: HashMap<String, SemTy>,
}

/// Lexical scopes plus the current function context.
#[derive(Debug, Clone)]
pub struct ScopeStack {
    scopes: Vec<Scope>,
    /// Return type of the enclosing function.
    pub fn_ret: SemTy,
    /// Type of `this`, or `None` in static contexts.
    pub this_ty: Option<SemTy>,
    /// Whether the current body is a static constructor.
    pub in_static_ctor: bool,
}

impl ScopeStack {
    /// Creates a scope stack for a function returning `fn_ret`.
    pub fn new(fn_ret: SemTy, this_ty: Option<SemTy>) -> Self {
        Self {
            scopes: vec![Scope::default()],
            fn_ret,
            this_ty,
            in_static_ctor: false,
        }
    }

    /// Pushes a new lexical scope.
    pub fn push(&mut self) {
        self.scopes.push(Scope::default());
    }

    /// Pops the innermost scope, keeping at least one scope alive.
    pub fn pop(&mut self) {
        if self.scopes.len() > 1 {
            self.scopes.pop();
        }
    }

    /// Inserts `name` in the innermost scope and returns its previous value.
    pub fn insert(&mut self, name: impl Into<String>, ty: SemTy) -> Option<SemTy> {
        let scope = self.scopes.last_mut()?;
        scope.vars.insert(name.into(), ty)
    }

    /// Looks up `name` from innermost to outermost scope.
    pub fn lookup(&self, name: &str) -> Option<&SemTy> {
        self.scopes
            .iter()
            .rev()
            .find_map(|scope| scope.vars.get(name))
    }

    /// Looks up `name` only in the innermost scope.
    pub fn lookup_current(&self, name: &str) -> Option<&SemTy> {
        self.scopes.last().and_then(|scope| scope.vars.get(name))
    }
}
