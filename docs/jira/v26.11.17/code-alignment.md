# code-alignment — frozen-duckdb v26.11.17

Standing: PASS

## Identity
- Path: `/Users/sac/frozen-duckdb`
- Branch at generation: master
- HEAD: 4de60aa66c19c1c4868a871816a3d154da30e386
- Tracked files: 765
- Tracked docs markdown: 307

## Build manifests (tracked at the commit above)
- `Cargo.toml`
- `Makefile`
- `justfile`
- `ggen.toml`
- `.tool-versions`
- `CLAUDE.md`
- `README.md`

## Top-level layout (tracked file counts)
- `.`: 26
- `.cache`: 2
- `.cargo`: 1
- `.claude`: 9
- `.github`: 6
- `attic`: 7
- `c_api`: 3
- `crates`: 124
- `docs`: 344
- `gates`: 6
- `generated`: 1
- `patches`: 1
- `prebuilt`: 4
- `schema`: 7
- `scripts`: 102
- `templates`: 3
- `test-dependency`: 4
- `test-validation`: 2
- `tests`: 1
- `vendors`: 1
- `warehouse-sim`: 111

## Prior doc waves
- `docs/jira/v26.11.16`

## Falsifiers
- Any tracked path above absent at HEAD, or a count differing from `git ls-files`.
- HEAD sha not equal to or an ancestor of the live HEAD.

## Acceptance
```bash
python3 ~/zcode-cli/scripts/docs_v261117.py validate /Users/sac/frozen-duckdb
```
Expected: exit 0 and `PASS`.

## See Also
- `~/zcode-cli/scripts/docs_v261117.py`
