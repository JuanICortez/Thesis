//! Stage 1: C source → CAst.
//!
//! Translation only — no semantic rewriting happens here. Rewriting is
//! [`crate::normalize`]'s job, and keeping the two apart is the point of the
//! split: this module changes when the C *grammar* coverage changes, that one
//! when a *rewrite* changes.
//!
//! Contract: total, never panics, never silently drops. Anything not modelled
//! becomes an `Unsupported` node rather than nothing. An `Unsupported` label
//! is the treecparser node name (`For`, `Goto`, ...), or the tree-sitter kind
//! it carries for a construct it could not lift.

use treecparser::ast::{Kind, Node};
use treecparser::ops::{AssignOp as CAssignOp, BinOp as CBinOp, UnOp};
use treecparser::{parse, Mode};

use crate::cast::{
    AssignOp, BinOp, Compound, ExprKind, Expression, Function, Identifier, IncDecOp, Item,
    ItemKind, Statement, StmtKind, TranslationUnit,
};
use crate::span::Span;

struct ASTBuilder;

pub fn build_translation_unit(source: &str) -> TranslationUnit {
    ASTBuilder.build_translation_unit(source)
}

fn span_of(node: &Node) -> Span {
    Span::new(node.span.start, node.span.end)
}

/// Maps a treecparser compound-assignment operator onto the CAst's.
///
/// `None` means the operator has no [`BinOp`] to desugar into, which is
/// exactly the set that stays `Unsupported`: `%=`, `&=`, `|=`, `^=`, `<<=`,
/// `>>=`. Plain `=` is not a compound assignment and is handled by the caller.
fn compound_assign_op(op: CAssignOp) -> Option<AssignOp> {
    match op {
        CAssignOp::Add => Some(AssignOp::Add),
        CAssignOp::Sub => Some(AssignOp::Sub),
        CAssignOp::Mul => Some(AssignOp::Mul),
        CAssignOp::Div => Some(AssignOp::Div),
        _ => None,
    }
}

/// Maps a prefix or postfix `++`/`--` onto [`IncDecOp`]; the caller has
/// already matched on those four operators.
fn inc_dec_op(op: UnOp) -> IncDecOp {
    if matches!(op, UnOp::PreInc | UnOp::PostInc) {
        IncDecOp::Inc
    } else {
        IncDecOp::Dec
    }
}

/// `None` for `%`, the bitwise operators, and `&&`/`||` — see [`BinOp`] for
/// why the last two are a decision rather than a gap.
fn binary_op(op: CBinOp) -> Option<BinOp> {
    match op {
        CBinOp::Add => Some(BinOp::Add),
        CBinOp::Sub => Some(BinOp::Sub),
        CBinOp::Mul => Some(BinOp::Mul),
        CBinOp::Div => Some(BinOp::Div),
        CBinOp::Lt => Some(BinOp::Lt),
        CBinOp::Gt => Some(BinOp::Gt),
        CBinOp::Le => Some(BinOp::Le),
        CBinOp::Ge => Some(BinOp::Ge),
        CBinOp::Eq => Some(BinOp::Eq),
        CBinOp::Ne => Some(BinOp::Ne),
        _ => None,
    }
}

/// Whether `ty`, the type of a treecparser constant, names an integer type
/// (`int`, `unsigned long int`, ...) rather than a float, char or string.
fn is_integer_type(ty: &str) -> bool {
    ty.ends_with("int")
}

/// The label an `Unsupported` node reports for `node`.
fn label(node: &Node) -> String {
    match &node.kind {
        Kind::Unsupported { ts_kind } => ts_kind.clone(),
        kind => kind.name().to_string(),
    }
}

/// Whether `kind` is an expression, which sits in statement position as an
/// expression statement.
fn is_expression(kind: &Kind) -> bool {
    matches!(
        kind,
        Kind::ArrayRef { .. }
            | Kind::BinaryOp { .. }
            | Kind::Cast { .. }
            | Kind::CompoundLiteral { .. }
            | Kind::Constant { .. }
            | Kind::ExprList { .. }
            | Kind::FuncCall { .. }
            | Kind::Id { .. }
            | Kind::StructRef { .. }
            | Kind::TernaryOp { .. }
            | Kind::UnaryOp { .. }
    )
}

impl ASTBuilder {
    /// Parses an integer literal, honouring the C radix prefixes and the
    /// `u`/`l` suffixes. Returns `None` for anything that is not an integer
    /// this can represent exactly — floats, character constants, overflow —
    /// so the caller can mark it unsupported instead of silently reading it
    /// as `0`.
    ///
    /// The sign is applied before parsing so `-9223372036854775808` fits.
    fn parse_integer(&self, text: &str, negative: bool) -> Option<i64> {
        let text = text.trim_end_matches(['u', 'U', 'l', 'L']);

        let (digits, radix) = match text.get(..2) {
            Some("0x") | Some("0X") => (&text[2..], 16),
            Some("0b") | Some("0B") => (&text[2..], 2),
            _ if text.len() > 1 && text.starts_with('0') && !text.contains(['.', 'e', 'E']) => {
                (&text[1..], 8)
            }
            _ => (text, 10),
        };

        let signed = if negative {
            format!("-{digits}")
        } else {
            digits.to_string()
        };
        i64::from_str_radix(&signed, radix).ok()
    }

