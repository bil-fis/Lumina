use std::cmp::Ordering;
use std::rc::Rc;

use lumina_lir::{Constant, Op, VerifiedChunk};

use crate::error::RuntimeError;
use crate::value::Value;

/// Executes verified LIR chunks.
pub struct Interpreter;

impl Interpreter {
    /// Creates a new interpreter.
    pub fn new() -> Self {
        Self
    }

    /// Executes `chunk` with `args` and returns its result value.
    pub fn execute(
        &mut self,
        chunk: &VerifiedChunk,
        mut args: Vec<Value>,
    ) -> Result<Value, RuntimeError> {
        let mut stack: Vec<Value> = Vec::with_capacity(chunk.max_stack as usize);
        let mut locals: Vec<Value> = vec![Value::Null; chunk.locals.len()];
        let mut pc: usize = 0;
        let capacity = chunk.max_stack as usize;

        loop {
            let op = chunk
                .ops
                .get(pc)
                .ok_or(RuntimeError::InvalidPc(pc))?
                .clone();
            match op {
                Op::PushInt(value) => push(&mut stack, Value::Int(value), capacity)?,
                Op::PushLong(value) => push(&mut stack, Value::Long(value), capacity)?,
                Op::PushFloat(value) => push(&mut stack, Value::Float(value), capacity)?,
                Op::PushDouble(value) => push(&mut stack, Value::Double(value), capacity)?,
                Op::PushString(index) => {
                    let constant = chunk
                        .constants
                        .get(index as usize)
                        .ok_or(RuntimeError::InvalidConstant(index))?;
                    let Constant::String(text) = constant else {
                        return Err(RuntimeError::InvalidConstant(index));
                    };
                    push(
                        &mut stack,
                        Value::String(Rc::<str>::from(text.as_str())),
                        capacity,
                    )?;
                }
                Op::PushChar(value) => push(&mut stack, Value::Char(value), capacity)?,
                Op::PushBool(value) => push(&mut stack, Value::Bool(value), capacity)?,
                Op::PushNull => push(&mut stack, Value::Null, capacity)?,
                Op::LoadLocal(index) => {
                    let value = locals
                        .get(index as usize)
                        .ok_or(RuntimeError::InvalidLocal(index))?
                        .clone();
                    push(&mut stack, value, capacity)?;
                }
                Op::StoreLocal(index) => {
                    let value = pop(&mut stack)?;
                    let slot = locals
                        .get_mut(index as usize)
                        .ok_or(RuntimeError::InvalidLocal(index))?;
                    *slot = value;
                }
                Op::LoadArg(index) => {
                    let value = args
                        .get(index as usize)
                        .ok_or(RuntimeError::InvalidArg(index))?
                        .clone();
                    push(&mut stack, value, capacity)?;
                }
                Op::StoreArg(index) => {
                    let value = pop(&mut stack)?;
                    let slot = args
                        .get_mut(index as usize)
                        .ok_or(RuntimeError::InvalidArg(index))?;
                    *slot = value;
                }
                Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Rem => {
                    let b = pop(&mut stack)?;
                    let a = pop(&mut stack)?;
                    let result = numeric_binary(a, b, &op, pc)?;
                    push(&mut stack, result, capacity)?;
                }
                Op::Neg => {
                    let value = pop(&mut stack)?;
                    let result = match value {
                        Value::Int(number) => Value::Int(-number),
                        Value::Long(number) => Value::Long(-number),
                        Value::Float(number) => Value::Float(-number),
                        Value::Double(number) => Value::Double(-number),
                        _ => return Err(type_mismatch("number", &value, pc)),
                    };
                    push(&mut stack, result, capacity)?;
                }
                Op::Eq | Op::Ne | Op::Lt | Op::Gt | Op::Le | Op::Ge => {
                    let b = pop(&mut stack)?;
                    let a = pop(&mut stack)?;
                    let result = compare(&a, &b, &op, pc)?;
                    push(&mut stack, Value::Bool(result), capacity)?;
                }
                Op::And | Op::Or => {
                    let b = expect_bool(pop(&mut stack)?, pc)?;
                    let a = expect_bool(pop(&mut stack)?, pc)?;
                    let result = match op {
                        Op::And => a && b,
                        Op::Or => a || b,
                        _ => unreachable!(),
                    };
                    push(&mut stack, Value::Bool(result), capacity)?;
                }
                Op::Not => {
                    let value = expect_bool(pop(&mut stack)?, pc)?;
                    push(&mut stack, Value::Bool(!value), capacity)?;
                }
                Op::BitAnd | Op::BitOr | Op::BitXor => {
                    let b = pop(&mut stack)?;
                    let a = pop(&mut stack)?;
                    let result = bitwise_binary(a, b, &op, pc)?;
                    push(&mut stack, result, capacity)?;
                }
                Op::Shl | Op::Shr => {
                    let amount = pop(&mut stack)?;
                    let value = pop(&mut stack)?;
                    let result = shift(value, amount, &op, pc)?;
                    push(&mut stack, result, capacity)?;
                }
                Op::BitNot => {
                    let value = pop(&mut stack)?;
                    let result = match value {
                        Value::Int(number) => Value::Int(!number),
                        Value::Long(number) => Value::Long(!number),
                        Value::Bool(value) => Value::Bool(!value),
                        _ => return Err(type_mismatch("integer or bool", &value, pc)),
                    };
                    push(&mut stack, result, capacity)?;
                }
                Op::Jump(target) => {
                    pc = target as usize;
                    continue;
                }
                Op::JumpIfTrue(target) => {
                    let value = expect_bool(pop(&mut stack)?, pc)?;
                    if value {
                        pc = target as usize;
                        continue;
                    }
                }
                Op::JumpIfFalse(target) => {
                    let value = expect_bool(pop(&mut stack)?, pc)?;
                    if !value {
                        pc = target as usize;
                        continue;
                    }
                }
                Op::JumpIfNull(target) => {
                    let value = pop(&mut stack)?;
                    if value.is_null() {
                        pc = target as usize;
                        continue;
                    }
                }
                Op::Switch(targets) => {
                    let value = pop(&mut stack)?;
                    if let Value::Int(index) = value {
                        if index >= 0 && (index as usize) < targets.len() {
                            pc = targets[index as usize] as usize;
                            continue;
                        }
                    }
                }
                Op::Pop => {
                    pop(&mut stack)?;
                }
                Op::Dup => {
                    let value = stack.last().ok_or(RuntimeError::StackUnderflow)?.clone();
                    push(&mut stack, value, capacity)?;
                }
                Op::Swap => {
                    let a = pop(&mut stack)?;
                    let b = pop(&mut stack)?;
                    push(&mut stack, a, capacity)?;
                    push(&mut stack, b, capacity)?;
                }
                Op::RetVoid => return Ok(Value::Null),
                Op::RetValue => return pop(&mut stack),
                Op::Nop => {}
            }
            pc += 1;
        }
    }
}

