use std::collections::HashSet;

use lumina_ast::{BinaryOp, Expr, IntLit, NumericSuffix, UnaryOp};

use crate::table::{ConstValue, SymbolTable};
use crate::ty::{SemTy, TypeId};

/// Evaluates a compile-time constant expression.
pub fn eval_const_expr(
    expr: &Expr,
    table: &SymbolTable,
    current_class: TypeId,
) -> Option<ConstValue> {
    match expr {
        Expr::Int(value) => eval_int(value),
        Expr::Float(value) => {
            let number = parse_float(&value.raw)?;
            if matches!(value.suffix, Some(NumericSuffix::Float)) {
                Some(ConstValue::Float(number as f32))
            } else {
                Some(ConstValue::Double(number))
            }
        }
        Expr::Char(value) => Some(ConstValue::Char(parse_char(&value.raw)?)),
        Expr::String(value) => match value.kind {
            lumina_ast::StringLitKind::Normal => Some(ConstValue::String(unescape(&value.raw)?)),
            _ => None,
        },
        Expr::Bool(value) => Some(ConstValue::Bool(value.value)),
        Expr::Null(_) => Some(ConstValue::Null),
        Expr::Paren(value) => eval_const_expr(&value.inner, table, current_class),
        Expr::Unary(value) => {
            let operand = eval_const_expr(&value.operand, table, current_class)?;
            match value.op.clone() {
                UnaryOp::Neg => neg(operand),
                UnaryOp::Not => match operand {
                    ConstValue::Bool(value) => Some(ConstValue::Bool(!value)),
                    _ => None,
                },
                UnaryOp::BitNot => match operand {
                    ConstValue::Int(value) => Some(ConstValue::Int(!value)),
                    ConstValue::Long(value) => Some(ConstValue::Long(!value)),
                    _ => None,
                },
                _ => None,
            }
        }
        Expr::Binary(value) => {
            let lhs = eval_const_expr(&value.lhs, table, current_class)?;
            let rhs = eval_const_expr(&value.rhs, table, current_class)?;
            binary(value.op.clone(), lhs, rhs)
        }
        Expr::Path(value) if value.path.segments.len() == 1 => {
            find_const(table, current_class, &value.path.segments[0].name)
        }
        Expr::Path(value) if value.path.segments.len() == 2 => {
            let name = &value.path.segments[0].name;
            let member = &value.path.segments[1].name;
            let id = type_id_of(table.name_to_ty.get(name)?)?;
            find_const(table, id, member)
        }
        _ => None,
    }
}

fn find_const(table: &SymbolTable, start: TypeId, name: &str) -> Option<ConstValue> {
    let mut stack = vec![start];
    let mut visited = HashSet::new();
    while let Some(id) = stack.pop() {
        if !visited.insert(id) {
            continue;
        }
        let info = table.types.get(id.0 as usize)?;
        if let Some(value) = info
            .members
            .consts
            .get(name)
            .and_then(|item| item.value.clone())
        {
            return Some(value);
        }
        for extend in &info.extends_resolved {
            if let Some(parent) = type_id_of(&extend.ty) {
                stack.push(parent);
            }
        }
    }
    None
}

fn type_id_of(ty: &SemTy) -> Option<TypeId> {
    match ty {
        SemTy::Class(id) | SemTy::Struct(id) | SemTy::Enum(id) | SemTy::Interface(id) => Some(*id),
        _ => None,
    }
}

