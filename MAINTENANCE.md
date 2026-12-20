# JOONS Files: maintenance manual

This manual describes the source revision identified by [module.json](module.json)
as 261218, not a verified installation or a promise about later commits.
It is intended to travel with this repository on GitHub. Always compare the
checked-out revision and live tool schemas before using it. The module is a
local stdio MCP server and CLI, not a remote router, file inventory, or
approval service.

## Start safely

1. Read [AGENTS.md](AGENTS.md), [STANDARD.md](STANDARD.md),
   [module.json](module.json), and [files.contract.json](files.contract.json).
   Identify the target machine, checkout commit, executable, caller and
   authorization. Do not assume a GitHub source snapshot is deployed.
2. Confirm Rust edition 2024 and the needed external executables are available
   on the target's PATH. No installation state is asserted by this manual.
   Use approved package sources and installation procedures.
3. For MCP, launch `joons-files serve` through an MCP client over stdio.
   Keep protocol stdout clear; tracing goes to stderr. Direct CLI has only
   `list`, `read`, `write`, `search`, `find`, and `serve`; use MCP for the
   other operations. CLI successes print pretty JSON, failures print `error:`
   on stderr and exit failure. An external program's nonzero exit is still
   a successful wrapper result: inspect its JSON `exit_code`.
4. Before a live read, choose synthetic, non-sensitive files and paths and
   examine outputs locally. Read-only operations may expose names and content.
   For an isolated protocol probe, set `JOONS_CONTRACT_PROBE=1` in the server
   process and call a read-only tool such as `files.list` with `{}`. Expect
   structured `{"ok":true,"probe":true,"tool":"files.list","note":"isolated contract probe; no live program executed"}`.
   This checks dispatch, not actual filesystem or program behavior. Never call
   a mutation merely because probe mode is set: it does not intercept it.

## Source and symbol map

| Source | What to inspect |
| --- | --- |
| [src/main.rs](src/main.rs) | `Cli`, `Command`, `main`, CLI arguments and error handling |
| [src/mcp.rs](src/mcp.rs) | `TOOLS`, `schema`, `annotations`, `probe_response`, `call_tool`, `map_err`, `serve_stdio` |
| [src/tools.rs](src/tools.rs) | `run_program`, `run_program_any`, individual tool implementations, constants and inline tests |
| [src/lib.rs](src/lib.rs), [build.rs](build.rs) | Module and revision wiring |
| [Cargo.toml](Cargo.toml), [Cargo.lock](Cargo.lock) | Build dependencies and locked resolution |
| [module.json](module.json), [files.contract.json](files.contract.json) | Published metadata and isolated probe contract |
| [schema/module.schema.json](schema/module.schema.json) | Module manifest schema |

All source links are repository-relative and resolve on GitHub at the viewed
revision. Compare the source with the metadata whenever behavior and descriptions
disagree.

## Prerequisites and platform differences

The manifest targets Windows and Linux x86_64. A build requires a Rust toolchain
supporting edition 2024, Cargo, and the dependencies in the lockfile; `rmcp` is
pinned to 3.16.0. Format and lint checks additionally need rustfmt and clippy;
the documented developer contract checker requires `joons-developer`. Verify
availability separately; none is guaranteed installed.

External programs are resolved on the server process's PATH:

| Tool | Executable and selection |
| --- | --- |
| list | `eza`; otherwise built-in listing |
| read | `bat`; otherwise built-in read; fallback also occurs on any bat error or nonzero status |
| search | `rg` |
| find | `fd`, then `fdfind` (common Debian/Ubuntu name) |
| du | `dust`, then `gdu --non-interactive` only if dust is missing |
| trash | `trash` |
| replace | `sd` |
| diff | `difft` |
| dupes | `czkawka_cli`, then `windows_czkawka_cli` |
| copy | `rclone` |
| archive | `7z` for listing, `zstd` for compression |

Executable installation and flags vary by platform and version; verify the
actual target and program behavior. The fallback read labels itself
`joons-files (bat not installed)` even if bat existed but failed. Do not infer
the cause solely from that label.

## MCP contract and examples

Every input is an object with string properties and `additionalProperties: false`.
The server advertises an empty `required` list for read-only tools to permit
isolated probes; outside probe mode the dispatch still requires each field
listed below. Mutating tools advertise the listed required fields. Examples are
argument objects, not full JSON-RPC envelopes; replace paths with a dedicated
synthetic workspace. Never use real private data in examples or reports.

