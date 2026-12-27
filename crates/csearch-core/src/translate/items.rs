//! Function definitions: the name, the parameters, and the body hand-off.

use treecparser::ast::{Kind, Node};

use super::storage::storage_table;
use super::{label, span_of, ASTBuilder};
use crate::cast::{Function, Identifier, ItemKind};

impl ASTBuilder {
    /// A `FuncDef` this cannot name — an unnamed parameter, a declarator
    /// treecparser could not lift — becomes `Unsupported` like any other
    /// top-level construct. Dropping it would understate coverage silently,
    /// which is the failure mode this stage exists to avoid.
    pub(super) fn build_item(&self, node: &Node) -> ItemKind {
        match self.build_function(node) {
            Some(function) => ItemKind::Function(function),
            None => ItemKind::Unsupported { kind: label(node) },
        }
    }

    pub(super) fn build_function(&self, node: &Node) -> Option<Function> {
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
            storage: storage_table(node),
        })
    }

    /// `None` when a parameter has no name — `void f(int)` — or the list is
    /// variadic or K&R. Dropping those would silently change the arity.
    pub(super) fn build_params(&self, args: Option<&Node>) -> Option<Vec<Identifier>> {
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
    pub(super) fn is_void_parameter(&self, param: &Node) -> bool {
        let Kind::Typename { name: None, ty, .. } = &param.kind else {
            return false;
        };
        let Kind::TypeDecl { ty, .. } = &ty.kind else {
            return false;
        };
        matches!(&ty.kind, Kind::IdentifierType { names } if names == &["void"])
    }
}