fn binary(op: BinaryOp, lhs: ConstValue, rhs: ConstValue) -> Option<ConstValue> {
    if matches!(op, BinaryOp::Add) {
        if let (ConstValue::String(left), ConstValue::String(right)) = (&lhs, &rhs) {
            return Some(ConstValue::String(format!("{left}{right}")));
        }
    }
    let left = numeric(&lhs)?;
    let right = numeric(&rhs)?;
    let (left, right) = promote(left, right);
    match (op, left, right) {
        (BinaryOp::Add, Number::Int(a), Number::Int(b)) => Some(ConstValue::Int(a + b)),
        (BinaryOp::Sub, Number::Int(a), Number::Int(b)) => Some(ConstValue::Int(a - b)),
        (BinaryOp::Mul, Number::Int(a), Number::Int(b)) => Some(ConstValue::Int(a * b)),
        (BinaryOp::Div, Number::Int(_), Number::Int(0)) => None,
        (BinaryOp::Div, Number::Int(a), Number::Int(b)) => Some(ConstValue::Int(a / b)),
        (BinaryOp::Rem, Number::Int(_), Number::Int(0)) => None,
        (BinaryOp::Rem, Number::Int(a), Number::Int(b)) => Some(ConstValue::Int(a % b)),
        (BinaryOp::Add, Number::Long(a), Number::Long(b)) => Some(ConstValue::Long(a + b)),
        (BinaryOp::Sub, Number::Long(a), Number::Long(b)) => Some(ConstValue::Long(a - b)),
        (BinaryOp::Mul, Number::Long(a), Number::Long(b)) => Some(ConstValue::Long(a * b)),
        (BinaryOp::Div, Number::Long(_), Number::Long(0)) => None,
        (BinaryOp::Div, Number::Long(a), Number::Long(b)) => Some(ConstValue::Long(a / b)),
        (BinaryOp::Rem, Number::Long(_), Number::Long(0)) => None,
        (BinaryOp::Rem, Number::Long(a), Number::Long(b)) => Some(ConstValue::Long(a % b)),
        (BinaryOp::Add, Number::Float(a), Number::Float(b)) => Some(ConstValue::Float(a + b)),
        (BinaryOp::Sub, Number::Float(a), Number::Float(b)) => Some(ConstValue::Float(a - b)),
        (BinaryOp::Mul, Number::Float(a), Number::Float(b)) => Some(ConstValue::Float(a * b)),
        (BinaryOp::Div, Number::Float(a), Number::Float(b)) => Some(ConstValue::Float(a / b)),
        (BinaryOp::Rem, Number::Float(a), Number::Float(b)) => Some(ConstValue::Float(a % b)),
        (BinaryOp::Add, Number::Double(a), Number::Double(b)) => Some(ConstValue::Double(a + b)),
        (BinaryOp::Sub, Number::Double(a), Number::Double(b)) => Some(ConstValue::Double(a - b)),
        (BinaryOp::Mul, Number::Double(a), Number::Double(b)) => Some(ConstValue::Double(a * b)),
        (BinaryOp::Div, Number::Double(a), Number::Double(b)) => Some(ConstValue::Double(a / b)),
        (BinaryOp::Rem, Number::Double(a), Number::Double(b)) => Some(ConstValue::Double(a % b)),
        _ => None,
    }
}

fn neg(value: ConstValue) -> Option<ConstValue> {
    match value {
        ConstValue::Int(value) => Some(ConstValue::Int(-value)),
        ConstValue::Long(value) => Some(ConstValue::Long(-value)),
        ConstValue::Float(value) => Some(ConstValue::Float(-value)),
        ConstValue::Double(value) => Some(ConstValue::Double(-value)),
        _ => None,
    }
}

#[derive(Clone, Copy)]
enum Number {
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
}

fn numeric(value: &ConstValue) -> Option<Number> {
    match value {
        ConstValue::Int(value) => Some(Number::Int(*value)),
        ConstValue::Long(value) => Some(Number::Long(*value)),
        ConstValue::Float(value) => Some(Number::Float(*value)),
        ConstValue::Double(value) => Some(Number::Double(*value)),
        _ => None,
    }
}

fn rank(value: Number) -> u8 {
    match value {
        Number::Int(_) => 0,
        Number::Long(_) => 1,
        Number::Float(_) => 2,
        Number::Double(_) => 3,
    }
}

