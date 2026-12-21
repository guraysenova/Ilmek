// Read-only, line-delimited JSON-RPC. No ambient workspace or arbitrary commands.
use super::*;
use serde_json::{json, Value};
use std::io::{BufRead, Write};
const TOOLS: [(&str, &str); 6] = [
    (
        "list_repositories",
        "List repository IDs and names explicitly shared with this server",
    ),
    ("status", "Read branch, tracking counts and changed files"),
    ("branches", "List local and remote branches"),
    ("history", "Read the last 30 commits"),
    ("staged_diff", "Read the staged diff, up to 64K characters"),
    (
        "working_diff",
        "Read unstaged changes to tracked files, up to 64K characters",
    ),
];
fn call(paths: &[PathBuf], name: &str, args: &Value) -> Result<Value, String> {
    if name == "list_repositories" {
        return Ok(json!(paths
            .iter()
            .enumerate()
            .map(
                |(i, p)| json!({"id":i,"name":p.file_name().unwrap_or_default().to_string_lossy()})
            )
            .collect::<Vec<_>>()));
    }
    let id = args["repository"]
        .as_u64()
        .ok_or("Expected numeric repository ID")?;
    let path = paths
        .get(id as usize)
        .ok_or("Repository is outside the allowlist")?;
    if !valid(path) {
        return Err("Repository unavailable".into());
    }
    let cmd: &[&str] = match name {
        "status" => &["status", "--porcelain=v2", "--branch", "--ahead-behind"],
        "branches" => &["branch", "-a", "--no-color"],
        "history" => &["log", "-30", "--oneline", "--no-decorate"],
        "staged_diff" => &[
            "diff",
            "--cached",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
        ],
        "working_diff" => &["diff", "--no-color", "--no-ext-diff", "--no-textconv"],
        _ => return Err("Unknown tool".into()),
    };
    let out = git(path)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .args(cmd)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err("Git could not read this repository.".into());
    }
    let text = desk::clean(&String::from_utf8_lossy(&out.stdout));
    let mut chars = text.chars();
    let excerpt = chars.by_ref().take(65536).collect::<String>();
    Ok(json!({"text":excerpt,"truncated":chars.next().is_some()}))
}
fn reply(paths: &[PathBuf], req: Value) -> Option<Value> {
    let id = req.get("id")?;
    let params = &req["params"];
    let result = match req["method"].as_str()? {
        "initialize" => {
            let version = match params["protocolVersion"].as_str() {
                Some(v @ ("2024-11-05" | "2025-03-26" | "2025-06-18" | "2025-11-25")) => v,
                _ => "2025-06-18",
            };
            json!({"protocolVersion":version,"capabilities":{"tools":{}},"serverInfo":{"name":"ilmek","version":env!("CARGO_PKG_VERSION")}})
        }
        "ping" => json!({}),
        "tools/list" => json!({"tools":TOOLS.iter().map(|(name,desc)|json!({
            "name":name,"description":desc,"annotations":{"readOnlyHint":true,"destructiveHint":false},
            "inputSchema":if *name=="list_repositories"{json!({"type":"object","properties":{},"additionalProperties":false})}else{json!({"type":"object","properties":{"repository":{"type":"integer","minimum":0}},"required":["repository"],"additionalProperties":false})}
        })).collect::<Vec<_>>()}),
        "tools/call" => {
            let (text, error) = match call(
                paths,
                params["name"].as_str().unwrap_or_default(),
                &params["arguments"],
            ) {
                Ok(v) => (v.to_string(), false),
                Err(e) => (e, true),
            };
            json!({"content":[{"type":"text","text":text}],"isError":error})
        }
        _ => {
            return Some(
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Unknown method"}}),
            )
        }
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}
pub fn serve() {
    let mut paths = vec![];
    for arg in std::env::args_os().skip(2) {
        let Ok(p) = PathBuf::from(arg).canonicalize() else {
            eprintln!("Invalid repository path");
            return;
        };
        if !valid(&p) {
            eprintln!("Pass Git repository roots after --mcp");
            return;
        }
        paths.push(p);
    }
    if paths.is_empty() {
        eprintln!("Usage: ilmek --mcp <repository> [repository ...]");
        return;
    }
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let response = match serde_json::from_str(&line) {
            Ok(req) => reply(&paths, req),
            Err(_) => Some(
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}),
            ),
        };
        if let Some(value) = response {
            if writeln!(out, "{value}").and_then(|_| out.flush()).is_err() {
                break;
            }
        }
    }
}

#[test]
fn tools_are_scoped() {
    let paths = vec![PathBuf::from("/example/allowed")];
    let req = json!({"id":7,"method":"tools/list"});
    let response = reply(&paths, req).unwrap();
    assert_eq!(response["result"]["tools"].as_array().unwrap().len(), 6);
    assert!(call(&paths, "status", &json!({"repository":42})).is_err());
    assert!(call(&paths, "push", &json!({"repository":"../outside"})).is_err());
    assert!(reply(&paths, json!({"method":"notifications/initialized"})).is_none());
}
