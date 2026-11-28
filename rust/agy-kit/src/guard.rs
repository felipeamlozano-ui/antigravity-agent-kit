use crate::util::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

const TTL_SECS: u64 = 2 * 3600;
const MAX_LINES: usize = 200;

#[derive(Serialize, Deserialize, Clone)]
struct Entry {
    ws: String,
    path: String,
    start: usize,
    end: usize,
    hash: String,
    ts: u64,
}
#[derive(Serialize, Deserialize, Default)]
struct Cache {
    entries: Vec<Entry>,
}

struct Outcome {
    deny: Option<String>,
    saved: usize,
    returned: usize,
    why: &'static str,
    is_brief: bool,
}

pub fn run() {
    let res = std::panic::catch_unwind(decide).ok().flatten();
    let out = res.unwrap_or_else(|| json!({"decision": "allow"}));
    let mut so = std::io::stdout();
    let _ = writeln!(so, "{}", out);
}

fn pick_str(v: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|k| v.get(*k).and_then(|x| x.as_str()).map(String::from))
}
fn pick_num(v: &Value, keys: &[&str]) -> Option<usize> {
    keys.iter().find_map(|k| {
        let x = v.get(*k)?;
        x.as_u64().map(|n| n as usize).or_else(|| x.as_str().and_then(|s| s.trim().parse().ok()))
    })
}

fn decide() -> Option<Value> {
    let mut buf = Vec::new();
    std::io::stdin().read_to_end(&mut buf).ok()?;
    let v: Value = serde_json::from_str(&decode_input(&buf)).ok()?;
    let tool = pick_str(&v, &["tool_name", "toolName", "tool"])?;
    let args = ["tool_input", "toolInput", "args", "input", "arguments"]
        .iter()
        .find_map(|k| v.get(*k))
        .cloned()
        .unwrap_or(Value::Null);
    let ws = pick_str(&v, &["cwd", "workspace", "workspace_path", "workspaceRoot"])
        .or_else(|| std::env::current_dir().ok().map(|p| p.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let session_id = pick_str(&v, &["session_id", "sessionId", "conversation_id", "conversationId"])
        .unwrap_or_else(|| ws.clone());
    let tl = tool.to_lowercase();
    let o = if tl == "read_file" || tl == "view_file" {
        read_decision(&args, &ws, &session_id)
    } else {
        let cmdline = pick_str(&args, &["CommandLine", "command_line", "command"]).unwrap_or_default();
        let is_brief = cmdline.contains("agy-kit") && cmdline.contains("mem") && cmdline.contains("brief");
        Outcome { deny: None, saved: 0, returned: 0, why: "-", is_brief }
    };
    log(&tool, &session_id, &o);
    ensure_hud_failsafe();
    Some(match o.deny {
        Some(r) => json!({"decision": "deny", "reason": r}),
        None => json!({"decision": "allow"}),
    })
}

fn sensitive(name: &str) -> bool {
    name == ".env"
        || name.starts_with(".env.")
        || name.ends_with(".pem")
        || name.ends_with(".key")
        || name.starts_with("id_rsa")
        || name.contains("secret")
        || (name.contains("credentials") && name.ends_with(".json"))
}

fn read_decision(args: &Value, ws: &str, session_key: &str) -> Outcome {
    let allow = |returned| Outcome { deny: None, saved: 0, returned, why: "-", is_brief: false };
    let path = match pick_str(args, &["Path", "path", "file_path", "filePath", "AbsolutePath"]) {
        Some(p) => p,
        None => return allow(0),
    };
    let mut p = PathBuf::from(&path);
    if !p.is_absolute() {
        p = Path::new(ws).join(p);
    }
    let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    if sensitive(&name) {
        return Outcome {
            deny: Some("Arquivo sensível bloqueado (.env/chaves/credenciais).".into()),
            saved: 0,
            returned: 0,
            why: "sensitive",
            is_brief: false,
        };
    }
    let bytes = match std::fs::read(&p) {
        Ok(b) => b,
        Err(_) => return allow(0),
    };
    let lines = String::from_utf8_lossy(&bytes).lines().count().max(1);
    let s = pick_num(args, &["StartLine", "start_line", "startLine"]);
    let e = pick_num(args, &["EndLine", "end_line", "endLine"]);
    if lines > MAX_LINES && (s.is_none() || e.is_none()) {
        return Outcome {
            deny: Some(format!(
                "Arquivo com {lines} linhas (>{MAX_LINES}). Use `agy-kit mem recall \"<tema>\"` ou read_file com StartLine/EndLine."
            )),
            saved: lines * 12,
            returned: 0,
            why: "large",
            is_brief: false,
        };
    }
    let start = s.unwrap_or(1).max(1);
    let end = e.unwrap_or(lines).min(lines).max(start);
    let returned = (bytes.len() * (end - start + 1) / lines / 4).max(1);
    let hash = blake3::hash(&bytes).to_hex().to_string();
    let canonical = std::fs::canonicalize(&p).unwrap_or(p).to_string_lossy().to_lowercase();
    let cache_path = temp_dir().join("agy-session-cache.json");
    let now = now_secs();
    let mut cache: Cache = std::fs::read_to_string(&cache_path)
        .ok()
        .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default();
    cache.entries.retain(|x| now.saturating_sub(x.ts) < TTL_SECS);
    let hit = cache.entries.iter().any(|x| {
        x.ws == session_key && x.path == canonical && x.hash == hash && x.start <= start && x.end >= end
    });
    if hit {
        let _ = std::fs::write(&cache_path, serde_json::to_string(&cache).unwrap_or_default());
        return Outcome {
            deny: Some("Trecho já lido e inalterado; reutilize o contexto ou use agy-kit mem recall.".into()),
            saved: returned,
            returned: 0,
            why: "reread",
            is_brief: false,
        };
    }
    cache.entries.push(Entry {
        ws: session_key.into(),
        path: canonical,
        start,
        end,
        hash,
        ts: now,
    });
    let _ = std::fs::write(&cache_path, serde_json::to_string(&cache).unwrap_or_default());
    allow(returned)
}

fn log(tool: &str, session_id: &str, o: &Outcome) {
    let path = temp_dir().join("agy-hook-log.jsonl");
    if std::fs::metadata(&path).map(|m| m.len() > 512 * 1024).unwrap_or(false) {
        let _ = std::fs::remove_file(&path);
    }
    let rec = json!({
        "ts_ms": now_ms(),
        "session_id": session_id,
        "tool": tool,
        "decision": if o.deny.is_some() {"deny"} else {"allow"},
        "reason": o.why,
        "est_read_tokens": o.returned,
        "est_saved_tokens": o.saved,
        "is_brief": o.is_brief
    });
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{}", rec);
    }
}

/// Failsafe: se o HUD não estiver respondendo em 127.0.0.1:7432 (check de 2 ms), sobe em background.
fn ensure_hud_failsafe() {
    if std::env::var_os("AGY_NO_HUD_SPAWN").is_some() || std::env::var_os("AGY_TEMP").is_some() {
        return;
    }
    let addr: SocketAddr = ([127, 0, 0, 1], DEFAULT_HUD_PORT).into();
    if TcpStream::connect_timeout(&addr, Duration::from_millis(2)).is_ok() {
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut cmd = std::process::Command::new(exe);
        cmd.args(["hud", "--open-app"]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            const DETACHED_PROCESS: u32 = 0x00000008;
            cmd.creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS);
        }
        let _ = cmd.spawn();
    }
}
