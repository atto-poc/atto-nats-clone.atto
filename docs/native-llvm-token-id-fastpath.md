# Native LLVM prevalidated subject token-ID scalar smoke (P22)

The canonical guest `tests/guest/native_llvm_pretokenized_token_ids.atto`
is native Atto source for a **strictly bounded, three-token scalar-only test**.
Positive numeric IDs represent trusted, prevalidated and interned literal
subject tokens; `-1` models `*` and `-2` models a terminal `>`.
It performs 256 loops over positive/negative match cases and returns 42
if all checks pass. It does not tokenize strings, validate NATS wire bytes,
own actor state, authorize delivery, parse CONNECT, deliver MSG or implement
the live broker. Never accept a client-provided integer as an authenticated
NATS subscription, session or authorization capability.

This narrow test is useful where an existing authorized historical LLVM
compiler snapshot can execute i64/bool/loop guest sources but does not have
the String/Array runtime needed for PR #21's real pretokenized String kernel.

Exact canonical Atto Git blob:
`98c2a04516e0fad340ada166d05d68ee8962856d`.
The first line is `use namespace guest;`; current LLVM frontend cannot
execute this syntax on a source body. A test carrier may strip that exact
first-line header after verifying the Git blob, MUST report normalization,
and must leave the entire executable body byte-exact. This is **not**
verbatim namespace or full NATS source parity.

An executed gate must verify an unchanged preprovisioned private LLVM
compiler snapshot, actually build the real C++/LLVM compiler with LLVM
libraries, emit valid IR from this Atto body, Clang-compile O0/O2, run
the resulting machine-code binaries and observe exit status 42 twice.
Source-only GitHub Actions, Rust or a host C++ matcher do not count.

Even a green native scalar gate does **NOT** satisfy
[PR #21](https://github.com/atto-poc/atto-nats-clone.atto/pull/21)'s String/Array
kernel AOT test, current LLVM main source verification, actor-owned
subscription-state lowering, or two-client NATS performance.

Do not transfer any new private LLVM compiler source to a carrier without
required protected source-list approval and independent security review.
