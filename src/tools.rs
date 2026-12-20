use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::Serialize;
use serde_json::{Value, json};
use tokio::process::Command;

pub const MAX_READ_BYTES: u64 = 1_048_576;
pub const MAX_OUTPUT_CHARS: usize = 200_000;
const RUN_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, thiserror::Error)]
pub enum FilesError {
    #[error("{0}")]
    Invalid(String),
    #[error("pure program '{0}' is not installed or not on PATH")]
    MissingProgram(String),
    #[error("{0}")]
    Io(String),
}

pub type Result<T> = std::result::Result<T, FilesError>;

#[derive(Debug, Serialize)]
pub struct ProgramOutput {
    pub program: String,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
}

fn truncate(mut s: String) -> (String, bool) {
    if s.chars().count() > MAX_OUTPUT_CHARS {
        s = s.chars().take(MAX_OUTPUT_CHARS).collect();
        (s, true)
    } else {
        (s, false)
    }
}

/// Run a pure external program with explicit argv (no shell) and
/// return stdout/stderr/exit code unchanged.

/// Locate a pure external program when PATH lookup returns NotFound:
/// 1) sibling directory of the current executable
/// 2) standard Windows 7-Zip installation paths (without mutating global PATH).
fn resolve_program_fallback(program: &str) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(program));
            #[cfg(windows)]
            if !program.to_ascii_lowercase().ends_with(".exe") {
                candidates.push(dir.join(format!("{program}.exe")));
            }
        }
    }
    #[cfg(windows)]
    if program.eq_ignore_ascii_case("7z") || program.eq_ignore_ascii_case("7z.exe") {
        for base in [
            std::env::var_os("ProgramFiles"),
            std::env::var_os("ProgramFiles(x86)"),
        ]
        .into_iter()
        .flatten()
        {
            candidates.push(PathBuf::from(base).join("7-Zip").join("7z.exe"));
        }
    }
    candidates.into_iter().find(|c| c.is_file())
}

pub async fn run_program(program: &str, args: &[String]) -> Result<ProgramOutput> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let first = tokio::time::timeout(RUN_TIMEOUT, cmd.output())
        .await
        .map_err(|_| FilesError::Io(format!("{program} timed out after 60s")))?;
    let output = match first {
        Ok(out) => out,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if let Some(fallback) = resolve_program_fallback(program) {
                let mut fb_cmd = Command::new(&fallback);
                fb_cmd
                    .args(args)
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped());
                tokio::time::timeout(RUN_TIMEOUT, fb_cmd.output())
                    .await
                    .map_err(|_| FilesError::Io(format!("{program} timed out after 60s")))?
                    .map_err(|e2| FilesError::Io(format!("failed to run {program}: {e2}")))?
            } else {
                return Err(FilesError::MissingProgram(program.to_string()));
            }
        }
        Err(e) => return Err(FilesError::Io(format!("failed to run {program}: {e}"))),
    };
    let (stdout, t1) = truncate(String::from_utf8_lossy(&output.stdout).into_owned());
    let (stderr, t2) = truncate(String::from_utf8_lossy(&output.stderr).into_owned());
    Ok(ProgramOutput {
        program: program.to_string(),
        exit_code: output.status.code(),
        stdout,
        stderr,
        truncated: t1 || t2,
    })
}

/// Run the first installed name from `names`. The same pure program
/// ships under different executable names per OS/package
/// (fd vs fdfind on Debian/Ubuntu, czkawka_cli vs
/// windows_czkawka_cli from WinGet), so a missing first name is not
/// yet an error. Missing all of them names every candidate.
pub async fn run_program_any(names: &[&str], args: &[String]) -> Result<ProgramOutput> {
    for name in names {
        match run_program(name, args).await {
            Ok(out) => return Ok(out),
            Err(FilesError::MissingProgram(_)) => continue,
            Err(e) => return Err(e),
        }
    }
    Err(FilesError::MissingProgram(names.join("/")))
}

fn to_value<T: Serialize>(v: T) -> Value {
    serde_json::to_value(v).unwrap_or_else(|_| json!({"error": "serialization failed"}))
}

