# frozen-duckdb

`frozen-duckdb` is a Rust workspace (crate version 2.0.4, Rust 1.88+, MIT) whose main crate is a
drop-in replacement for the `duckdb` (duckdb-rs) crate: the same Rust API, backed by a prebuilt
DuckDB engine library instead of a C++ compile on every build
(`crates/frozen-duckdb/Cargo.toml`, `description`). The engine is DuckDB `v2.0.0`, upstream commit
`d54cbbe3df17e8e5ce68312f483b4155836112aa` (`crates/frozen-duckdb-builder/src/lib.rs`, `SOURCE_PIN`).
The API layer is ported from `duckdb-rs`, kept in the tree as the `vendors/duckdb-rs` submodule
(`.gitmodules` points at `https://github.com/duckdb/duckdb-rs.git`).

The workspace has four members (`Cargo.toml`, `[workspace] members`):

| Crate or directory | Role |
|---|---|
| `crates/frozen-duckdb` | `duckdb-rs`-compatible API plus the optional `frozen-duckdb-cli` binary |
| `crates/frozen-duckdb-sys` | FFI bindings and linking (`links = "duckdb"`) |
| `crates/frozen-duckdb-builder` | Build-time companion: cache lookup, release download, local compile |
| `test-validation` | Workspace validation binary (`cargo run -p test-validation`) |

`frozen-duckdb-sys` is the only `links = "duckdb"` crate in this family, so it cannot be linked into
the same binary as `libduckdb-sys` / `duckdb`.

## Install

Published crate version **2.0.4**; the older generations on crates.io are **0.1.0**, **2.0.0**,
**2.0.1**, **2.0.2**, and **2.0.3** (`CHANGELOG.md`, `QUICKSTART.md`). `QUICKSTART.md` documents
crates.io as the install route; a git dependency is not a supported route.

```bash
cargo add frozen-duckdb
```

```toml
[dependencies]
frozen-duckdb = "2.0.4"
```

```rust
use frozen_duckdb::{Connection, Result};

fn main() -> Result<()> {
    let conn = Connection::open_in_memory()?;
    conn.execute_batch(
        "CREATE TABLE users (id INTEGER, name TEXT);
         INSERT INTO users VALUES (1, 'Alice'), (2, 'Bob');",
    )?;
    let mut stmt = conn.prepare("SELECT name FROM users WHERE id = ?")?;
    let name: String = stmt.query_row([1], |row| row.get(0))?;
    println!("User: {name}");
    Ok(())
}
```

Optional features (off by default, `crates/frozen-duckdb/Cargo.toml`, `[features]`): `serde_json`,
`chrono`, `vtab`, `vtab-arrow`, `vscalar`. The `frozen-duckdb-cli` binary has
`required-features = ["serde_json"]`, so install it with
`cargo install frozen-duckdb --features serde_json`.

## How the engine is acquired

`frozen-duckdb-builder` (`ensure_binary`) runs at build time in this order:

1. A cached library under `~/.frozen-duckdb/cache/v2.0.0-{arch}/` (`CACHE_DIR`, `VERSION`).
2. A `prebuilt/` library in the repository (`check_prebuilt_binary`); at HEAD that directory holds
   only headers and a setup script, so this step finds nothing.
3. A GitHub Release asset for tag `v2.0.0` (`libduckdb_{arm64,x86_64}.dylib` and
   `libduckdb_{arm64,x86_64}.so`, `release_asset_name_for`).
4. A local compile of the pinned upstream source (`compile_duckdb_locally`), with
   `BUILD_EXTENSIONS=parquet;json;icu;httpfs;tpch;tpcds;fts;inet;sqlsmith`.

No release asset exists for the `v2.0.0` key yet, so a first build today takes the compile path
(`CHANGELOG.md`, 2.0.4 entry; `CLAUDE.md`, "Known open item"; the `release_asset_name_for` note in
the builder). Later builds reuse the cache. On macOS and Linux `ensure_install_id` stamps the cached
library with its absolute cache path (Mach-O install ID via `install_name_tool -id` plus an ad-hoc
re-sign; ELF `DT_SONAME` via `patchelf`), so consumers load it without `DYLD_LIBRARY_PATH`,
`LD_LIBRARY_PATH`, or an rpath. The Linux stamp is skipped with a warning when `readelf` or
`patchelf` is missing, in which case the cache directory must be on the loader path.

