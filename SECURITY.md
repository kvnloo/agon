# Security Policy

## Scope

Agon is an in-process simulation library with a C-ABI FFI layer (`crates/agon/src/ffi.rs` and `crates/agon/include/agon.h`). Security-sensitive issues include:
- Memory-safety bugs (null-pointer dereferences, out-of-bounds reads/writes, use-after-free) across the `unsafe` C-ABI FFI boundary.
- Deterministic panics or infinite loops reachable from untrusted inputs (e.g., adversarial multiplayer inputs in GGPO rollback sessions).
- Supply-chain issues in verification scripts or pinned toolchain digests (`proofs/bend/toolchain.lock`).

## Reporting a Vulnerability

**Do not open a public GitHub issue for security vulnerabilities.**

Please use **GitHub Private Vulnerability Reporting** (`Security` -> `Advisories` -> `Report a vulnerability` on `kvnloo/agon`). Include:
- Affected file(s) and function/symbol name
- Minimal reproduction input or test case
- Impact assessment (crash, UB, desync, or memory corruption)

We aim to acknowledge reports within 48 hours and publish a fix and advisory promptly.