fn program_value(out: ProgramOutput) -> Value {
    to_value(out)
}

/// files.list: eza when available, otherwise a plain directory
/// listing from this module. The `program` field says which ran.
pub async fn list(path: &str) -> Result<Value> {
    let p = Path::new(path);
    if !p
        .try_exists()
        .map_err(|e| FilesError::Invalid(format!("cannot stat {path}: {e}")))?
    {
        return Err(FilesError::Invalid(format!("path does not exist: {path}")));
    }
    match run_program(
        "eza",
        &[
            "--long".into(),
            "--all".into(),
            "--time-style=long-iso".into(),
            "--".into(),
            path.to_string(),
        ],
    )
    .await
    {
        Ok(out) => Ok(program_value(out)),
        Err(FilesError::MissingProgram(_)) => {
            let mut entries = Vec::new();
            let mut rd = tokio::fs::read_dir(p)
                .await
                .map_err(|e| FilesError::Io(e.to_string()))?;
            while let Some(entry) = rd
                .next_entry()
                .await
                .map_err(|e| FilesError::Io(e.to_string()))?
            {
                let meta = entry.metadata().await.ok();
                entries.push(json!({
                    "name": entry.file_name().to_string_lossy(),
                    "is_dir": meta.as_ref().map(|m| m.is_dir()),
                    "size_bytes": meta.as_ref().map(|m| m.len()),
                }));
            }
            Ok(json!({
                "program": "joons-files (eza not installed)",
                "path": path,
                "entries": entries,
            }))
        }
        Err(e) => Err(e),
    }
}

/// files.read: bat when available, otherwise plain read capped at
/// MAX_READ_BYTES. The `program` field says which ran.
pub async fn read(path: &str) -> Result<Value> {
    let p = Path::new(path);
    let meta = tokio::fs::metadata(p)
        .await
        .map_err(|e| FilesError::Invalid(format!("cannot stat {path}: {e}")))?;
    if meta.is_dir() {
        return Err(FilesError::Invalid(format!(
            "{path} is a directory; use files.list"
        )));
    }
    match run_program(
        "bat",
        &[
            "--plain".into(),
            "--paging=never".into(),
            "--".into(),
            path.to_string(),
        ],
    )
    .await
    {
        Ok(out) if out.exit_code == Some(0) => Ok(program_value(out)),
        _ => {
            let bytes = tokio::fs::read(p)
                .await
                .map_err(|e| FilesError::Io(e.to_string()))?;
            let truncated = bytes.len() as u64 > MAX_READ_BYTES;
            let slice = &bytes[..bytes.len().min(MAX_READ_BYTES as usize)];
            Ok(json!({
                "program": "joons-files (bat not installed)",
                "path": path,
                "size_bytes": meta.len(),
                "truncated": truncated,
                "content": String::from_utf8_lossy(slice),
            }))
        }
    }
}

/// files.write: create or append only. No overwrite, no delete.
/// Destructive-class tool: gateway approval gate applies.
pub async fn write(path: &str, content: &str, mode: &str) -> Result<Value> {
    let p = PathBuf::from(path);
    match mode {
        "create" => {
            if p.exists() {
                return Err(FilesError::Invalid(format!(
                    "{path} already exists; use mode=append or another path"
                )));
            }
            if let Some(parent) = p.parent()
                && !parent.as_os_str().is_empty()
            {
                tokio::fs::create_dir_all(parent)
                    .await
                    .map_err(|e| FilesError::Io(e.to_string()))?;
            }
            tokio::fs::write(&p, content)
                .await
                .map_err(|e| FilesError::Io(e.to_string()))?;
        }
        "append" => {
            use tokio::io::AsyncWriteExt;
            let mut f = tokio::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&p)
                .await
                .map_err(|e| FilesError::Io(e.to_string()))?;
            f.write_all(content.as_bytes())
                .await
                .map_err(|e| FilesError::Io(e.to_string()))?;
        }
        other => {
            return Err(FilesError::Invalid(format!(
                "mode must be create or append, got '{other}'"
            )));
        }
    }
    let meta = tokio::fs::metadata(&p)
        .await
        .map_err(|e| FilesError::Io(e.to_string()))?;
    Ok(json!({"path": path, "mode": mode, "size_bytes": meta.len()}))
}

