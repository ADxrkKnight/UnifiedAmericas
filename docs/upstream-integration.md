# Upstream integration

Three forks of the same engine were compared. This page records what was taken
from each, what was left, and the evidence behind the decision. It is the
answer to "why not merge everything".

## Foundation: Vertex

Vertex was chosen because it is the widest and most current tree:

| | Vertex | Foxhound | HotScarlett |
|---|---:|---:|---:|
| Rust lines (approx.) | 250,000 | 216,000 | 245,000 |
| Engine crates | 11 (incl. `victory-bc`) | 10 | 10 |
| Launcher | Tauri app + CLI | PowerShell/`Launcher.cs` | scripts + panel |
| Docs | architecture, launcher, DLSS, memory audit | findings, DLSS, bug journal | SETUP, changelog, panel |
| Tests | 620+ in `victory-gpu` alone | fewer | fewer |

Its `victory-gpu` has work the other two lack (texture size cap, texstore
prefill, host-written tracking, typed views), so using it as the base means
the other forks' *engine* changes are, in several areas, older than the base.

## Taken from Foxhound

| Item | File | Why it is safe to take |
|---|---|---|
| mimalloc allocator for our Rust code, `VICTORY_ALLOCATOR=system` opt-out | `crates/victory-gpu/src/heap.rs` | self-contained: a `GlobalAlloc` that dispatches to one of two allocators, chosen once at the first allocation. No dependency on Foxhound's GPU internals |

The `copystat` counting allocator in diagnostics builds now wraps this heap
instead of `System`, so both build kinds use the same allocator.

## Taken from HotScarlett

| Item | File | Why it is safe to take |
|---|---|---|
| `shader_cache::key()`: a short translation key so the launcher warms only when the key changes | `crates/victory-gpu/src/shader_cache.rs` | ten lines over the existing `translation()`; no new state |
| The frame-rate patch it shares with Vertex | `crates/victory-loader/src/frame_rate.rs` | **already present** in Vertex, in a superset form (per-site outcome, tests, `VICTORY_TITLE_FPS`); not re-ported |

HotScarlett's 2026-11-29 update (`b572828..b108ddd`, 23 commits) was inspected
in full. Its frame-clock changes (`frame.rs`) are also already in Vertex, which
additionally has the late-wait optimisation; its borderless fullscreen is
already in Vertex's `lifecycle.rs` (F11 / Alt+Enter).

## Not taken, and why

| Item | Source | Reason |
|---|---|---|
| DLSS Frame Generation / Streamline (`streamline.rs`, 3,258 lines) | Foxhound | wired into Foxhound's `host.rs`, `queue.rs` and `draw.rs`; those differ substantially from Vertex's. Porting means porting that fork's submission internals, which cannot be validated without a title run. Vertex already has DLSS Super Resolution (`dlss.rs`) |
| Texture block packing, `VICTORY_TEXTURE_BLOCK_MB`, `VICTORY_POOL_PACK` | Foxhound | its `pool.rs`/`resource.rs` are an **older** base: Vertex's `resource.rs` already has the size cap, texstore prefill and host-written marks that Foxhound lacks. A wholesale swap would regress |
| `VICTORY_ALLOCATOR_TRIM`, `VICTORY_BUDGET_PACK` | HotScarlett (`4ba8fff`) | implemented against HotScarlett's list/prelude lifetime code; Vertex's equivalents differ. Unverified in a title run, and the RAM audit found no confirmed leak to justify the risk |
| `precompiled.rs` compute pipeline method (`0x218`) | HotScarlett | depends on that fork's device/pipeline wiring; off by default there too |
| Diagnostics meters (`drawmeter`, `lockmeter`, `nanmeter`, …) | HotScarlett | overlap Vertex's `copystat`/`fps` counters; adding a second set would be duplicate instrumentation |

## Dependency and version changes

- No external dependency changed: the workspace dependencies are Vertex's, plus
  `mimalloc = "=0.1.48"` (MIT) for the allocator port. `Cargo.lock` gains that
  crate and its `libmimalloc-sys` build dependency.
- The workspace version is `0.2.0` (Vertex was `0.1.0`), matching HotScarlett's
  release numbering for a feature-level update.
- `rust-toolchain.toml` is unchanged (`1.98.1`); the build was verified with
  the installed stable toolchain as well.

## Attribution

All three trees are GPL-3.0-or-later and share the VIctory lineage. Files taken
from a fork say so in their module comment, with the repository and the reason.
`docs/credits.md` keeps the upstream contributor list.
