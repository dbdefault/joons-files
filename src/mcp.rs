use std::collections::BTreeMap;
use std::sync::Arc;

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ErrorData, Implementation,
    ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
    ToolAnnotations,
};
use rmcp::service::{RequestContext, RoleServer};
use rmcp::{ServerHandler, ServiceExt, transport::stdio};
use serde_json::{Map, Value, json};

use crate::tools::{self, FilesError};
use crate::{MODULE, REVISION};

fn schema(props: &[(&str, &str)], required: &[&str]) -> Arc<Map<String, Value>> {
    let mut properties = Map::new();
    for (name, desc) in props {
        properties.insert(
            name.to_string(),
            json!({"type": "string", "description": desc}),
        );
    }
    let value = json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    });
    Arc::new(value.as_object().unwrap().clone())
}

fn probe_response(tool: &str) -> Option<Value> {
    // Isolated contract probe: never touch live programs or files.
    if std::env::var("JOONS_CONTRACT_PROBE").as_deref() == Ok("1") {
        Some(json!({"ok": true, "probe": true, "tool": tool,
            "note": "isolated contract probe; no live program executed"}))
    } else {
        None
    }
}

fn annotations(read_only: bool) -> ToolAnnotations {
    ToolAnnotations::new()
        .read_only(read_only)
        .destructive(!read_only)
        .idempotent(read_only)
        .open_world(false)
}

struct ToolDef {
    name: &'static str,
    description: &'static str,
    props: &'static [(&'static str, &'static str)],
    required: &'static [&'static str],
    read_only: bool,
}

