# Enforcement Signals — `frozen-duckdb`

- **Repository:** `/Users/sac/frozen-duckdb`
- **HEAD:** `56fe4015f71ce75f61d7c264a1aff047f99a638b` (commit date `2026-12-08`)
- **Crate version:** `2.0.4` (MIT, Rust `1.88+`, DuckDB `v2.0.0` LTS pin `d54cbbe3df17e8e5ce68312f483b4155836112aa`)
- **Standing:** `BUILD_BROKEN`
- **Structured companion:** [signals.json](signals.json)

This document catalogs code-grounded enforcement mechanisms, negative-mutation courts, and explicit limits inspected directly in `/Users/sac/frozen-duckdb`. No commit or push was run while generating this snapshot. Standing uses canonical terms only (`UNKNOWN`, `PARTIAL_ALIVE`, `ALIVE`, `BLOCKED`, `BUILD_BROKEN`, `UNSUPPORTED`, `REFUSED`); `ALIVE` requires observed green exact-head CI. At `HEAD` `56fe4015`, no observed green exact-head CI exists, `docs/sjira/v2.0.4/RECEIPT.md:106` binds `ee7bef1`, and `cargo test --test query_receipt --no-run --locked --offline` exited `101` (`BLOCKED` on missing local `avec-arrow` path at `crates/frozen-duckdb/Cargo.toml:83`).

## Positioning Summary

`frozen-duckdb` is a drop-in replacement for `duckdb` (`duckdb-rs`) that links a pinned, cached DuckDB `v2.0.0` engine through `frozen-duckdb-builder` and `frozen-duckdb-sys` (`links = "duckdb"`). Beyond build-time caching, the repository implements explicit fail-closed boundaries around native symbol exports, cache integrity, table mutation preconditions, memory ceilings, WAL crash recovery, query receipts, and release provenance.

Repository standing is `BUILD_BROKEN` rather than `PARTIAL_ALIVE` or `ALIVE` because `cargo test --test query_receipt --no-run --locked --offline` exits `101` on the missing local `avec-arrow` path at `crates/frozen-duckdb/Cargo.toml:83` (no `67c0ec1` checkout exists in `/Users/sac/.cargo/git/checkouts/avec-e65d6b6a749ee8f4/`, and commit `67c0ec1` is absent from `/Users/sac/.cargo/git/db/avec-e65d6b6a749ee8f4` and `/Users/sac/avec`). Additional limits:

- No `v2.0.0`-tagged GitHub Release asset (`libduckdb_{arm64,x86_64}.{dylib,so}`) exists yet; cache misses fall back to compiling pinned DuckDB `v2.0.0` locally.
- `crates/frozen-duckdb/Cargo.toml` references `avec-arrow` via an absolute local path (`/Users/sac/.cargo/git/checkouts/...`), and `.cargo/config.toml` sets `RUSTC_WRAPPER = "sccache"`.
- `wasm32-wasip1` staging rebuild for `v2.0.0` is deferred, browser OPFS is out of scope, KD-02 (`flock` HTTP 404) and KD-08 (missing upstream allocator stats) remain open, and `HEAD` `56fe401` is a README update past the `ee7bef1` publish-gate receipt.

## Signal Inventory

