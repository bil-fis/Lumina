use lumina_ast::{BlockStmt, Expr, Stmt};

/// Returns whether every exit path of `block` ends in `return` or `throw`.
pub fn block_terminates(block: &BlockStmt) -> bool {
    block.stmts.iter().any(stmt_terminates)
}

/// Returns whether `stmt` necessarily terminates the enclosing function.
pub fn stmt_terminates(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Return(_) | Stmt::Throw(_) => true,
        Stmt::Block(block) => block_terminates(block),
        Stmt::If(value) => {
            block_terminates(&value.then_branch)
                && value
                    .else_branch
                    .as_ref()
                    .is_some_and(|branch| match branch {
                        lumina_ast::ElseBranch::Else(block) => block_terminates(block),
                        lumina_ast::ElseBranch::ElseIf(inner) => {
                            stmt_terminates(&Stmt::If((**inner).clone()))
                        }
                    })
        }
        Stmt::While(value) => is_const_true(&value.cond) && !contains_break(&value.body),
        Stmt::For(value) => {
            value.cond.as_ref().is_none_or(is_const_true) && !contains_break(&value.body)
        }
        Stmt::Switch(value) => {
            value.default.is_some()
                && value
                    .cases
                    .iter()
                    .all(|case| case.body.iter().any(stmt_terminates))
                && value
                    .default
                    .as_ref()
                    .is_some_and(|body| body.iter().any(stmt_terminates))
        }
        Stmt::Try(value) => {
            block_terminates(&value.body)
                && value
                    .catches
                    .iter()
                    .all(|catch| block_terminates(&catch.body))
        }
        _ => false,
    }
}

fn contains_break(block: &BlockStmt) -> bool {
    block.stmts.iter().any(stmt_contains_break)
}

fn stmt_contains_break(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Break(_) => true,
        Stmt::Block(block) => contains_break(block),
        Stmt::If(value) => {
            contains_break(&value.then_branch)
                || value
                    .else_branch
                    .as_ref()
                    .is_some_and(|branch| match branch {
                        lumina_ast::ElseBranch::Else(block) => contains_break(block),
                        lumina_ast::ElseBranch::ElseIf(inner) => {
                            contains_break(&inner.then_branch)
                                || inner
                                    .else_branch
                                    .as_ref()
                                    .is_some_and(|branch| match branch {
                                        lumina_ast::ElseBranch::Else(block) => {
                                            contains_break(block)
                                        }
                                        lumina_ast::ElseBranch::ElseIf(_) => false,
                                    })
                        }
                    })
        }
        Stmt::While(value) => contains_break(&value.body),
        Stmt::For(value) => contains_break(&value.body),
        Stmt::ForIn(value) => contains_break(&value.body),
        Stmt::Switch(value) => {
            value
                .cases
                .iter()
                .any(|case| case.body.iter().any(stmt_contains_break))
                || value
                    .default
                    .as_ref()
                    .is_some_and(|body| body.iter().any(stmt_contains_break))
        }
        Stmt::Try(value) => {
            contains_break(&value.body)
                || value
                    .catches
                    .iter()
                    .any(|catch| contains_break(&catch.body))
                || value.finally.as_ref().is_some_and(contains_break)
        }
        _ => false,
    }
}

fn is_const_true(expr: &Expr) -> bool {
    match expr {
        Expr::Bool(value) => value.value,
        Expr::Paren(value) => is_const_true(&value.inner),
        _ => false,
    }
}