    // ======================
    // Builders
    // ======================

    /// Every top-level item treecparser produced, in source order: the lifted
    /// nodes plus the ones it reports as skipped (preprocessor lines, ...).
    pub fn build_translation_unit(&self, source: &str) -> TranslationUnit {
        // `Recover` never fails and always returns a `FileAST`; the fallback
        // keeps the contract total anyway.
        let parsed = match parse(source, Mode::Recover) {
            Ok(parsed) if matches!(parsed.ast.kind, Kind::FileAst { .. }) => parsed,
            _ => return self.unparsed_unit(source),
        };
        let Kind::FileAst { ext } = &parsed.ast.kind else {
            return self.unparsed_unit(source);
        };

        let mut items: Vec<Item> = ext
            .iter()
            .map(|node| Item::new(self.build_item(node), span_of(node)))
            .chain(parsed.skipped.iter().map(|skipped| {
                Item::new(
                    ItemKind::Unsupported {
                        kind: skipped.ts_kind.to_string(),
                    },
                    Span::new(skipped.span.start, skipped.span.end),
                )
            }))
            .collect();
        items.sort_by_key(|item| item.span.start);

        TranslationUnit {
            items,
            span: span_of(&parsed.ast),
        }
    }

    /// The whole source as a single unsupported item.
    fn unparsed_unit(&self, source: &str) -> TranslationUnit {
        let span = Span::new(0, source.len());
        TranslationUnit {
            items: vec![Item::new(
                ItemKind::Unsupported {
                    kind: "FileAST".to_string(),
                },
                span,
            )],
            span,
        }
    }

    /// A `FuncDef` this cannot name — an unnamed parameter, a declarator
    /// treecparser could not lift — becomes `Unsupported` like any other
    /// top-level construct. Dropping it would understate coverage silently,
    /// which is the failure mode this stage exists to avoid.
    fn build_item(&self, node: &Node) -> ItemKind {
        match self.build_function(node) {
            Some(function) => ItemKind::Function(function),
            None => ItemKind::Unsupported { kind: label(node) },
        }
    }

    fn build_function(&self, node: &Node) -> Option<Function> {
        let Kind::FuncDef { decl, body, .. } = &node.kind else {
            return None;
        };
        let Kind::Decl {
            name: Some(name),
            ty,
            ..
        } = &decl.kind
        else {
            return None;
        };
        let Kind::FuncDecl { args, .. } = &ty.kind else {
            return None;
        };

        Some(Function {
            name: Identifier(name.clone()),
            params: self.build_params(args.as_deref())?,
            body: self.build_block(body),
            span: span_of(node),
        })
    }

    /// `None` when a parameter has no name — `void f(int)` — or the list is
    /// variadic or K&R. Dropping those would silently change the arity.
    fn build_params(&self, args: Option<&Node>) -> Option<Vec<Identifier>> {
        let Some(args) = args else {
            return Some(Vec::new());
        };
        let Kind::ParamList { params } = &args.kind else {
            return None;
        };
        if let [only] = params.as_slice() {
            if self.is_void_parameter(only) {
                return Some(Vec::new());
            }
        }

        params
            .iter()
            .map(|param| match &param.kind {
                Kind::Decl {
                    name: Some(name), ..
                } => Some(Identifier(name.clone())),
                _ => None,
            })
            .collect()
    }

    /// The lone `void` of `int f(void)`: an unnamed parameter of plain type `void`.
    fn is_void_parameter(&self, param: &Node) -> bool {
        let Kind::Typename { name: None, ty, .. } = &param.kind else {
            return false;
        };
        let Kind::TypeDecl { ty, .. } = &ty.kind else {
            return false;
        };
        matches!(&ty.kind, Kind::IdentifierType { names } if names == &["void"])
    }

    /// An `if` branch, a loop body, or a function body — a position where the
    /// grammar allows any single statement rather than a block.
    ///
    /// A braceless one becomes a one-statement [`Compound`] carrying that
    /// statement's own span, so the CAst has one shape for both forms. See
    /// [`StmtKind::If`] for why the CAst models these positions this way.
    fn build_block(&self, node: &Node) -> Compound {
        match &node.kind {
            Kind::Compound { block_items } => Compound {
                statements: block_items
                    .iter()
                    .flat_map(|item| self.build_statement(item))
                    .collect(),
                span: span_of(node),
            },
            _ => Compound {
                statements: self.build_statement(node),
                span: span_of(node),
            },
        }
    }