const TOOLS: &[ToolDef] = &[
    ToolDef {
        name: "files.list",
        description: "List a directory with eza (plain listing if eza is missing; program field says which ran).",
        props: &[("path", "Directory path")],
        required: &["path"],
        read_only: true,
    },
    ToolDef {
        name: "files.read",
        description: "Read a text file with bat (plain capped read if bat is missing; program field says which ran).",
        props: &[("path", "File path")],
        required: &["path"],
        read_only: true,
    },
    ToolDef {
        name: "files.write",
        description: "Create or append a text file. No overwrite, no delete. Requires user approval.",
        props: &[
            ("path", "File path"),
            ("content", "Text content"),
            ("mode", "create or append"),
        ],
        required: &["path", "content", "mode"],
        read_only: false,
    },
    ToolDef {
        name: "files.search",
        description: "Search file contents with ripgrep; output unchanged, exit 1 means no matches.",
        props: &[
            ("pattern", "Search pattern"),
            ("path", "File or directory path"),
        ],
        required: &["pattern", "path"],
        read_only: true,
    },
    ToolDef {
        name: "files.find",
        description: "Find files by name with fd (fdfind on Debian/Ubuntu); output unchanged. Errors if neither is installed.",
        props: &[("pattern", "Name pattern"), ("path", "Directory path")],
        required: &["pattern", "path"],
        read_only: true,
    },
    ToolDef {
        name: "files.du",
        description: "Disk usage of a path with dust or gdu; output unchanged. Errors if neither is installed.",
        props: &[("path", "Path")],
        required: &["path"],
        read_only: true,
    },
    ToolDef {
        name: "files.trash",
        description: "Move a file to trash with trash-cli. The only delete path; requires user approval.",
        props: &[("path", "File or directory path")],
        required: &["path"],
        read_only: false,
    },
    ToolDef {
        name: "files.replace",
        description: "Find-and-replace in one file with sd. Requires user approval.",
        props: &[
            ("find", "Text or pattern to find"),
            ("replacement", "Replacement text"),
            ("path", "File path"),
        ],
        required: &["find", "replacement", "path"],
        read_only: false,
    },
    ToolDef {
        name: "files.diff",
        description: "Structural diff of two files with difftastic; output unchanged. A difference is a normal result in stdout with exit_code 0, not an error.",
        props: &[("a", "First file"), ("b", "Second file")],
        required: &["a", "b"],
        read_only: true,
    },
    ToolDef {
        name: "files.dupes",
        description: "Find duplicate files under a path with czkawka (windows_czkawka_cli on Windows); output unchanged. Exit code 11 means duplicates found, a normal result. Czkawka ignores files under 8 KiB by default.",
        props: &[("path", "Directory path")],
        required: &["path"],
        read_only: true,
    },
    ToolDef {
        name: "files.copy",
        description: "Copy with rclone copy (never sync). Requires user approval.",
        props: &[
            ("source", "Source path or remote"),
            ("destination", "Destination path or remote"),
        ],
        required: &["source", "destination"],
        read_only: false,
    },
    ToolDef {
        name: "files.archive",
        description: "List an archive with 7-Zip (mode=list) or compress a file with zstd (mode=compress, requires approval).",
        props: &[
            ("path", "Archive or file path"),
            ("mode", "list or compress"),
        ],
        required: &["path", "mode"],
        read_only: false,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_contract_exposes_required_arguments() {
        let tools = FilesServer.tools();
        for (name, required) in [
            ("files.list", vec!["path"]),
            ("files.read", vec!["path"]),
            ("files.search", vec!["pattern", "path"]),
            ("files.find", vec!["pattern", "path"]),
            ("files.du", vec!["path"]),
            ("files.diff", vec!["a", "b"]),
            ("files.dupes", vec!["path"]),
        ] {
            let tool = tools.iter().find(|t| t.name == name).unwrap();
            assert_eq!(tool.input_schema["required"], json!(required), "{name}");
        }
    }

    #[test]
    fn path_contract_respects_target_and_non_path_arguments() {
        for key in ["path", "a", "b", "content", "pattern"] {
            for value in [r"C:\", "D:/models", "/", "/home", "relative", "a:b"] {
                let args = BTreeMap::from([(key.to_string(), json!(value))]);
                let result = arg(&args, key);
                if cfg!(unix)
                    && !matches!(key, "content" | "pattern")
                    && matches!(value, r"C:\" | "D:/models")
                {
                    let error = result.unwrap_err();
                    assert!(error.message.contains("/home"));
                } else {
                    assert_eq!(result.unwrap(), value);
                }
            }
        }
    }
}

#[derive(Clone, Default)]
pub struct FilesServer;

impl FilesServer {
    fn tools(&self) -> Vec<Tool> {
        TOOLS
            .iter()
            .map(|def| {
                let mut tool =
                    Tool::new(def.name, def.description, schema(def.props, def.required));
                tool.annotations = Some(annotations(def.read_only));
                tool
            })
            .collect()
    }
}

fn arg<'a>(args: &'a BTreeMap<String, Value>, name: &str) -> Result<&'a str, ErrorData> {
    let value = args.get(name).and_then(Value::as_str).ok_or_else(|| {
        ErrorData::invalid_params(format!("missing string argument '{name}'"), None)
    })?;
    #[cfg(unix)]
    if matches!(name, "path" | "a" | "b")
        && matches!(value.as_bytes(), [drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic())
    {
        return Err(ErrorData::invalid_params(
            format!(
                "Windows drive path in '{name}' on Linux. Use / for the root or /home for user directories; no path was converted."
            ),
            None,
        ));
    }
    Ok(value)
}

fn map_err(e: FilesError) -> ErrorData {
    match e {
        FilesError::Invalid(m) => ErrorData::invalid_params(m, None),
        FilesError::MissingProgram(p) => ErrorData::internal_error(
            format!("pure program '{p}' is not installed or not on PATH"),
            None,
        ),
        FilesError::Io(m) => ErrorData::internal_error(m, None),
    }
}

impl ServerHandler for FilesServer {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("joons-files", REVISION).with_title(MODULE))
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(self.tools()))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let args: BTreeMap<String, Value> =
            request.arguments.unwrap_or_default().into_iter().collect();
        if TOOLS
            .iter()
            .any(|d| d.name == request.name.as_ref() && d.read_only)
            && let Some(probe) = probe_response(request.name.as_ref())
        {
            return Ok(CallToolResult::structured(probe).into());
        }
        let value = match request.name.as_ref() {
            "files.list" => tools::list(arg(&args, "path")?).await,
            "files.read" => tools::read(arg(&args, "path")?).await,
            "files.write" => {
                tools::write(
                    arg(&args, "path")?,
                    arg(&args, "content")?,
                    arg(&args, "mode")?,
                )
                .await
            }
            "files.search" => tools::search(arg(&args, "pattern")?, arg(&args, "path")?).await,
            "files.find" => tools::find(arg(&args, "pattern")?, arg(&args, "path")?).await,
            "files.du" => tools::du(arg(&args, "path")?).await,
            "files.trash" => tools::trash(arg(&args, "path")?).await,
            "files.replace" => {
                tools::replace(
                    arg(&args, "find")?,
                    arg(&args, "replacement")?,
                    arg(&args, "path")?,
                )
                .await
            }
            "files.diff" => tools::diff(arg(&args, "a")?, arg(&args, "b")?).await,
            "files.dupes" => tools::dupes(arg(&args, "path")?).await,
            "files.copy" => tools::copy(arg(&args, "source")?, arg(&args, "destination")?).await,
            "files.archive" => tools::archive(arg(&args, "path")?, arg(&args, "mode")?).await,
            other => {
                return Err(ErrorData::invalid_params(
                    format!("unknown tool '{other}'"),
                    None,
                ));
            }
        }
        .map_err(map_err)?;
        Ok(CallToolResult::structured(value).into())
    }
}

pub async fn serve_stdio() -> Result<(), Box<dyn std::error::Error>> {
    let server = FilesServer;
    server.serve(stdio()).await?.waiting().await?;
    Ok(())
}
