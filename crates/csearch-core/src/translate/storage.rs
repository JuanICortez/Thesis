//! Reduces each declarator of a function to the storage kind of the name it declares.

use std::collections::HashMap;

use treecparser::ast::{Kind, Node};

use crate::cast::{Identifier, Storage};

const BUILTIN_TYPES: &[&str] = &[
    "void", "char", "short", "int", "long", "float", "double", "signed", "unsigned", "_Bool",
];

/// The storage kind of the name that the declarator `ty` declares; `None` for a function.
fn storage_of(ty: &Node) -> Option<Storage> {
    match &ty.kind {
        Kind::FuncDecl { .. } => None,
        Kind::PtrDecl { .. } => Some(Storage::Pointer),
        Kind::ArrayDecl { .. } => {
            let mut rank = 0;
            let mut inner = ty;
            while let Kind::ArrayDecl { ty: next, .. } = &inner.kind {
                rank += 1;
                inner = next;
            }
            if matches!(inner.kind, Kind::PtrDecl { .. }) {
                Some(Storage::PointerArray(rank))
            } else {
                Some(Storage::Array(rank))
            }
        }
        Kind::TypeDecl { ty, .. } => match &ty.kind {
            Kind::IdentifierType { names } if names.iter().all(|n| BUILTIN_TYPES.contains(&n.as_str())) => {
                Some(Storage::Scalar)
            }
            _ => Some(Storage::Pointer),
        },
        _ => Some(Storage::Pointer),
    }
}

/// Collects the kind of every parameter and local of the `FuncDef` `function`; a name declared with two kinds is a pointer.
pub(super) fn storage_table(function: &Node) -> HashMap<Identifier, Storage> {
    let mut table = HashMap::new();
    if let Kind::FuncDef { decl, body, .. } = &function.kind {
        if let Kind::Decl { ty, .. } = &decl.kind {
            if let Kind::FuncDecl { args: Some(args), .. } = &ty.kind {
                // A parameter declared as an array is a pointer, as in C.
                let mut params = HashMap::new();
                collect(args, &mut params);
                for (name, kind) in params {
                    table.insert(name, if kind.rank().is_some() { Storage::Pointer } else { kind });
                }
            }
        }
        collect(body, &mut table);
    }
    table
}

/// Records every declaration under `node`, skipping function-pointer parameter lists and struct members.
fn collect(node: &Node, table: &mut HashMap<Identifier, Storage>) {
    if let Kind::Decl { name: Some(name), ty, .. } = &node.kind {
        if let Some(kind) = storage_of(ty) {
            let entry = table.entry(Identifier(name.clone())).or_insert(kind);
            if *entry != kind {
                *entry = Storage::Pointer;
            }
        }
    }
    for (_, child) in node.children() {
        if !matches!(child.kind, Kind::FuncDecl { .. } | Kind::Struct { .. } | Kind::Union { .. }) {
            collect(child, table);
        }
    }
}
