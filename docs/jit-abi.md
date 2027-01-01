# Lumina JIT ABI

This document specifies the calling convention and runtime integration points
for the future Lumina JIT backend. Everything here is a design contract for
JIT tier-up; the interpreter currently ignores `MethodHandle::tier`,
`MethodHandle::jit_fn_ptr`, `Chunk::safepoints` and `Chunk::stack_maps`.

## Calling Convention

Lumina JIT code follows the platform's native C calling convention:

- Windows x64: Microsoft x64 calling convention
- Linux x64: System V AMD64 ABI

`[UnmanagedCallersOnly]`-style entry points use `Cdecl` on the managed side of
the CLR bridge (see `crates/lumina-runtime/src/clr/bridge/`).

## Method Signature

```
fn method(args: *mut Value, n_args: u32, ret: *mut Value) -> i32
```

- `args`: pointer to argument array (length `n_args`)
- `n_args`: number of arguments
- `ret`: pointer to return value (output)
- returns: 0 = success, 1 = exception thrown

## Stack Frame Layout

```
+------------------+  <- high address
|  saved registers  |
+------------------+
|  local slots      |  <- StackMap.live_slots
+------------------+
|  evaluation stack |
+------------------+  <- stack pointer
```

## Safepoints

At each safepoint (`Chunk::safepoints`, kinds `Call`, `Allocation`,
`LoopBackEdge`), the JIT must:

1. Spill all live references to stack (per the aligned `Chunk::stack_maps` entry)
2. Call `lumina_gc_safepoint()` (runtime function)
3. Reload references after return

## Tiered Compilation

- Tier 0: baseline JIT (fast compile, no optimization)
- Tier 1: optimizing JIT (after `call_count > TIER_UP_THRESHOLD`)
- OSR: on-stack replacement for hot loops (loop back edges are safepoints)

`Interpreter::record_call` maintains `call_count` per flat method index;
`Interpreter::tier_up` is the reserved hook that will compile a chunk, fill
`MethodHandle::jit_fn_ptr` and advance `tier`.

## Calling Runtime Functions

JIT code calls runtime functions via the `LuminaRuntimeApi` function pointer
table (loaded from `luminart.dll`).

Common runtime functions:

- `lumina_gc_alloc(size) -> ptr`
- `lumina_gc_safepoint()`
- `lumina_throw(exception)`
- `lumina_string_concat(a, b) -> string`

## IR

LIR is a stack-based IR, not SSA. JIT compilation lowers each chunk to
Cranelift IR (SSA with phi nodes) per function; the operand stack becomes
Cranelift `Value`s and control flow maps to Cranelift blocks using the
chunk's branch targets.