## Platforms

- **macOS** arm64 and x86_64: `.dylib` from a release asset or a local compile; the workflow
  `.github/workflows/build-binaries.yml` stages `libduckdb_{x86_64,arm64}.dylib`.
- **Linux** arm64 and x86_64: `.so` from a release asset or a local compile. The builder's note at
  `release_asset_name_for` says no `.so` release asset exists in any published release yet, and
  `build-binaries.yml` has Linux jobs staging `libduckdb_{x86_64,arm64}.so`. The release `.so` needs
  glibc 2.38 or newer (Ubuntu 24.04+, Debian trixie; `KNOWN_DIVERGENCES.md`, KD-16).
- **Windows**: local compile from the pinned source; no `.dll` release asset exists or is planned
  (`library_extension_for` doc comment in the builder).
- **wasm32-wasip1**: static `libduckdb.a`, not a release asset and not the host dylib. When the
  cache entry is missing, `ensure_static_archive` compiles it with wasi-sdk (`WASI_SDK_PATH`) into
  `~/.frozen-duckdb/cache/v2.0.0-wasm32-wasip1/libduckdb.a` (`compile_wasip1_static`);
  `BUILD_EXTENSIONS` is empty and threads are off. `crates/frozen-duckdb-sys/build.rs` links the
  `crates/frozen-duckdb-sys/wasi_posix.c` stubs, and file semantics (no-op `fcntl` advisory locks,
  Linux `O_*` flags mapped to WASI; `patches/wasi-file-semantics.patch`) are handled inside the
  engine archive, so consumers pass no `--wrap` link args. No-op locking does not detect
  multi-writer contention.

## Limits

- Browser OPFS is not part of this release.
- The host static extension set is parquet, json, icu, httpfs, tpch, tpcds, fts, inet, and sqlsmith.
  Excel and VSS are not in that set. The wasip1 archive is core-only.
- Registered differences from upstream `duckdb-rs` are listed in [KNOWN_DIVERGENCES.md](KNOWN_DIVERGENCES.md);
  the file requires every row to carry an evidence path and a close condition.
- `crates/frozen-duckdb/Cargo.toml` depends on `avec-arrow` through an absolute local path under
  `/Users/sac/.cargo/git/checkouts/` (comment: "local path (air-gapped)"), and
  `.cargo/config.toml` sets `RUSTC_WRAPPER = "sccache"` in its `[env]` table. A build from a fresh
  clone of this tree needs both resolved before `cargo build --workspace` succeeds.

## Migrating from `duckdb`

```bash
cargo remove duckdb
cargo add frozen-duckdb
```

```rust
use frozen_duckdb::{Connection, Result};
```

Details: [MIGRATION_GUIDE.md](MIGRATION_GUIDE.md).

## Working on the repository

Clone with submodules (`--recurse-submodules`) so `vendors/duckdb-rs` is present. `CLAUDE.md`
("Test ladder") and the `Makefile` carry the literal build, test, clippy, and fmt invocations;
[docs/how-to/run-tests.md](docs/how-to/run-tests.md) lists the workspace test command, its
release-mode variant, `make verify`, and the pre-publish gate. The wrappers below run them.

Task runners present at HEAD:

- `Makefile` (generated by `ggen sync run`; edit `ggen.toml` / `schema/verify.ttl`, not the Makefile).
  Targets: `verify` (gate battery, `ggen sync run`, receipt chain check), `verify-gates`
  (`bash scripts/verify-gates.sh`), `verify-build-workspace`, `verify-clippy-deny-warnings`,
  `verify-fmt-check`, `verify-test-validation`, `verify-test-workspace`, `sync`, `genesis-check`, `gates`.
- `justfile` recipes: `doctor` (`scripts/doctor.sh`), `doctor-quick`
  (`scripts/doctor/00_preflight.sh`), `court-x2` (`scripts/doctor/dual_pass.sh`), `courts`
  (`scripts/courts/run_all.sh`), `value-audit` (`scripts/value_audit.sh`), `sync` (`make sync`),
  `verify-g` (`make verify-gates`).