| Tool | Runtime required fields; example | Operation and result |
| --- | --- | --- |
| `files.list` | `path`; `{"path":"./fixture"}` | `eza --long --all --time-style=long-iso -- path`; if missing, built-in `path`, `entries` array with `name`, `is_dir`, `size_bytes` (metadata fields may be null), and `program`. |
| `files.read` | `path`; `{"path":"./fixture/a.txt"}` | `bat --plain --paging=never -- path`; fallback has `program`, `path`, `size_bytes`, `truncated`, `content`. Directory is invalid. |
| `files.write` | `path`, `content`, `mode`; `{"path":"./fixture/new.txt","content":"example","mode":"create"}` | Gateway approval required. `create` checks for existence and creates parents; `append` creates a missing file but not its parents. Result `path`, `mode`, `size_bytes`. Create's existence check and write are not atomic: do not rely on it to prevent concurrent overwrite. |
| `files.search` | `pattern`, `path`; `{"pattern":"needle","path":"./fixture"}` | `rg --line-number --no-heading --color=never -- pattern path`; exit 1 normally means no matches. |
| `files.find` | `pattern`, `path`; `{"pattern":"needle","path":"./fixture"}` | `fd`/`fdfind -- pattern path`; external tool controls matching. |
| `files.du` | `path`; `{"path":"./fixture"}` | `dust -- path`, or `gdu --non-interactive path`. |
| `files.trash` | `path`; `{"path":"./fixture/obsolete.txt"}` | Gateway approval required; invokes `trash -- path`. No permanent delete tool is provided; actual trash behavior belongs to the external program. |
| `files.replace` | `find`, `replacement`, `path`; `{"find":"old","replacement":"new","path":"./fixture/a.txt"}` | Gateway approval required; invokes `sd find replacement path`; interpretation is sd's, not literal-only replacement. |
| `files.diff` | `a`, `b`; `{"a":"./fixture/a.txt","b":"./fixture/b.txt"}` | `difft a b`; without `--exit-code`, differences normally appear in stdout with exit 0. |
| `files.dupes` | `path`; `{"path":"./fixture"}` | `czkawka_cli` or Windows alternative with `dup -d path`; exit 11 is a normal duplicates-found result. Czkawka defaults ignore files under 8 KiB. |
| `files.copy` | `source`, `destination`; `{"source":"./fixture/source","destination":"./fixture/destination"}` | Gateway approval required; `rclone copy`, never `sync`. Remote specifications may cause network access and changes. |
| `files.archive` | `path`, `mode`; `{"path":"./fixture/a.7z","mode":"list"}` | `list`: `7z l path`; `compress`: `zstd -- path`. Entire tool is annotated destructive and metadata-only, including list; compression changes files and requires approval. |

External program results have `program`, nullable `exit_code`, `stdout`,
`stderr`, and `truncated`. Bytes are decoded lossily as UTF-8; each stream is
truncated to 200,000 characters after collection, so output is not necessarily
unchanged and the cap is not a memory limit. Built-in read reads the entire
file before returning at most 1,048,576 bytes decoded lossily. Built-in list and
read have different result shapes from external programs. No external tool
failure is automatically converted to an MCP error solely for a nonzero exit.
See [src/tools.rs](src/tools.rs).

## Security and failure boundaries

MCP annotations mark list/read/search/find/du/diff/dupes read-only and all
others destructive, non-idempotent; `openWorldHint` is false for all, even
though copy can address remotes. These are metadata, not enforcement. The
gateway must enforce approval; direct MCP or CLI invocation bypasses that
boundary. In particular CLI `write` runs directly. Limit process permissions,
network access and accessible paths independently. `files.write` create can
race; appends, replacements, compression and copying can have partial effects
even on failure. Do not blindly retry. `rclone copy` can overwrite destination
objects depending on rclone behavior; it is not an immutable backup.

The subprocess runner uses explicit arguments and closed stdin, not a shell.
It waits up to 60 seconds and returns an I/O error on timeout; it does not
explicitly kill the child or its descendants. A timeout does not establish
that a write or remote copy stopped. Investigate actual effects before retrying.
Do not publish paths, contents, credentials, private inventories or output
containing them. Logging defaults to warn; `RUST_LOG` controls filtering.

## Troubleshooting and repair

1. Capture the exact redacted error, tool name, target, input shape, process
   PATH and revision; preserve evidence and isolate a synthetic reproduction.
   Invalid inputs map to MCP invalid-params; missing executables and I/O
   failures map to internal errors.