| ID | Signal | Standing | Enforcement Boundary |
|---|---|---|---|
| `SIG-01` | C-ABI Export Fence (KD-01) | `PARTIAL_ALIVE` | macOS Mach-O dylib symbol table at build/cache persist |
| `SIG-02` | Cache Poison-State Refusal & Atomic Staging | `PARTIAL_ALIVE` | Builder cache hit admission and concurrent staging |
| `SIG-03` | Two-Phase Optimistic Precondition Guard | `PARTIAL_ALIVE` | Pre-DML table-state hash check (`STALE_PRECONDITION_REFUSED`) |
| `SIG-04` | Detached BLAKE3 Query-Receipt Manifest & Tamper Court | `PARTIAL_ALIVE` | Test/court receipt verification over bytes on disk |
| `SIG-05` | Monotonic Ingress Gate & Forensic LAG Sweep | `PARTIAL_ALIVE` | Row-local SQL `CHECK` constraint plus post-hoc sweep |
| `SIG-06` | Memory-Ceiling Graceful Abort & Cgroup Court | `PARTIAL_ALIVE` | DuckDB `memory_limit` + spill fence; Docker cgroup limit |
| `SIG-07` | Crash-Chaos WAL Recovery Court (GATE-V-02) | `PARTIAL_ALIVE` | `kill -9` during open write transaction |
| `SIG-08` | Release Provenance Chain, Pin Attestation & Publish Gate | `PARTIAL_ALIVE` | Pre-publish gates, BLAKE3 chain replay, header pin diff |
| `SIG-09` | Public-API Panic Refusal, Host-Range VFS & Arrow C ABI Bridge | `PARTIAL_ALIVE` | Rust/FFI input boundaries, `vtab` range reads, `avec-arrow` export |
| `SIG-10` | WASM Archive Magic Gate, Profile Ceilings & ABI Receipt Court | `PARTIAL_ALIVE` | Archive magic check, size ceilings, WASI stubs, ABI tamper shims |

## Signal Details

### SIG-01 — C-ABI Export Fence (KD-01) (`PARTIAL_ALIVE`)

- **Mechanism:** `fence_exports_for` in `crates/frozen-duckdb-builder/src/lib.rs` replays CMake's `src/CMakeFiles/duckdb.dir/link.txt` on macOS with `-Wl,-exported_symbols_list` formed by intersecting the committed 1,177-symbol allowlist (`crates/frozen-duckdb-builder/export_fence/exports.list`) with symbols defined by the link inputs. It ad-hoc codesigns the relinked dylib and runs a post-relink `nm -gU` census before copying into the cache.
- **Refusal behavior:** Refuses to persist any relinked dylib where `mangled_cxx != 0`. `scripts/doctor/checks/bin_audit.sh` exits `1` on mangled `__Z*` exports or stripped size above `57671680` bytes (55.0 MiB).
- **Witnessed evidence:** `docs/sjira/v2.0.4/RECEIPT.md` records `1,176` `_duckdb_*` `T` exports and `0` C++-mangled exports on the staged v2.0.4 macOS arm64 dylib (`63,171,360` B), down from `27,682` mangled exports in the unfenced upstream dev build.
- **Limit:** macOS Mach-O only. Linux ELF has no Mach-O export trie; `fence_exports_for` logs a typed skip and returns `Ok(())`.
- **Evidence paths:** `crates/frozen-duckdb-builder/src/lib.rs`, `crates/frozen-duckdb-builder/export_fence/exports.list`, `crates/frozen-duckdb-builder/export_fence/README.md`, `scripts/doctor/checks/bin_audit.sh`, `scripts/doctor/export_fence.sh`, `docs/sjira/v2.0.0/receipts/X1r-kd01-fence.md`, `docs/sjira/v2.0.4/RECEIPT.md`.

### SIG-02 — Cache Poison-State Refusal & Atomic Staging (`PARTIAL_ALIVE`)

- **Mechanism:** `accept_cached_entry` validates byte-exact `ENGINE_VERSION` marker contents on a regular file (using `symlink_metadata` so symlinks and directories are rejected before reading), compares the `.size` sidecar against actual binary length, and runs `verify_library_slice_for`. Staging writes through temp siblings and renames (`atomic_write_bytes` / `atomic_copy`) under a PID-liveness `BuildLock` (`.build-lock`).
- **Refusal behavior:** `poison_state_refuse` writes `POISON_STATE_REFUSED: <cache path> (<invariant>)` to stderr and exits `1` (instead of silently restaging). `truncated-dylib` removes the untrusted binary and sidecar before aborting.
- **Witnessed evidence:** `crates/frozen-duckdb-builder/tests/poison_state_exit.rs` spawns child processes running real `ensure_binary` against four seeded poison scenarios (`foreign-marker`, `truncated-dylib`, `missing-marker`, `symlinked-marker`) and asserts exit `1` plus typed stderr.
- **Limit:** Downgraded from unbacked `ALIVE`: no observed green exact-head CI exists at `56fe4015` (`ALIVE` requires exact-head CI), `docs/sjira/v2.0.4/RECEIPT.md:106` binds `ee7bef1`, and `cargo test --test query_receipt --no-run --locked --offline` exited `101` (`BLOCKED` on missing local `avec-arrow` path at `crates/frozen-duckdb/Cargo.toml:83`). Checks local structural integrity rather than verifying cache bytes against a remote cryptographic signature. On Linux without `readelf` or `patchelf`, `DT_SONAME` stamping warns and skips, requiring `LD_LIBRARY_PATH`.
- **Evidence paths:** `crates/frozen-duckdb-builder/src/lib.rs`, `crates/frozen-duckdb-builder/tests/poison_state_exit.rs`, `docs/sjira/v2.0.0/receipts/ADV9-rpath.md`.