impl Default for Interpreter {
    fn default() -> Self {
        Self::new()
    }
}

fn push(stack: &mut Vec<Value>, value: Value, capacity: usize) -> Result<(), RuntimeError> {
    if stack.len() >= capacity {
        return Err(RuntimeError::StackOverflow);
    }
    stack.push(value);
    Ok(())
}

fn pop(stack: &mut Vec<Value>) -> Result<Value, RuntimeError> {
    stack.pop().ok_or(RuntimeError::StackUnderflow)
}

fn type_mismatch(expected: &'static str, value: &Value, pc: usize) -> RuntimeError {
    RuntimeError::TypeMismatch {
        expected,
        got: value.type_name(),
        pc,
    }
}

fn expect_bool(value: Value, pc: usize) -> Result<bool, RuntimeError> {
    match value {
        Value::Bool(value) => Ok(value),
        other => Err(type_mismatch("bool", &other, pc)),
    }
}

#[derive(Clone, Copy)]
enum Number {
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
}

impl Number {
    fn rank(self) -> u8 {
        match self {
            Number::Int(_) => 0,
            Number::Long(_) => 1,
            Number::Float(_) => 2,
            Number::Double(_) => 3,
        }
    }

    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Int(number) => Some(Number::Int(*number)),
            Value::Long(number) => Some(Number::Long(*number)),
            Value::Float(number) => Some(Number::Float(*number)),
            Value::Double(number) => Some(Number::Double(*number)),
            _ => None,
        }
    }

    fn into_value(self) -> Value {
        match self {
            Number::Int(number) => Value::Int(number),
            Number::Long(number) => Value::Long(number),
            Number::Float(number) => Value::Float(number),
            Number::Double(number) => Value::Double(number),
        }
    }

    fn promote(self, other: Self) -> (Self, Self) {
        if self.rank() >= other.rank() {
            (self, other.cast_to(self.rank()))
        } else {
            (self.cast_to(other.rank()), other)
        }
    }

    fn cast_to(self, rank: u8) -> Self {
        match (self, rank) {
            (Number::Int(number), 0) => Number::Int(number),
            (Number::Long(number), 1) => Number::Long(number),
            (Number::Float(number), 2) => Number::Float(number),
            (Number::Double(number), 3) => Number::Double(number),
            (Number::Int(number), 1) => Number::Long(i64::from(number)),
            (Number::Int(number), 2) => Number::Float(number as f32),
            (Number::Int(number), _) => Number::Double(f64::from(number)),
            (Number::Long(number), 2) => Number::Float(number as f32),
            (Number::Long(number), _) => Number::Double(number as f64),
            (Number::Float(number), _) => Number::Double(f64::from(number)),
            (value, _) => value,
        }
    }
}

