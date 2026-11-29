# Contributing

This is a fork of Vertex (GPL-3.0-or-later) with work from Foxhound and
HotScarlett. Contributions are welcome under the same licence.

## Before you start

- Read [docs/asset-policy.md](docs/asset-policy.md). **No game-derived data,
  keys or vendor binaries may be committed.** `cargo xtask policy` checks what
  git tracks, and the runtime refuses to write derived data inside the tree.
- Read [docs/architecture.md](docs/architecture.md) for which crate owns what.
- Do not add a dependency unless the standard library and the existing set
  cannot do the job. Say in the PR why it is needed.

## Building and testing

```powershell
cargo fmt --all
cargo clippy --workspace --all-targets
cargo test --workspace --lib
cargo xtask policy
cargo build --release -p victory
```

The pinned toolchain is in `rust-toolchain.toml`. A diagnostics build is
`cargo build --profile diag -p victory --features diagnostics`.

## Changing something that affects timing or memory

1. State the hypothesis and the metric it should move.
2. Measure before, with the same save, route, camera, cache state and profile
   (`dist` for comparisons, never `release` against `dist`).
3. Change one thing.
4. Measure after, repeat at least three times, and report the distribution,
   not the best run.
5. If a number did not move, say so. "No measurable effect" is a valid result
   and a useful one.

`victory-bench` is the tool: `dump` for a frametime CSV, `watch` for a
process's memory and CPU, `cache` for cache budgets. See
[docs/benchmarking.md](docs/benchmarking.md).

Do not claim a leak or a saving without matched checkpoints: the upstream
memory audit ([docs/memory-audit-findings.md](docs/memory-audit-findings.md))
sets the standard this project holds itself to.

## Code style

- `rustfmt` defaults (`rustfmt.toml`).
- Comments explain *why*, in the voice of the surrounding code.
- Unsafe blocks need a `SAFETY:` comment even where the workspace lint allows
  omitting one.
- New public items get a doc comment; new logic gets a test at the level it
  lives.

## Commits

One logical change per commit, with the measurement that justifies it in the
message when it changes behaviour. Attribution for ported code goes in the
module comment and in `docs/upstream-integration.md`.