### SIG-03 — Two-Phase Optimistic Precondition Guard (`PARTIAL_ALIVE`)

- **Mechanism:** `PreconditionGuard::analyze` computes an inline FIPS 180-4 SHA-256 hash over a canonical `ORDER BY ALL` rendering of a table. `execute_if_unchanged` and `execute_two_phase` (extracting `/* PRECONDITION:<hex> */` from mutation SQL) re-hash immediately before executing DML.
- **Refusal behavior:** Returns `PreconditionError::Stale` displaying `STALE_PRECONDITION_REFUSED: expected <hash4>, got <hash4>` before execution; rejects table names outside `[A-Za-z0-9_]`.
- **Witnessed evidence:** `crates/frozen-duckdb/tests/precondition_guard.rs` verifies refusal after out-of-band mutation, clean execution post-hash match, embedded-comment two-phase abort/apply, restore byte-exactness, and FIPS 180-4 known-answer vectors.
- **Limit:** Downgraded from unbacked `ALIVE`: no observed green exact-head CI exists at `56fe4015` (`ALIVE` requires exact-head CI), `docs/sjira/v2.0.4/RECEIPT.md:106` binds `ee7bef1`, and `cargo test --test query_receipt --no-run --locked --offline` exited `101` (`BLOCKED` on missing local `avec-arrow` path at `crates/frozen-duckdb/Cargo.toml:83`). Full-table scan check-then-execute without an atomic cross-connection lock; table identifiers restricted to ASCII alphanumeric plus underscore.
- **Evidence paths:** `crates/frozen-duckdb/src/duckdb/precondition.rs`, `crates/frozen-duckdb/tests/precondition_guard.rs`.

### SIG-04 — Detached BLAKE3 Query-Receipt Manifest & Tamper Court (`PARTIAL_ALIVE`)

- **Mechanism:** Frames `(sql_text, input_hash, output_row_count, output_first_vector_bytes)` with length prefixes, hashes via `b3sum` CLI into `fdv.query-receipt/v1` JSON records, and writes `MANIFEST.b3`. Verification recomputes every digest from disk and checks for unmanifested extra files.
- **Refusal behavior:** `verify_manifest` returns a `TAMPER` error on digest mismatch, missing receipt, or unmanifested extra file. `tests/adversarial/value_audit_tamper_court.sh` fails if any of its four mutation cases (edited figure, deleted receipt, swapped contents, extra unmanifested file) is accepted.
- **Evidence paths:** `crates/frozen-duckdb/tests/query_receipt.rs`, `tests/adversarial/value_audit_tamper_court.sh`.
- **Limit:** Implemented in test/court harnesses invoking external `b3sum` CLI rather than as a shipped crate runtime API; hashes only the first output row vector rather than full result sets.

### SIG-05 — Monotonic Ingress Gate & Forensic LAG Sweep (`PARTIAL_ALIVE`)