2. `missing string argument '…'`: supply the runtime-required string, even
   when a read-only advertised schema has no required fields. Unknown tools,
   invalid modes, missing paths and directory reads are invalid parameters.
3. `pure program '…' is not installed or not on PATH`: verify the named
   executable in the server process's PATH and its OS name. Multiple candidates
   are tried only after a not-found error; other launch errors stop selection.
   Correct an approved installation or PATH, then restart only with authority.
4. Unexpected fallback: distinguish list's missing-eza fallback from read's
   broader fallback. Check bat independently on a synthetic file; a label
   claiming it is missing is not proof. Permissions and invalid paths can
   also prevent fallback reads.
5. Empty results or odd exit: check `program`, `exit_code`, `stderr`, the
   target program's own documentation and its options. Search exit 1 and
   dupes exit 11 can be normal; a diff may have exit 0 even when changed.
6. Timeout or truncated output: narrow the synthetic scope, verify process
   state and any side effects, and inspect target resource constraints. Output
   caps do not bound process memory or guarantee child termination.
7. Reproduce the underlying cause before editing; add a failing focused test,
   fix the cause and re-run the affected checks. After three failed fixes,
   stop and reassess design per AGENTS. Avoid a symptom-only retry or bypass.

## GitHub-only repair handoff

1. In the GitHub repository, select the affected commit or branch and use
   repository search to locate the failing tool in [src/mcp.rs](src/mcp.rs)
   (`TOOLS` and `call_tool`), then follow its implementation and inline tests
   in [src/tools.rs](src/tools.rs). For CLI-only failures inspect
   [src/main.rs](src/main.rs); compare [module.json](module.json) and
   [files.contract.json](files.contract.json) for contract mismatches.
2. With authorization, edit on an isolated branch or fork, not the base
   branch, and propose the smallest correction in a pull request. Include
   `[skip ci]` in commit messages; do not add GitHub Actions. Inspect the
   complete PR diff for unintended changes, schema compatibility, approvals,
   secrets and missing tests before requesting review.
3. Inspect whatever checks GitHub actually reports, including their logs and
   commit association; do not assume a workflow exists or that absent checks
   passed. Note the missing `tests/contracts.py` described below. GitHub-only
   source review cannot establish native runtime behavior.
4. Hand the PR commit, reproduction, expected result and relevant dependencies
   to an authorized native operator for the platform-specific checks below
   and a synthetic MCP call. Separately hand off any deployment or activation
   request to the deployment owner; a merge or green check does not activate
   the binary. Do not merge, publish or activate without the required authority.
5. If the merged change is faulty, propose a GitHub revert of the specific
   offending commit or PR after inspecting its inverse diff and dependencies;
   obtain authorization before merging it. A source revert does not restore a
   deployed binary or undo file effects. The deployment owner must separately
   perform the authorized binary/data recovery described below.

## Tests, change control and rollback

These are future maintenance instructions, not evidence that checks passed.
On an authorized isolated branch/worktree and each required platform, run:

```text
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
joons-developer check --server target/release/joons-files --contract files.contract.json --module module.json
```

On Windows append `.exe` to the server path. The checker is a separate tool
and must be installed and reviewed. Probe contracts validate synthetic
read-only responses and metadata for mutating tools; they do not test live
filesystem behavior. Inline tests in `src/tools.rs` cover create/append,
missing path/program, executable aliases, diff, find and duplicates; some
external-program checks explicitly accept the program being absent.
`AGENTS.md` also names `python3 tests/contracts.py`, but this checkout has no
such file. Report that mismatch; do not silently substitute another command
or claim it passed. Obtain the missing test or maintainer direction.

For release changes, compare source, lockfile, module metadata and contract,
review wire compatibility and increment schema version for incompatible
changes as directed by AGENTS. Test with synthetic inputs and, when authorized,
one real MCP call on each deployed target; record commit, platform, timings,
outputs and limitations without secrets. Only maintainers publish releases;
commits require `[skip ci]`, and no GitHub Actions workflows should be added.
Do not commit credentials, private inventories or local build artifacts.

Before an authorized upgrade, identify and preserve the currently deployed
binary, configuration and exact revision using the deployment owner's approved
process; verify the replacement and deployment independently. Rollback requires
authorization: restore the previously verified binary and matching
configuration through that process, then repeat safe health and contract
checks. Rollback of the binary does not undo file mutations, remote copies or
partial effects; restore data only from a separately verified backup under
the appropriate approval. Never reset a working tree or overwrite unrelated
changes to perform rollback.
