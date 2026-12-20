# JOONS Files 261218

## Maintainer quick start

Start with the [standalone maintenance manual](MAINTENANCE.md) for the
actual MCP inputs and outputs, dependencies, safe probes, troubleshooting,
tests, upgrades and rollback. Read [AGENTS.md](AGENTS.md) before making
changes. For a read-only local check after obtaining an authorized build,
run `joons-files list .`; this can expose directory names. For isolated
contract checks, follow the manual's probe procedure instead. Approval is
enforced by the gateway, not this standalone executable.

JOONS 3.0 general file module. Pure external CLI programs do the
work; this Rust module only calls them with explicit arguments and
returns stdout, stderr and exit code unchanged. No resident index,
no sorting, filtering, ranking or judging of results.

Obsidian vault search, wiki digest and format conversion belong to
joons-obsidian. This module handles general files only.

## Tools

| Tool | Pure program | Notes |
| --- | --- | --- |
| `files.list` | eza | Plain listing fallback; `program` field says which ran |
| `files.read` | bat | Plain capped read fallback; `program` field says which ran |
| `files.write` | (module) | Create or append only, no overwrite. Approval required |
| `files.search` | ripgrep (`rg`) | Exit 1 means no matches |
| `files.find` | fd / fdfind | `fdfind` is the Debian/Ubuntu name; errors if neither is installed |
| `files.du` | dust / gdu | Errors if neither is installed |
| `files.trash` | trash-cli (`trash`) | Only delete path. Approval required |
| `files.replace` | sd | Approval required |
| `files.diff` | difftastic (`difft`) | A difference is a normal result in stdout with exit 0 (`--exit-code` is not passed) |
| `files.dupes` | czkawka (`czkawka_cli` / `windows_czkawka_cli`) | WinGet uses the `windows_` name; exit 11 means duplicates found, a normal result; files under 8 KiB are ignored by czkawka default |
| `files.copy` | rclone `copy` | Never `sync`. Approval required |
| `files.archive` | 7-Zip (`7z`) / zstd | `mode=list` or `mode=compress` |

A missing pure program is an explicit error naming the program,
never a silent substitute (except the documented eza/bat plain
fallbacks, which name themselves in the `program` field).

## Run

```text
joons-files serve            # MCP over stdio
joons-files list <path>
joons-files read <path>
joons-files write <path> <content> --mode create|append
joons-files search <pattern> <path>
joons-files find <pattern> <path>
```

## Develop

Rust edition 2024, MIT, English documentation. See
[STANDARD.md](STANDARD.md) and [AGENTS.md](AGENTS.md).

```text
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
```

## Mixed tool contracts

State-changing tools are declared `metadata_only` in `module.json` with their
exact `input_schema`; live annotations set readOnlyHint false and
destructiveHint true, and probes never invoke them. Read-only tools answer
`JOONS_CONTRACT_PROBE=1` with an isolated probe response and execute no live
program. Run `joons-developer check --server target/release/joons-files --contract files.contract.json --module module.json` (append `.exe` on Windows).