- **Mechanism:** Enforces a row-local DuckDB `CHECK (prev_ts IS NULL OR ts >= prev_ts - 5000)` constraint (5 ms tolerance in epoch microseconds) at `INSERT` time on `staging_frames`, paired with an independent `LAG(ts) OVER (ORDER BY seq)` forensic sweep and a shim control that forges `prev_ts` backwards to prove the `CHECK` gate is load-bearing.
- **Refusal behavior:** Out-of-order frames past `-5000` us fail with a DuckDB `CHECK`-constraint error, leaving row count and `MAX(ts)` unchanged.
- **Evidence paths:** `crates/frozen-duckdb/tests/monotonic_ingress.rs`.
- **Limit:** DuckDB lacks triggers and subqueries in `CHECK` constraints, so a direct SQL `INSERT` supplying a forged `prev_ts` bypasses the insert-time gate and is caught only post-hoc by `forensic_lag_sweep`.

### SIG-06 — Memory-Ceiling Graceful Abort & Cgroup Court (`PARTIAL_ALIVE`)

- **Mechanism:** In-process court runs a 2 GiB nominal materializing CTAS under `memory_limit=256MB` with spill fenced (`temp_directory=''`). Container court runs a 1M-frame workload under Docker `--memory` and `--memory-swap` kernel cgroup limits.
- **Refusal behavior:** In-process cap produces a typed DuckDB `"Out of Memory"` error with no panic and preserves connection usability for subsequent queries. Container negative control at `32 MB` exits `137` (`OOM_KILLED`).
- **Witnessed evidence:** `docs/sjira/v2.0.0/receipts/KDC-09-linux-witness.md` records `128 MB` exit `0` and `32 MB` exit `137` in a Colima Linux VM.
- **Limit:** The `4 GB` completion-side test leg is `#[ignore]`d for CI memory cost; Docker witness ran in a virtualized Colima VM rather than bare metal; DuckDB exposes no allocator stats, so KD-08 leak checks rely on an RSS-deceleration proxy.
- **Evidence paths:** `crates/frozen-duckdb/tests/oom_graceful_abort.rs`, `scripts/doctor/docker_low_ram_runner.sh`, `docs/sjira/v2.0.0/receipts/KDC-09-linux-witness.md`.

### SIG-07 — Crash-Chaos WAL Recovery Court (GATE-V-02) (`PARTIAL_ALIVE`)

- **Mechanism:** Sends `kill -9` during an open write transaction, remounts the database, and checks WAL replay against a closed-form checksum of either the last-committed or in-flight sentinel (never a torn transaction). Non-vacuity shim swaps `kill -9` for `kill -0` and requires survivor detection.
- **Refusal behavior:** Exits nonzero (`VACUOUS GATE`) if the shim survivor is undetected or the remounted checksum matches neither legal boundary.
- **Limit:** `scripts/courts/crash_chaos_native.sh` depends on an external fixture binary at `/tmp/z2writer/target/release/z2writer`.
- **Evidence paths:** `scripts/courts/crash_chaos_native.sh`, `scripts/doctor/02_storage_wal.sh`, `crates/frozen-duckdb/tests/doctor_storage_tests.rs`.

### SIG-08 — Release Provenance Chain, Pin Attestation & Publish Gate (`PARTIAL_ALIVE`)

- **Mechanism:** `scripts/publish_gate.sh` checks clean tree, aligned workspace versions, build, fmt, clippy (`-D warnings`), workspace tests, `cargo publish --workspace --dry-run`, and a `32 MiB` WASM ceiling. `scripts/verify_publish_receipt.py` runs `ggen receipt verify` (BLAKE3 chain + signature), `ggen receipt history` replay, and field-shape checks against `generated/receipt_contract_matrix.json`. `scripts/doctor/checks/attest_pin.sh` checks pairwise identity of staged headers and compares `duckdb.h` against upstream `SOURCE_PIN`.
- **Refusal behavior:** Publish gate outputs `standing=REFUSED` on any failure (`UNSUPPORTED` when no WASM artifact is present); receipt verifier emits `PROVENANCE-GATE RED` (exit `1`/`2`); pin attestation exits `1` on mismatch or `2` on offline skip.
- **Witnessed evidence:** `docs/sjira/v2.0.4/RECEIPT.md` records `publish_gate.sh` exit `0` at `ee7bef1`, crates.io publish across all 3 workspace crates, and `verify_publish_receipt` green (`1,499` records, `valid=true`, `signed=true`).
- **Limit:** Downgraded from unbacked `ALIVE`: no observed green exact-head CI exists at `56fe4015` (`ALIVE` requires exact-head CI); `docs/sjira/v2.0.4/RECEIPT.md:106` binds `ee7bef1`, not `HEAD` `56fe4015`; `cargo test --test query_receipt --no-run --locked --offline` exited `101` (`BLOCKED` on missing local `avec-arrow` path at `crates/frozen-duckdb/Cargo.toml:83`); `attest_pin.sh` needs network access for upstream comparison; `deny.toml` carries two documented advisory ignores from `reqwest 0.11` (`RUSTSEC-2026-0258`, `RUSTSEC-2025-0134`).
- **Evidence paths:** `scripts/publish_gate.sh`, `scripts/publish_chain.sh`, `scripts/verify_publish_receipt.py`, `generated/receipt_contract_matrix.json`, `scripts/doctor/checks/attest_pin.sh`, `docs/sjira/v2.0.4/RECEIPT.md`.