/// files.search: ripgrep content search, output unchanged.
/// ripgrep exit 1 means no matches; that is reported, not hidden.
pub async fn search(pattern: &str, path: &str) -> Result<Value> {
    let out = run_program(
        "rg",
        &[
            "--line-number".into(),
            "--no-heading".into(),
            "--color=never".into(),
            "--".into(),
            pattern.to_string(),
            path.to_string(),
        ],
    )
    .await?;
    Ok(program_value(out))
}

/// files.find: fd name search, output unchanged. Debian/Ubuntu
/// packages install fd as `fdfind`, so both names are tried.
pub async fn find(pattern: &str, path: &str) -> Result<Value> {
    let out = run_program_any(
        &["fd", "fdfind"],
        &["--".into(), pattern.to_string(), path.to_string()],
    )
    .await?;
    Ok(program_value(out))
}

/// files.du: dust, falling back to gdu. Missing both is an error
/// naming both, never a silent substitute.
pub async fn du(path: &str) -> Result<Value> {
    match run_program("dust", &["--".into(), path.to_string()]).await {
        Ok(out) => Ok(program_value(out)),
        Err(FilesError::MissingProgram(_)) => {
            let out = run_program("gdu", &["--non-interactive".into(), path.to_string()])
                .await
                .map_err(|e| match e {
                    FilesError::MissingProgram(_) => {
                        FilesError::MissingProgram("dust/gdu".to_string())
                    }
                    other => other,
                })?;
            Ok(program_value(out))
        }
        Err(e) => Err(e),
    }
}

/// files.trash: delete only through trash-cli. No permanent
/// delete tool exists in this module. Approval gate applies.
pub async fn trash(path: &str) -> Result<Value> {
    let out = run_program("trash", &["--".into(), path.to_string()]).await?;
    Ok(program_value(out))
}

/// files.replace: sd find-and-replace in one file. Approval gate.
pub async fn replace(find: &str, replacement: &str, path: &str) -> Result<Value> {
    let out = run_program(
        "sd",
        &[find.to_string(), replacement.to_string(), path.to_string()],
    )
    .await?;
    Ok(program_value(out))
}

/// files.diff: difftastic structural diff, output unchanged.
/// A difference is a normal result, not an error: difft exits 0
/// whether or not the files differ unless `--exit-code` is passed,
/// and this wrapper deliberately does not pass it. The difference
/// itself is reported in stdout.
pub async fn diff(a: &str, b: &str) -> Result<Value> {
    let out = run_program("difft", &[a.to_string(), b.to_string()]).await?;
    Ok(program_value(out))
}

/// files.dupes: czkawka duplicate finder, output unchanged.
/// WinGet installs it as `windows_czkawka_cli`, so both names are
/// tried. Finding duplicates is a normal result: czkawka exits 11
/// in that case, reported in `exit_code`, not as a tool error.
pub async fn dupes(path: &str) -> Result<Value> {
    let out = run_program_any(
        &["czkawka_cli", "windows_czkawka_cli"],
        &["dup".into(), "-d".into(), path.to_string()],
    )
    .await?;
    Ok(program_value(out))
}

/// files.copy: rclone copy (never sync: sync deletes at the
/// destination). Approval gate applies.
pub async fn copy(source: &str, destination: &str) -> Result<Value> {
    let out = run_program(
        "rclone",
        &["copy".into(), source.to_string(), destination.to_string()],
    )
    .await?;
    Ok(program_value(out))
}