    fn build_statement(&self, node: &Node) -> Vec<Statement> {
        let span = span_of(node);
        match &node.kind {
            Kind::Decl {
                name: Some(name),
                init,
                ..
            } => vec![Statement::new(
                StmtKind::Declaration {
                    name: Identifier(name.clone()),
                    value: init.as_deref().map(|value| self.build_expression(value)),
                },
                span,
            )],
            Kind::DeclList { decls } => decls
                .iter()
                .flat_map(|decl| self.build_statement(decl))
                .collect(),
            Kind::Return { expr } => vec![Statement::new(
                StmtKind::Return(expr.as_deref().map(|value| self.build_expression(value))),
                span,
            )],
            Kind::If {
                cond,
                iftrue,
                iffalse,
            } => vec![Statement::new(
                StmtKind::If {
                    condition: self.build_expression(cond),
                    then_branch: self.build_block(iftrue),
                    else_branch: iffalse.as_deref().map(|branch| self.build_block(branch)),
                },
                span,
            )],
            Kind::While { cond, stmt } => vec![Statement::new(
                StmtKind::While {
                    condition: self.build_expression(cond),
                    body: self.build_block(stmt),
                },
                span,
            )],
            Kind::Assignment { op, lvalue, rvalue } => {
                vec![self.build_assignment(node, *op, lvalue, rvalue)]
            }
            Kind::UnaryOp {
                op: op @ (UnOp::PreInc | UnOp::PostInc | UnOp::PreDec | UnOp::PostDec),
                expr,
            } => vec![Statement::new(
                StmtKind::IncDec {
                    op: inc_dec_op(*op),
                    target: self.build_expression(expr),
                },
                span,
            )],
            kind if is_expression(kind) => {
                vec![Statement::new(
                    StmtKind::ExprStmt(self.build_expression(node)),
                    span,
                )]
            }
            _ => vec![Statement::new(
                StmtKind::Unsupported { kind: label(node) },
                span,
            )],
        }
    }

    fn build_assignment(
        &self,
        node: &Node,
        op: CAssignOp,
        lvalue: &Node,
        rvalue: &Node,
    ) -> Statement {
        let span = span_of(node);

        // `a += b` keeps its operator rather than collapsing into `a = b`.
        // It is *not* desugared here either: that duplicates the lhs, and
        // only stage 2 is allowed to rewrite.
        let kind = if op == CAssignOp::Assign {
            StmtKind::Assign {
                lhs: self.build_expression(lvalue),
                rhs: self.build_expression(rvalue),
            }
        } else if let Some(op) = compound_assign_op(op) {
            StmtKind::CompoundAssign {
                op,
                lhs: self.build_expression(lvalue),
                rhs: self.build_expression(rvalue),
            }
        } else {
            StmtKind::Unsupported { kind: label(node) }
        };
        Statement::new(kind, span)
    }

    fn build_expression(&self, node: &Node) -> Expression {
        let kind = self
            .build_expression_kind(node)
            .unwrap_or_else(|| ExprKind::Unsupported { kind: label(node) });
        Expression::new(kind, span_of(node))
    }