### SIG-09 — Public-API Panic Refusal, Host-Range VFS & Arrow C ABI Bridge (`PARTIAL_ALIVE`)

- **Mechanism:** `panic_hunter.rs` exercises public boundaries (NUL bytes in SQL, config keys/values, appender names, 10 MB strings) expecting `Ok` or typed `Err`. `host_vfs.rs` (`feature = "vtab"`) exposes `read_local_range` and `read_http_range` with closed-set `HostRangeStatus` errors. `arrow_avec.rs` exports `Int32` columns over `avec_arrow::c_abi::export` with release-once ownership and typed `AvecBridgeError` refusals.
- **Refusal behavior:** `HostRangeStatus::{InvalidInput, OutOfRange}` rejects unreadable paths, `offset < 0`, `length <= 0`, HTTP status outside `200`/`206`/`416`, and short reads; `AvecBridgeError::UnsupportedType` refuses unbridged Arrow column types; `panic_hunter.rs` fails on any boundary panic.
- **Limit:** `host_vfs` is behind optional `vtab`; `arrow_avec` covers `Int32` via C Data Interface and `Utf8` via `Varlen<u32>` buffers only; `avec-arrow` is pinned to a local air-gapped path in `crates/frozen-duckdb/Cargo.toml`.
- **Evidence paths:** `crates/frozen-duckdb/tests/panic_hunter.rs`, `crates/frozen-duckdb/src/duckdb/host_vfs.rs`, `crates/frozen-duckdb/tests/host_vfs_local.rs`, `crates/frozen-duckdb/src/duckdb/arrow_avec.rs`, `crates/frozen-duckdb/tests/arrow_avec.rs`.

### SIG-10 — WASM Archive Magic Gate, Profile Ceilings & ABI Receipt Court (`PARTIAL_ALIVE`)

- **Mechanism:** `archive_is_wasm32` requires `!<arch>\n` + `\0asm` magic and rejects Mach-O and ELF magic so host archives cannot reach `wasm-ld`. `profile.rs` defines hard ceilings (`Core` 24 MiB, `Threaded` 32 MiB, `AllExtensions` 42 MiB) and refuses unmodeled feature combinations. `wasi_posix.c` returns `ENOSYS` for unsupported POSIX syscalls. `scripts/wasm_abi_receipt/abi_court.mjs` runs negative mutations (corrupted digest, stripped section, wrong pin) against stamped WASM modules.
- **Refusal behavior:** `ProfileError::UnknownFeature` / `UnmodeledCombination` refuses silent coercion to `Core`; `abi_court.mjs` expects `ABI_MISMATCH` exit `1` for every shim; `wasi_posix.c` returns `-1` with `errno = ENOSYS` for `mlock`, `mmap`, `kill`, `getrlimit`, and related calls.
- **Witnessed evidence:** `docs/sjira/v2.0.0/receipts/KDC-05-wasm-min.md` records a `24.54 MiB` minimal slice passing Node V8 smoke.
- **Limit:** Full/threaded WASM builds measure `27.61–27.89 MiB`, exceeding the `25 MiB` budget; `v2.0.0` `wasm32-wasip1` rebuild is deferred; `wasi_posix.c` stubs `flock` as a no-op returning `0` (no multi-writer contention detection); browser OPFS is out of scope.
- **Evidence paths:** `crates/frozen-duckdb-builder/src/lib.rs`, `crates/frozen-duckdb-builder/src/profile.rs`, `crates/frozen-duckdb-builder/tests/profile_matrix.rs`, `crates/frozen-duckdb-sys/wasi_posix.c`, `scripts/wasm_size_audit.sh`, `scripts/wasm_abi_receipt/abi_court.mjs`, `docs/sjira/v2.0.0/receipts/KDC-05-wasm-min.md`.