fn numeric_binary(a: Value, b: Value, op: &Op, pc: usize) -> Result<Value, RuntimeError> {
    if matches!(op, &Op::Add) {
        if let (Value::String(left), Value::String(right)) = (&a, &b) {
            return Ok(Value::String(Rc::<str>::from(format!("{left}{right}"))));
        }
    }
    let left = Number::from_value(&a).ok_or_else(|| type_mismatch("number", &a, pc))?;
    let right = Number::from_value(&b).ok_or_else(|| type_mismatch("number", &b, pc))?;
    let (left, right) = left.promote(right);
    let result = match (op, left, right) {
        (&Op::Add, Number::Int(a), Number::Int(b)) => Number::Int(a.wrapping_add(b)),
        (&Op::Sub, Number::Int(a), Number::Int(b)) => Number::Int(a.wrapping_sub(b)),
        (&Op::Mul, Number::Int(a), Number::Int(b)) => Number::Int(a.wrapping_mul(b)),
        (&Op::Div, Number::Int(_), Number::Int(0)) => return Err(RuntimeError::DivisionByZero),
        (&Op::Div, Number::Int(a), Number::Int(b)) => Number::Int(a / b),
        (&Op::Rem, Number::Int(_), Number::Int(0)) => return Err(RuntimeError::DivisionByZero),
        (&Op::Rem, Number::Int(a), Number::Int(b)) => Number::Int(a % b),
        (&Op::Add, Number::Long(a), Number::Long(b)) => Number::Long(a.wrapping_add(b)),
        (&Op::Sub, Number::Long(a), Number::Long(b)) => Number::Long(a.wrapping_sub(b)),
        (&Op::Mul, Number::Long(a), Number::Long(b)) => Number::Long(a.wrapping_mul(b)),
        (&Op::Div, Number::Long(_), Number::Long(0)) => return Err(RuntimeError::DivisionByZero),
        (&Op::Div, Number::Long(a), Number::Long(b)) => Number::Long(a / b),
        (&Op::Rem, Number::Long(_), Number::Long(0)) => return Err(RuntimeError::DivisionByZero),
        (&Op::Rem, Number::Long(a), Number::Long(b)) => Number::Long(a % b),
        (&Op::Add, Number::Float(a), Number::Float(b)) => Number::Float(a + b),
        (&Op::Sub, Number::Float(a), Number::Float(b)) => Number::Float(a - b),
        (&Op::Mul, Number::Float(a), Number::Float(b)) => Number::Float(a * b),
        (&Op::Div, Number::Float(a), Number::Float(b)) => Number::Float(a / b),
        (&Op::Rem, Number::Float(a), Number::Float(b)) => Number::Float(a % b),
        (&Op::Add, Number::Double(a), Number::Double(b)) => Number::Double(a + b),
        (&Op::Sub, Number::Double(a), Number::Double(b)) => Number::Double(a - b),
        (&Op::Mul, Number::Double(a), Number::Double(b)) => Number::Double(a * b),
        (&Op::Div, Number::Double(a), Number::Double(b)) => Number::Double(a / b),
        (&Op::Rem, Number::Double(a), Number::Double(b)) => Number::Double(a % b),
        _ => return Err(RuntimeError::Unimplemented(op.name(), pc)),
    };
    Ok(result.into_value())
}