- `scripts/publish_gate.sh`: fail-closed pre-publish gate (`docs/how-to/run-tests.md`).
- `.github/workflows/`: `ci.yml`, `ci-simple.yml`, `test-minimal.yml` (push and pull request),
  `build-binaries.yml` (`v*` tag push and manual dispatch), `cleanroom.yml` (manual dispatch),
  `publish-crates.yml` (manual dispatch only; publishes `frozen-duckdb-builder`, then
  `frozen-duckdb-sys`, then `frozen-duckdb`).

Example sources live in `crates/frozen-duckdb/examples/` (`basic_usage`, `dropin_replacement`,
`flock_ollama_integration`, `performance_comparison`, `query_receipt`). Doctests are off for the
main crate (`[lib] doctest = false`); unit and integration tests under `crates/frozen-duckdb/tests/`
are the gate. Thirteen machine-local fixtures under `tests/` are in the package `exclude` list and
are not shipped to crates.io (`crates/frozen-duckdb/Cargo.toml`).

## Documentation map

- [docs/index.md](docs/index.md): generated index of `docs/` (tutorials, how-to guides, reference,
  explanation).
- [QUICKSTART.md](QUICKSTART.md), [MIGRATION_GUIDE.md](MIGRATION_GUIDE.md), [CHANGELOG.md](CHANGELOG.md).
- [docs/how-to/run-tests.md](docs/how-to/run-tests.md),
  [docs/reference/environment-variables.md](docs/reference/environment-variables.md).
- [docs/sjira/v2.0.0/](docs/sjira/v2.0.0/) and [docs/sjira/v2.0.4/RECEIPT.md](docs/sjira/v2.0.4/RECEIPT.md):
  milestone work orders, standings, and receipts for the current engine pin.
- `warehouse-sim/`: a separate Next.js/TypeScript simulation testbed with its own `package.json`
  and [README](warehouse-sim/README.md); not a Cargo workspace member.

## License

MIT. See [LICENSE](LICENSE). DuckDB itself is MIT; the bundled notice is `LICENSE-DUCKDB.md` inside
each crate (`crates/frozen-duckdb/`, `crates/frozen-duckdb-sys/`, `crates/frozen-duckdb-builder/`).

## Repository status

| Field | Value |
|---|---|
| As-of commit | `bd2e0e0` (full: `bd2e0e040de170603e9ec37701273d6382d1e820`) |
| Branch | `master` |
| Primary language | Rust: 116 `.rs` files, 38,470 lines |
| Active source lines | 83,572 lines over `.rs .h .hpp .c .cpp .sh .py .ts .mjs .go .toml .yml .ttl` |
| Last commit | 2026-12-05T22:11:25-08:00 |
| Status | active |
| Evidence | Last commit is 3 days before the 2026-12-08 sweep date; it is a sweep snapshot, not an archive marker |

Commands for the counts, run against HEAD blobs:

```bash
git -C /Users/sac/frozen-duckdb rev-parse HEAD
git -C /Users/sac/frozen-duckdb log -1 --format=%cI
git -C /Users/sac/frozen-duckdb ls-tree -r --name-only HEAD | rg '\.rs$' | wc -l
git -C /Users/sac/frozen-duckdb ls-tree -r --name-only HEAD | rg '\.rs$' \
  | while read f; do git -C /Users/sac/frozen-duckdb show "HEAD:$f"; done | wc -l
git -C /Users/sac/frozen-duckdb ls-tree -r --name-only HEAD \
  | rg '\.(rs|h|hpp|c|cpp|sh|py|ts|mjs|go|toml|yml|ttl)$' \
  | while read f; do git -C /Users/sac/frozen-duckdb show "HEAD:$f"; done | wc -l
```

Per extension (lines): rs 38,470; h 21,054; sh 11,704; ts 5,223; ttl 1,949; mjs 1,149; go 1,098;
toml 1,091; yml 1,041; py 425; cpp 261; c 77; hpp 30. Almost all `h` lines are the two copies of
the vendored DuckDB header (`crates/frozen-duckdb-builder/vendored-headers/duckdb.h` and
`prebuilt/duckdb.h`, 10,390 lines each); the `ts` and `mjs` lines are mostly the `warehouse-sim/`
testbed plus a few `scripts/` courts, not the Rust crates.