## Known Limits & Open Divergences

- No `v2.0.0`-tagged GitHub Release asset exists yet; first builds without a cache take the local compile path (~30 min).
- `crates/frozen-duckdb/Cargo.toml` pins `avec-arrow` to `/Users/sac/.cargo/git/checkouts/avec-e65d6b6a749ee8f4/67c0ec1/crates/avec-arrow`, and `.cargo/config.toml` sets `RUSTC_WRAPPER = "sccache"`.
- KD-01 export fence is macOS Mach-O only; Linux ELF is a typed skip.
- Linux release `.so` requires glibc `>= 2.38` (KD-16, Ubuntu 24.04+ / Debian trixie); missing `readelf`/`patchelf` skips `DT_SONAME` stamping.
- Windows has no `.dll` release asset (local compile fallback only).
- `wasm32-wasip1` `v2.0.0` rebuild is deferred; `wasi_posix.c` `flock` is a no-op; full/threaded WASM exceeds 25 MiB; browser OPFS is not in this release (KD-05, KD-11 L2 open).
- KD-02 remains open upstream (`flock` community extension HTTP 404 for `d54cbbe3d`). Excel and VSS are not in the static host extension set.
- KD-08 remains open (DuckDB lacks allocator stats; leak checks use an RSS-deceleration proxy).
- `frozen-duckdb-sys` declares `links = "duckdb"`, so it cannot coexist with `libduckdb-sys` or `duckdb` in the same binary.
- `deny.toml` ignores `RUSTSEC-2026-0258` and `RUSTSEC-2025-0134` (both from `reqwest 0.11`).
- No observed green exact-head CI exists at `HEAD` `56fe4015` (`ALIVE` requires exact-head CI); `docs/sjira/v2.0.4/RECEIPT.md:106` binds `ee7bef1`, and `cargo test --test query_receipt --no-run --locked --offline` exited `101` (`BLOCKED` on missing local `avec-arrow` path at `crates/frozen-duckdb/Cargo.toml:83`).

## Outreach Brief (Anti-Hype)

- **Audience:** Rust data-platform teams, release/security engineers auditing native FFI symbol exposure, and embedded analytics engineers requiring bounded-memory error handling and WAL recovery checks.
- **Concrete problem solved:** Replaces repeated DuckDB C++ compiles with a version-pinned cache backed by explicit failure modes: macOS C-ABI export fencing (`1,176` `_duckdb_*` symbols, `0` C++-mangled vs. `27,682` unfenced), typed cache poison refusal (`POISON_STATE_REFUSED`, exit `1`), optimistic table precondition checks (`STALE_PRECONDITION_REFUSED`), and BLAKE3 release-receipt chain checks.
- **Verifiable entry points:** Start with [README.md](../../README.md), [KNOWN_DIVERGENCES.md](../../KNOWN_DIVERGENCES.md), [docs/sjira/v2.0.4/RECEIPT.md](../sjira/v2.0.4/RECEIPT.md), `crates/frozen-duckdb-builder/tests/poison_state_exit.rs`, and `crates/frozen-duckdb/tests/precondition_guard.rs`.
- **What this repo does not claim:** No prebuilt GitHub Release binaries are hosted for `v2.0.0` today; no ELF symbol fencing on Linux; no remote signature check over local cache directories; no browser OPFS or sub-25 MiB threaded WASM build; and none of these controls replaces application concurrency locking, OS sandboxing, or independent security review.