fn compare(a: &Value, b: &Value, op: &Op, pc: usize) -> Result<bool, RuntimeError> {
    if matches!(op, &Op::Eq | &Op::Ne) {
        let equal = values_equal(a, b);
        return Ok(if matches!(op, &Op::Eq) { equal } else { !equal });
    }
    if let (Some(left), Some(right)) = (Number::from_value(a), Number::from_value(b)) {
        let (left, right) = left.promote(right);
        let ordering = match (left, right) {
            (Number::Int(a), Number::Int(b)) => a.partial_cmp(&b),
            (Number::Long(a), Number::Long(b)) => a.partial_cmp(&b),
            (Number::Float(a), Number::Float(b)) => a.partial_cmp(&b),
            (Number::Double(a), Number::Double(b)) => a.partial_cmp(&b),
            _ => None,
        };
        return Ok(ordering.is_some_and(|ordering| compare_ordering(ordering, op)));
    }
    if let (Value::String(left), Value::String(right)) = (a, b) {
        let ordering = left.as_ref().cmp(right.as_ref());
        return Ok(compare_ordering(ordering, op));
    }
    Err(type_mismatch("comparable", a, pc))
}

fn compare_ordering(ordering: Ordering, op: &Op) -> bool {
    match *op {
        Op::Lt => ordering == Ordering::Less,
        Op::Gt => ordering == Ordering::Greater,
        Op::Le => ordering != Ordering::Greater,
        Op::Ge => ordering != Ordering::Less,
        _ => false,
    }
}

fn values_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(a), Value::Bool(b)) => a == b,
        (Value::Int(a), Value::Int(b)) => a == b,
        (Value::Long(a), Value::Long(b)) => a == b,
        (Value::Float(a), Value::Float(b)) => a == b,
        (Value::Double(a), Value::Double(b)) => a == b,
        (Value::Char(a), Value::Char(b)) => a == b,
        (Value::String(a), Value::String(b)) => a == b,
        _ => false,
    }
}

fn bitwise_binary(a: Value, b: Value, op: &Op, pc: usize) -> Result<Value, RuntimeError> {
    match (a, b) {
        (Value::Int(a), Value::Int(b)) => Ok(Value::Int(match *op {
            Op::BitAnd => a & b,
            Op::BitOr => a | b,
            Op::BitXor => a ^ b,
            _ => return Err(RuntimeError::Unimplemented(op.name(), pc)),
        })),
        (Value::Long(a), Value::Long(b)) => Ok(Value::Long(match *op {
            Op::BitAnd => a & b,
            Op::BitOr => a | b,
            Op::BitXor => a ^ b,
            _ => return Err(RuntimeError::Unimplemented(op.name(), pc)),
        })),
        (Value::Bool(a), Value::Bool(b)) => Ok(Value::Bool(match *op {
            Op::BitAnd => a & b,
            Op::BitOr => a | b,
            Op::BitXor => a ^ b,
            _ => return Err(RuntimeError::Unimplemented(op.name(), pc)),
        })),
        (first, _) => Err(type_mismatch("integer or bool", &first, pc)),
    }
}

fn shift(value: Value, amount: Value, op: &Op, pc: usize) -> Result<Value, RuntimeError> {
    let count = match amount {
        Value::Int(number) => number as u32,
        Value::Long(number) => number as u32,
        other => return Err(type_mismatch("integer", &other, pc)),
    };
    match value {
        Value::Int(number) => Ok(Value::Int(if matches!(op, &Op::Shl) {
            number.wrapping_shl(count)
        } else {
            number.wrapping_shr(count)
        })),
        Value::Long(number) => Ok(Value::Long(if matches!(op, &Op::Shl) {
            number.wrapping_shl(count)
        } else {
            number.wrapping_shr(count)
        })),
        other => Err(type_mismatch("integer", &other, pc)),
    }
}
