use crate::inheritance::is_ancestor_or_self;
use crate::table::SymbolTable;
use crate::ty::{SemTy, TypeId};

/// Returns whether `src` can be implicitly converted to `dst`.
///
/// Error types convert to anything to avoid cascading diagnostics.
pub fn is_implicitly_convertible(src: &SemTy, dst: &SemTy, table: &SymbolTable) -> bool {
    if src.is_error() || dst.is_error() {
        return true;
    }
    if src == dst {
        return true;
    }

    if let Some(promoted) = numeric_promote(src, dst) {
        return &promoted == dst;
    }

    if matches!(src, SemTy::Null) {
        return dst.is_reference_like() || matches!(dst, SemTy::Nullable(_));
    }

    if let SemTy::Nullable(inner) = dst {
        if inner.as_ref() == src {
            return true;
        }
        if let SemTy::Nullable(src_inner) = src {
            return is_implicitly_convertible(src_inner, inner, table);
        }
    }

    if let (Some(sub_id), Some(base_id)) = (type_id_of(src), type_id_of(dst)) {
        if matches!(dst, SemTy::Class(_) | SemTy::Interface(_)) {
            match is_ancestor_or_self(table, base_id, sub_id) {
                Some(true) => return true,
                None => return true,
                Some(false) => {}
            }
        }
    }

    if matches!(dst, SemTy::Object) && !matches!(src, SemTy::Void) {
        return true;
    }

    // Boxing-erasure unboxing: collection elements are typed `Object` in sema
    // but carry their concrete runtime `Value`. Allow assigning them back to
    // primitive locals (the interpreter does not need a real conversion).
    if matches!(src, SemTy::Object)
        && matches!(
            dst,
            SemTy::Int | SemTy::Long | SemTy::Float | SemTy::Double | SemTy::Bool | SemTy::Char | SemTy::String
        )
    {
        return true;
    }

    if let (SemTy::Array(src_elem), SemTy::Array(dst_elem)) = (src, dst) {
        return src_elem == dst_elem;
    }

    false
}

/// Returns the wider of two numeric types, treating `char` as `int`.
pub fn numeric_promote(a: &SemTy, b: &SemTy) -> Option<SemTy> {
    fn rank(ty: &SemTy) -> Option<u8> {
        match ty {
            SemTy::Int | SemTy::Char => Some(0),
            SemTy::Long => Some(1),
            SemTy::Float => Some(2),
            SemTy::Double => Some(3),
            _ => None,
        }
    }

    let a_rank = rank(a)?;
    let b_rank = rank(b)?;
    Some(match a_rank.max(b_rank) {
        0 => SemTy::Int,
        1 => SemTy::Long,
        2 => SemTy::Float,
        _ => SemTy::Double,
    })
}

fn type_id_of(ty: &SemTy) -> Option<TypeId> {
    match ty {
        SemTy::Class(id) | SemTy::Struct(id) | SemTy::Enum(id) | SemTy::Interface(id) => Some(*id),
        _ => None,
    }
}