fn promote(left: Number, right: Number) -> (Number, Number) {
    if rank(left) >= rank(right) {
        (left, cast(right, rank(left)))
    } else {
        (cast(left, rank(right)), right)
    }
}

fn cast(value: Number, rank: u8) -> Number {
    match (value, rank) {
        (Number::Int(value), 0) => Number::Int(value),
        (Number::Long(value), 1) => Number::Long(value),
        (Number::Float(value), 2) => Number::Float(value),
        (Number::Double(value), 3) => Number::Double(value),
        (Number::Int(value), 1) => Number::Long(i64::from(value)),
        (Number::Int(value), 2) => Number::Float(value as f32),
        (Number::Int(value), _) => Number::Double(f64::from(value)),
        (Number::Long(value), 2) => Number::Float(value as f32),
        (Number::Long(value), _) => Number::Double(value as f64),
        (Number::Float(value), _) => Number::Double(f64::from(value)),
        (value, _) => value,
    }
}

fn eval_int(value: &IntLit) -> Option<ConstValue> {
    let cleaned = value.raw.replace('_', "");
    let lower = cleaned.to_ascii_lowercase();
    let (digits, radix) = if let Some(rest) = lower.strip_prefix("0x") {
        (rest.strip_suffix('l').unwrap_or(rest), 16)
    } else if let Some(rest) = lower.strip_prefix("0b") {
        (rest.strip_suffix('l').unwrap_or(rest), 2)
    } else if let Some(rest) = lower.strip_prefix("0o") {
        (rest.strip_suffix('l').unwrap_or(rest), 8)
    } else {
        let rest = lower.strip_suffix('l').unwrap_or(&lower);
        (rest, 10)
    };
    let number = i64::from_str_radix(digits, radix).ok()?;
    if matches!(value.suffix, Some(NumericSuffix::Long)) {
        return Some(ConstValue::Long(number));
    }
    if number >= i32::MIN as i64 && number <= i32::MAX as i64 {
        Some(ConstValue::Int(number as i32))
    } else {
        Some(ConstValue::Long(number))
    }
}

fn parse_float(raw: &str) -> Option<f64> {
    let lower = raw.replace('_', "").to_ascii_lowercase();
    let digits = lower
        .strip_suffix('f')
        .or_else(|| lower.strip_suffix('d'))
        .unwrap_or(&lower);
    digits.parse::<f64>().ok()
}

fn parse_char(raw: &str) -> Option<char> {
    let inner = raw
        .strip_prefix('\'')
        .and_then(|text| text.strip_suffix('\''))
        .unwrap_or(raw);
    let mut chars = inner.chars();
    let first = chars.next()?;
    if first != '\\' {
        return Some(first);
    }
    match chars.next()? {
        'n' => Some('\n'),
        't' => Some('\t'),
        'r' => Some('\r'),
        '\'' => Some('\''),
        '\\' => Some('\\'),
        '0' => Some('\0'),
        'x' => {
            let digits: String = chars.by_ref().take(2).collect();
            char::from_u32(u32::from_str_radix(&digits, 16).ok()?)
        }
        'u' => {
            let digits: String = chars.by_ref().take(4).collect();
            char::from_u32(u32::from_str_radix(&digits, 16).ok()?)
        }
        _ => None,
    }
}

fn unescape(raw: &str) -> Option<String> {
    let mut result = String::new();
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            result.push(ch);
            continue;
        }
        match chars.next()? {
            'n' => result.push('\n'),
            't' => result.push('\t'),
            'r' => result.push('\r'),
            '"' => result.push('"'),
            '\\' => result.push('\\'),
            '0' => result.push('\0'),
            'x' => {
                let digits: String = chars.by_ref().take(2).collect();
                result.push(char::from_u32(u32::from_str_radix(&digits, 16).ok()?)?);
            }
            'u' => {
                let digits: String = chars.by_ref().take(4).collect();
                result.push(char::from_u32(u32::from_str_radix(&digits, 16).ok()?)?);
            }
            _ => return None,
        }
    }
    Some(result)
}