    /// `None` means "stage 1 cannot model this node", which the caller turns
    /// into [`ExprKind::Unsupported`]. Every `?` in here is a construct we do
    /// not handle yet, not an internal error.
    fn build_expression_kind(&self, node: &Node) -> Option<ExprKind> {
        match &node.kind {
            Kind::Id { name } => Some(ExprKind::Variable(Identifier(name.clone()))),
            Kind::Constant { ty, value } if is_integer_type(ty) => {
                Some(ExprKind::Int(self.parse_integer(value, false)?))
            }
            // `-1` is a sign applied to the literal that starts right after it.
            // Anything further away is a real unary expression.
            Kind::UnaryOp {
                op: op @ (UnOp::Minus | UnOp::Plus),
                expr,
            } if matches!(&expr.kind, Kind::Constant { ty, .. } if is_integer_type(ty))
                && expr.span.start == node.span.start + 1 =>
            {
                let Kind::Constant { value, .. } = &expr.kind else {
                    return None;
                };
                Some(ExprKind::Int(
                    self.parse_integer(value, *op == UnOp::Minus)?,
                ))
            }
            Kind::BinaryOp { op, left, right } => Some(ExprKind::BinaryOp {
                op: binary_op(*op)?,
                lhs: Box::new(self.build_expression(left)),
                rhs: Box::new(self.build_expression(right)),
            }),
            Kind::FuncCall { name, args } => {
                // Calls through a pointer or a member (`f->cb(x)`) are not
                // modelled: the callee is an `Identifier`, not an expression.
                let Kind::Id { name: callee } = &name.kind else {
                    return None;
                };
                let args = match args.as_deref().map(|args| &args.kind) {
                    Some(Kind::ExprList { exprs }) => {
                        exprs.iter().map(|arg| self.build_expression(arg)).collect()
                    }
                    _ => Vec::new(),
                };
                Some(ExprKind::Call {
                    callee: Identifier(callee.clone()),
                    args,
                })
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cast::{collect_unsupported, ExprKind, StmtKind};

    fn lower(src: &str) -> TranslationUnit {
        build_translation_unit(src)
    }

    fn first_function(unit: &TranslationUnit) -> &Function {
        unit.functions().next().expect("a function definition")
    }

    /// Regression: the C grammar field is `right`, not `rhs`.
    #[test]
    fn plain_assignment_lowers() {
        let unit = lower("int f() { int a; a = 2; }");
        let stmts = &first_function(&unit).body.statements;
        match &stmts[1].kind {
            StmtKind::Assign { lhs, rhs } => {
                assert!(matches!(&lhs.kind, ExprKind::Variable(Identifier(n)) if n == "a"));
                assert!(matches!(rhs.kind, ExprKind::Int(2)));
            }
            other => panic!("expected Assign, got {other:?}"),
        }
    }

    /// Regression: nested declarators used to be asserted as `identifier`.
    #[test]
    fn nested_declarators_lower() {
        let unit = lower("int f() { int *p; int a[10]; int **q; }");
        let names: Vec<_> = first_function(&unit)
            .body
            .statements
            .iter()
            .map(|s| match &s.kind {
                StmtKind::Declaration { name, .. } => name.0.clone(),
                other => panic!("expected Declaration, got {other:?}"),
            })
            .collect();
        assert_eq!(names, ["p", "a", "q"]);
    }

    #[test]
    fn pointer_parameters_lower() {
        let unit = lower("int f(int *x, int y) { return y; }");
        let params: Vec<_> = first_function(&unit)
            .params
            .iter()
            .map(|p| p.0.clone())
            .collect();
        assert_eq!(params, ["x", "y"]);
    }

    #[test]
    fn spans_slice_back_to_source() {
        let src = "int f() { return 1 + 2; }";
        let unit = lower(src);
        let ret = &first_function(&unit).body.statements[0];
        assert_eq!(ret.span.slice(src), "return 1 + 2;");
        match &ret.kind {
            StmtKind::Return(Some(e)) => assert_eq!(e.span.slice(src), "1 + 2"),
            other => panic!("expected Return, got {other:?}"),
        }
    }

    // ---- Stage 1 totality (step 2) ----

    #[test]
    fn unmodelled_statements_become_unsupported() {
        let unit = lower("int f() { for (;;) { } goto end; }");
        let kinds: Vec<_> = first_function(&unit)
            .body
            .statements
            .iter()
            .map(|s| match &s.kind {
                StmtKind::Unsupported { kind } => kind.clone(),
                other => panic!("expected Unsupported, got {other:?}"),
            })
            .collect();
        assert_eq!(kinds, ["For", "Goto"]);
    }

    /// Regression, and the reason this node exists: the operator used to be
    /// read past entirely, so `a += 2` lowered to `a = 2`. Asserting the
    /// operator *and* that the node is not an `Assign` pins both halves.
    #[test]
    fn compound_assignment_keeps_its_operator() {
        let cases = [
            ("+=", AssignOp::Add),
            ("-=", AssignOp::Sub),
            ("*=", AssignOp::Mul),
            ("/=", AssignOp::Div),
        ];

        for (text, expected) in cases {
            let unit = lower(&format!("int f() {{ int a; a {text} 2; }}"));
            match &first_function(&unit).body.statements[1].kind {
                StmtKind::CompoundAssign { op, .. } => assert_eq!(*op, expected, "for `{text}`"),
                other => panic!("expected CompoundAssign for `{text}`, got {other:?}"),
            }
        }
    }

    /// The compound assignments with no `BinOp` to desugar into. Modelling one
    /// would leave stage 2 holding a node it cannot rewrite, so lowering stops
    /// here instead — the same trade as `%` and the bitwise operators.
    #[test]
    fn compound_assignments_without_a_binop_stay_unsupported() {
        for text in ["%=", "&=", "|=", "^=", "<<=", ">>="] {
            let unit = lower(&format!("int f() {{ int a; a {text} 2; }}"));
            assert!(
                matches!(
                    &first_function(&unit).body.statements[1].kind,
                    StmtKind::Unsupported { kind } if kind == "Assignment"
                ),
                "`{text}` should not be modelled",
            );
        }
    }

    #[test]
    fn increment_and_decrement_statements_lower_prefix_or_postfix() {
        let unit = lower("int f() { int i; i++; ++i; i--; --i; }");
        let ops: Vec<_> = first_function(&unit).body.statements[1..]
            .iter()
            .map(|statement| match &statement.kind {
                StmtKind::IncDec { op, target } => {
                    assert!(matches!(&target.kind, ExprKind::Variable(Identifier(n)) if n == "i"));
                    *op
                }
                other => panic!("expected IncDec, got {other:?}"),
            })
            .collect();
        assert_eq!(
            ops,
            [IncDecOp::Inc, IncDecOp::Inc, IncDecOp::Dec, IncDecOp::Dec]
        );
    }

    #[test]
    fn increment_in_value_position_stays_unsupported() {
        let unit = lower("int f() { int i = 0; int j = i++; return j; }");
        assert_eq!(reported_kinds(&unit), ["UnaryOp"]);
    }

    #[test]
    fn increment_of_an_unmodelled_target_is_one_local_unsupported() {
        let unit = lower("int f(int *p) { p->n++; return 0; }");
        assert!(matches!(
            &first_function(&unit).body.statements[0].kind,
            StmtKind::IncDec { target, .. } if matches!(&target.kind, ExprKind::Unsupported { .. })
        ));
        assert_eq!(reported_kinds(&unit), ["StructRef"]);
    }

    #[test]
    fn unmodelled_expressions_become_unsupported() {
        let unit = lower(r#"int f() { return "hi"; }"#);
        match &first_function(&unit).body.statements[0].kind {
            StmtKind::Return(Some(e)) => assert!(matches!(
                &e.kind,
                ExprKind::Unsupported { kind } if kind == "Constant"
            )),
            other => panic!("expected Return, got {other:?}"),
        }
    }

    #[test]
    fn integer_literals_parse_by_radix() {
        let unit = lower("int f() { int a = 0x1f; int b = 010; int c = 42u; int d = 1.5; }");
        let values: Vec<_> = first_function(&unit)
            .body
            .statements
            .iter()
            .map(|s| match &s.kind {
                StmtKind::Declaration { value: Some(v), .. } => v.kind.clone(),
                other => panic!("expected initialised Declaration, got {other:?}"),
            })
            .collect();
        assert!(matches!(values[0], ExprKind::Int(31)));
        assert!(matches!(values[1], ExprKind::Int(8)));
        assert!(matches!(values[2], ExprKind::Int(42)));
        // A float is not an i64 — better unsupported than silently 0.
        assert!(matches!(&values[3], ExprKind::Unsupported { kind } if kind == "Constant"));
    }

    #[test]
    fn collect_unsupported_reports_kind_and_span() {
        let src = "int f() { goto end; return 1 + \"x\"; }";
        let found = collect_unsupported(&lower(src));
        let reported: Vec<_> = found
            .iter()
            .map(|u| (u.kind.as_str(), u.span.slice(src)))
            .collect();
        assert_eq!(reported, [("Goto", "goto end;"), ("Constant", "\"x\""),]);
    }

    // ---- Control flow: `if` (step 4) ----

    #[test]
    fn if_statements_lower() {
        let unit = lower("int f(int a) { if (a) { g(1); } else { g(2); } }");
        match &first_function(&unit).body.statements[0].kind {
            StmtKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                assert!(matches!(&condition.kind, ExprKind::Variable(Identifier(n)) if n == "a"));
                assert_eq!(then_branch.statements.len(), 1);
                let else_branch = else_branch.as_ref().expect("an else branch");
                assert_eq!(else_branch.statements.len(), 1);
            }
            other => panic!("expected If, got {other:?}"),
        }
    }

    #[test]
    fn an_if_without_else_has_no_else_branch() {
        let unit = lower("int f(int a) { if (a) { g(1); } }");
        match &first_function(&unit).body.statements[0].kind {
            StmtKind::If { else_branch, .. } => assert!(else_branch.is_none()),
            other => panic!("expected If, got {other:?}"),
        }
    }

    /// The grammar allows any single statement as a branch. Both forms end up
    /// as a `Compound`, and the braceless one takes the span of the statement
    /// it wraps — there is no wider node to point at.
    #[test]
    fn braceless_branches_become_one_statement_compounds() {
        let src = "int f(int a) { if (a) return 1; else return 2; }";
        let unit = lower(src);
        match &first_function(&unit).body.statements[0].kind {
            StmtKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                assert_eq!(then_branch.span.slice(src), "return 1;");
                assert!(matches!(
                    then_branch.statements[0].kind,
                    StmtKind::Return(Some(_))
                ));

                // The `else_clause` wrapper does not survive: the branch is its
                // child, so the span starts at `return`, not at `else`.
                let else_branch = else_branch.as_ref().expect("an else branch");
                assert_eq!(else_branch.span.slice(src), "return 2;");
            }
            other => panic!("expected If, got {other:?}"),
        }
    }

    /// `else if` is just an `if_statement` in the `else` position, so chains
    /// nest and need no representation of their own.
    #[test]
    fn else_if_chains_nest_in_the_else_branch() {
        let unit = lower("int f(int a, int b) { if (a) { g(1); } else if (b) { g(2); } }");
        let StmtKind::If { else_branch, .. } = &first_function(&unit).body.statements[0].kind
        else {
            panic!("expected If");
        };

        let else_branch = else_branch.as_ref().expect("an else branch");
        assert_eq!(else_branch.statements.len(), 1);
        assert!(matches!(
            else_branch.statements[0].kind,
            StmtKind::If { .. }
        ));
    }

    /// `&&` is not in `BinOp` and deliberately never will be, so `a && b` is an
    /// unmodelled *expression*. That must not cost us the `if` wrapped around
    /// it: the statement still lowers, and the gap is reported at the condition
    /// instead of swallowing both branches.
    #[test]
    fn an_unmodelled_condition_does_not_sink_the_if() {
        let src = "int f(int a, int b) { if (a && b) { g(1); } else { h(); } }";
        let unit = lower(src);

        let statement = &first_function(&unit).body.statements[0];
        assert!(matches!(statement.kind, StmtKind::If { .. }));

        let reported: Vec<_> = collect_unsupported(&unit)
            .iter()
            .map(|u| (u.kind.clone(), u.span.slice(src)))
            .collect();
        assert_eq!(reported, [("BinaryOp".to_string(), "a && b")]);
    }

    // ---- Control flow: `while` (step 4) ----

    #[test]
    fn while_statements_lower() {
        let unit = lower("int f(int n) { while (n < 10) { g(n); n = n + 1; } return n; }");
        match &first_function(&unit).body.statements[0].kind {
            StmtKind::While { condition, body } => {
                assert!(matches!(
                    &condition.kind,
                    ExprKind::BinaryOp { op: BinOp::Lt, .. }
                ));
                assert_eq!(body.statements.len(), 2);
            }
            other => panic!("expected While, got {other:?}"),
        }
    }

    /// Same shape as a braceless `if` branch: the body is still a `Compound`,
    /// and it takes the span of the statement it wraps.
    #[test]
    fn a_braceless_while_body_becomes_a_one_statement_compound() {
        let src = "int f(int n) { while (n) n = n - 1; return n; }";
        let unit = lower(src);
        match &first_function(&unit).body.statements[0].kind {
            StmtKind::While { body, .. } => {
                assert_eq!(body.span.slice(src), "n = n - 1");
                assert!(matches!(body.statements[0].kind, StmtKind::Assign { .. }));
            }
            other => panic!("expected While, got {other:?}"),
        }
    }

    /// `do { .. } while (c);` runs its body once before the first test, so it is
    /// a different statement — not a `while` with the fields in another order.
    /// Lowering it to [`StmtKind::While`] would drop that first iteration, which
    /// is why `do_statement` is a node kind of its own and stays unmodelled.
    #[test]
    fn do_while_is_unsupported_not_lowered_as_a_while() {
        let unit = lower("int f(int n) { do { n = n - 1; } while (n); return n; }");
        assert!(matches!(
            &first_function(&unit).body.statements[0].kind,
            StmtKind::Unsupported { kind } if kind == "DoWhile"
        ));
    }

    /// A `break` or `continue` is not modelled, and a modelled loop is exactly
    /// where one turns up. The loop still lowers — the gap is reported at the
    /// statement inside it rather than swallowing the whole body.
    #[test]
    fn break_and_continue_are_reported_inside_a_modelled_loop() {
        let src = "int f(int n) { while (n) { if (n) continue; break; } return n; }";
        let unit = lower(src);
        assert!(matches!(
            first_function(&unit).body.statements[0].kind,
            StmtKind::While { .. }
        ));

        let reported: Vec<_> = collect_unsupported(&unit)
            .iter()
            .map(|u| (u.kind.clone(), u.span.slice(src)))
            .collect();
        assert_eq!(
            reported,
            [
                ("Continue".to_string(), "continue;"),
                ("Break".to_string(), "break;"),
            ]
        );
    }

    /// Nesting is the case stage 3's walk cares about: a loop inside a branch
    /// inside a loop has to come back as three levels of tree, not a flat list.
    #[test]
    fn loops_and_branches_nest_in_each_other() {
        let unit = lower("int f(int n) { while (n) { if (n) { while (n) { g(n); } } } return n; }");
        let StmtKind::While { body, .. } = &first_function(&unit).body.statements[0].kind else {
            panic!("expected While");
        };
        let StmtKind::If { then_branch, .. } = &body.statements[0].kind else {
            panic!("expected If inside the loop");
        };
        assert!(matches!(
            then_branch.statements[0].kind,
            StmtKind::While { .. }
        ));
    }

    // ---- Comparison operators (step 4) ----

    #[test]
    fn comparison_operators_lower() {
        let cases = [
            ("a < b", BinOp::Lt),
            ("a > b", BinOp::Gt),
            ("a <= b", BinOp::Le),
            ("a >= b", BinOp::Ge),
            ("a == b", BinOp::Eq),
            ("a != b", BinOp::Ne),
        ];

        for (source_op, expected) in cases {
            let unit = lower(&format!("int f(int a, int b) {{ return {source_op}; }}"));
            match &first_function(&unit).body.statements[0].kind {
                StmtKind::Return(Some(expression)) => match &expression.kind {
                    ExprKind::BinaryOp { op, .. } => assert_eq!(*op, expected, "for `{source_op}`"),
                    other => panic!("expected BinaryOp for `{source_op}`, got {other:?}"),
                },
                other => panic!("expected Return, got {other:?}"),
            }
        }
    }

    /// The short-circuit operators stay unmodelled *by decision*, not by
    /// omission — see [`BinOp`]. Modelling them as ordinary binary operators
    /// would claim both operands are always evaluated, which is what makes
    /// `p != 0 && g(p)` safe to write and unsafe to reorder.
    #[test]
    fn short_circuit_and_bitwise_operators_stay_unsupported() {
        for source_op in ["a && b", "a || b", "a % b", "a & b", "a | b", "a << b"] {
            let unit = lower(&format!("int f(int a, int b) {{ return {source_op}; }}"));
            match &first_function(&unit).body.statements[0].kind {
                StmtKind::Return(Some(expression)) => assert!(
                    matches!(&expression.kind, ExprKind::Unsupported { kind } if kind == "BinaryOp"),
                    "expected `{source_op}` to be unsupported, got {:?}",
                    expression.kind,
                ),
                other => panic!("expected Return, got {other:?}"),
            }
        }
    }

    /// The walker has to reach inside a branch, and through a loop nested in
    /// one. An unmodelled construct that never showed up in the report would be
    /// exactly the silent drop this stage's contract is about — and it would
    /// understate coverage in the evaluation numbers too.
    #[test]
    fn unsupported_nodes_inside_branches_are_still_reported() {
        let src = "int f(int a) { if (a) { while (a) { goto end; } } else { g(\"x\"); } }";
        let found: Vec<_> = collect_unsupported(&lower(src))
            .iter()
            .map(|u| u.kind.clone())
            .collect();
        assert_eq!(found, ["Goto", "Constant"]);
    }

    // ---- Top-level items (step 4) ----

    /// Globals, typedefs and preprocessor directives used to be dropped
    /// without a trace, which was the one place stage 1 broke its own
    /// no-silent-drops contract. They are now reported.
    #[test]
    fn top_level_constructs_are_reported_not_dropped() {
        let src = "int g = 1;\ntypedef int myint;\nstruct S { int x; };\nint f(void) { return 1; }";
        let unit = lower(src);

        let kinds: Vec<_> = unit
            .items
            .iter()
            .map(|item| match &item.kind {
                ItemKind::Function(function) => format!("fn {}", function.name.0),
                ItemKind::Unsupported { kind } => kind.clone(),
            })
            .collect();
        assert_eq!(kinds, ["Decl", "Typedef", "Decl", "fn f"]);

        // And the diagnostics walker sees them, with spans that slice back.
        let reported: Vec<_> = collect_unsupported(&unit)
            .iter()
            .map(|u| u.span.slice(src))
            .collect();
        // treecparser's span for a bare `struct` declaration stops before the
        // `;` the other two include.
        assert_eq!(
            reported,
            ["int g = 1;", "typedef int myint;", "struct S { int x; }"]
        );
    }

    /// A function definition stage 1 cannot name — here, an unnamed parameter —
    /// is an unsupported item rather than a missing one. Lowering it with the
    /// wrong arity would be the worse answer.
    #[test]
    fn unnameable_function_definitions_are_unsupported_items() {
        let unit = lower("void f(int) { }");
        assert_eq!(unit.functions().count(), 0);
        assert!(matches!(
            &unit.items[0].kind,
            ItemKind::Unsupported { kind } if kind == "FuncDef"
        ));
    }

    #[test]
    fn functions_skips_unsupported_items_in_source_order() {
        let unit = lower("typedef int a; int f(void) { } typedef int b; int g(void) { }");
        let names: Vec<_> = unit.functions().map(|f| f.name.0.clone()).collect();
        assert_eq!(names, ["f", "g"]);
    }

    /// The stage-1 contract: total, and never panics.
    #[test]
    fn lowering_never_panics_on_awkward_input() {
        let sources = [
            "",
            "int;",
            "void f(int) { }",
            "int (*f(void))(int) { }",
            "struct S { int x; }; int g(struct S *s) { return s->x; }",
            "typedef int myint; myint h(void) { myint v = 1; return v; }",
            "#define M 1\nint i(void) { return M; }",
            "int j(void) { int *p, **q, a[3]; p = &a[0]; return **q; }",
            "int k(void) { switch (1) { case 1: break; default: ; } return 0; }",
            "int l(void) { f->cb(1); (*g)(2); return 0; }",
            "int m(void) { if (1) ; else ; return 0; }",
            "int n(void) { if (1) return 1; else if (2) return 2; }",
            "int o(void) { if (1) { if (2) { } else { } } return 0; }",
            "int broken(void) { int a = ; return",
            "int also_broken(void) { if (1) { } else",
        ];
        for src in sources {
            let unit = lower(src);
            // Exercising the walker too — it must not panic either.
            let _ = collect_unsupported(&unit);
        }
    }

    // ---- Recover mode ----

    fn reported_kinds(unit: &TranslationUnit) -> Vec<String> {
        collect_unsupported(unit)
            .iter()
            .map(|u| u.kind.clone())
            .collect()
    }

    #[test]
    fn a_broken_statement_keeps_its_function() {
        let unit = lower("int f(int x) { x = 1; @@@; return x; }");
        let statements = &first_function(&unit).body.statements;

        assert!(matches!(statements[0].kind, StmtKind::Assign { .. }));
        assert!(matches!(
            statements.last().expect("a statement").kind,
            StmtKind::Return(Some(_))
        ));
        assert!(reported_kinds(&unit).contains(&"ERROR".to_string()));
    }

    #[test]
    fn an_error_inside_an_if_body_keeps_the_if() {
        let unit = lower("int f(int x) { if (x) { x @ 3; } return x; }");
        let statements = &first_function(&unit).body.statements;

        let StmtKind::If { then_branch, .. } = &statements[0].kind else {
            panic!("expected If, got {:?}", statements[0].kind);
        };
        assert!(matches!(
            &then_branch.statements[0].kind,
            StmtKind::Unsupported { kind } if kind == "ERROR"
        ));
        assert!(matches!(statements[1].kind, StmtKind::Return(Some(_))));
    }

    /// The error is an extra child of the expression, so lifting its fields
    /// alone would read `x = = 2` as `x = 2` and lose the error.
    #[test]
    fn a_malformed_assignment_is_one_local_unsupported() {
        let unit = lower("int f(int x) { x = = 2; return x; }");
        let statements = &first_function(&unit).body.statements;

        assert_eq!(reported_kinds(&unit), ["assignment_expression"]);
        assert!(matches!(statements[1].kind, StmtKind::Return(Some(_))));
    }

    /// A missing operand is an empty `identifier`; lifting it as-is would
    /// produce a variable with no name.
    #[test]
    fn a_missing_operand_is_unsupported_inside_its_expression() {
        let unit = lower("int f(int x) { return x + ; }");

        assert_eq!(reported_kinds(&unit), ["identifier"]);
        match &first_function(&unit).body.statements[0].kind {
            StmtKind::Return(Some(e)) => {
                assert!(matches!(&e.kind, ExprKind::BinaryOp { op: BinOp::Add, .. }))
            }
            other => panic!("expected Return, got {other:?}"),
        }
    }

    /// tree-sitter has already repaired the structure, so nothing is lost and
    /// nothing is unsupported.
    #[test]
    fn a_missing_semicolon_is_repaired_not_reported() {
        let unit = lower("int f(int x) { x = 1 return x; }");

        assert!(reported_kinds(&unit).is_empty());
        assert_eq!(first_function(&unit).body.statements.len(), 2);
    }

    #[test]
    fn a_gnu_asm_label_on_a_global_is_a_sibling_item() {
        let unit = lower("int f(int) __asm__(\"f\");");
        let kinds: Vec<_> = unit
            .items
            .iter()
            .map(|item| match &item.kind {
                ItemKind::Unsupported { kind } => kind.as_str(),
                ItemKind::Function(_) => "fn",
            })
            .collect();

        assert_eq!(kinds, ["Decl", "gnu_asm_expression"]);
    }

    #[test]
    fn a_gnu_asm_label_on_a_local_keeps_the_declaration() {
        let unit = lower("int f(int x) { int y __asm__(\"y\"); return x; }");
        let statements = &first_function(&unit).body.statements;

        assert!(matches!(
            &statements[0].kind,
            StmtKind::Declaration { name, .. } if name.0 == "y"
        ));
        assert!(matches!(
            &statements[1].kind,
            StmtKind::Unsupported { kind } if kind == "gnu_asm_expression"
        ));
    }

    /// A broken parameter changes the arity, so the function cannot be named
    /// and becomes an unsupported item, like an unnamed parameter does.
    #[test]
    fn a_broken_parameter_makes_the_function_an_unsupported_item() {
        let unit = lower("int f(int x, @@) { return x; }");

        assert_eq!(unit.functions().count(), 0);
        assert!(matches!(
            &unit.items[0].kind,
            ItemKind::Unsupported { kind } if kind == "FuncDef"
        ));
    }

    #[test]
    fn a_broken_item_does_not_take_its_neighbours() {
        let unit = lower("int g(int x) { return x; } int f(void) { int a = ; return");

        assert_eq!(unit.functions().count(), 1);
        assert_eq!(first_function(&unit).name.0, "g");
        assert!(matches!(
            &unit.items[1].kind,
            ItemKind::Unsupported { kind } if kind == "ERROR"
        ));
    }
}