/// files.archive: list an archive with 7-Zip, or compress one
/// file with zstd when mode=compress. Approval gate for compress.
pub async fn archive(path: &str, mode: &str) -> Result<Value> {
    match mode {
        "list" => {
            let out = run_program("7z", &["l".into(), path.to_string()]).await?;
            Ok(program_value(out))
        }
        "compress" => {
            let out = run_program("zstd", &["--".into(), path.to_string()]).await?;
            Ok(program_value(out))
        }
        other => Err(FilesError::Invalid(format!(
            "mode must be list or compress, got '{other}'"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn list_does_not_hide_stat_errors_as_missing_paths() {
        let err = list("invalid\0path").await.unwrap_err();
        assert!(err.to_string().contains("cannot stat"), "{err}");
    }

    #[tokio::test]
    async fn write_create_then_append_and_no_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.txt");
        let ps = p.to_string_lossy().into_owned();
        write(&ps, "hello", "create").await.unwrap();
        assert!(write(&ps, "x", "create").await.is_err());
        write(&ps, " world", "append").await.unwrap();
        let v = read(&ps).await.unwrap();
        let text = v.to_string();
        assert!(text.contains("hello world"), "{text}");
    }

    #[tokio::test]
    async fn list_missing_path_errors() {
        assert!(list("Z:/definitely/not/here-joons-files").await.is_err());
    }

    #[tokio::test]
    async fn missing_program_candidates_are_all_named() {
        let err = run_program_any(
            &["joons-files-no-such-a-xyz", "joons-files-no-such-b-xyz"],
            &[],
        )
        .await
        .unwrap_err();
        match err {
            FilesError::MissingProgram(names) => {
                assert!(names.contains("joons-files-no-such-a-xyz"), "{names}");
                assert!(names.contains("joons-files-no-such-b-xyz"), "{names}");
            }
            other => panic!("expected MissingProgram, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn diff_with_difference_is_normal_result() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.txt");
        let b = dir.path().join("b.txt");
        std::fs::write(&a, "one\n").unwrap();
        std::fs::write(&b, "two\n").unwrap();
        match diff(&a.to_string_lossy(), &b.to_string_lossy()).await {
            Ok(v) => {
                assert_eq!(v["program"], "difft");
                assert_eq!(v["exit_code"], 0, "{v}");
                assert!(!v["stdout"].as_str().unwrap().contains("No changes"), "{v}");
            }
            Err(FilesError::MissingProgram(_)) => {} // difft not installed here
            Err(e) => panic!("difference must not be an error: {e:?}"),
        }
    }

    #[tokio::test]
    async fn find_and_dupes_try_os_executable_names() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("needle-joons.txt"), "x".repeat(100_000)).unwrap();
        std::fs::write(dir.path().join("copy-joons.txt"), "x".repeat(100_000)).unwrap();
        let path = dir.path().to_string_lossy().into_owned();
        match find("needle-joons", &path).await {
            Ok(v) => {
                assert!(
                    ["fd", "fdfind"].contains(&v["program"].as_str().unwrap()),
                    "{v}"
                );
                assert!(
                    v["stdout"].as_str().unwrap().contains("needle-joons"),
                    "{v}"
                );
            }
            Err(FilesError::MissingProgram(names)) => {
                assert!(names.contains("fd") && names.contains("fdfind"), "{names}");
            }
            Err(e) => panic!("unexpected find error: {e:?}"),
        }
        match dupes(&path).await {
            Ok(v) => {
                assert!(
                    ["czkawka_cli", "windows_czkawka_cli"]
                        .contains(&v["program"].as_str().unwrap()),
                    "{v}"
                );
                // Duplicates found is a normal result (czkawka exit 11), not an error.
                assert!(matches!(v["exit_code"].as_i64(), Some(0 | 11)), "{v}");
            }
            Err(FilesError::MissingProgram(names)) => {
                assert!(
                    names.contains("czkawka_cli") && names.contains("windows_czkawka_cli"),
                    "{names}"
                );
            }
            Err(e) => panic!("unexpected dupes error: {e:?}"),
        }
    }

    #[tokio::test]
    async fn missing_program_is_named() {
        let err = run_program("joons-files-no-such-program-xyz", &[])
            .await
            .unwrap_err();
        assert!(matches!(err, FilesError::MissingProgram(_)));
    }
}
