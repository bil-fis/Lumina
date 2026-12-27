//! Native pseudo-random number generation (`System.Random`).

use std::cell::Cell;
use std::time::{SystemTime, UNIX_EPOCH};

use lumina_runtime::{Interpreter, RuntimeError, Value};

thread_local! {
    /// Xorshift64 state, seeded from the system clock on first use.
    static STATE: Cell<u64> = Cell::new(seed());
}

fn seed() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0x9e37_79b9_7f4a_7c15, |duration| duration.as_nanos() as u64);
    let value = nanos ^ (std::process::id() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    if value == 0 {
        0x9e37_79b9_7f4a_7c15
    } else {
        value
    }
}

/// Advances the xorshift state and returns the next random u64.
fn next_u64() -> u64 {
    STATE.with(|state| {
        let mut value = state.get();
        value ^= value << 13;
        value ^= value >> 7;
        value ^= value << 17;
        state.set(value);
        value
    })
}

/// Returns a pseudo-random integer in `[min, max)`.
pub fn host_random_next(args: &[Value], _: &mut Interpreter) -> Result<Value, RuntimeError> {
    let min = args.first().ok_or(RuntimeError::StackUnderflow)?.as_int()?;
    let max = args.get(1).ok_or(RuntimeError::StackUnderflow)?.as_int()?;
    if max <= min {
        return Err(RuntimeError::Unimplemented(
            "Random.Next: max must be greater than min",
            0,
        ));
    }
    let span = (max as i64) - (min as i64);
    let value = min as i64 + (next_u64() % span as u64) as i64;
    Ok(Value::Int(value as i32))
}
