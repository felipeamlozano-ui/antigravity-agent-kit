use serde_json::{json, Value};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_agy-kit");

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("agykit-test-{}-{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn guard(temp: &PathBuf, input: &[u8]) -> Value {
    let mut ch = Command::new(BIN)
        .arg("guard")
        .env("AGY_TEMP", temp)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    ch.stdin.take().unwrap().write_all(input).unwrap();
    let o = ch.wait_with_output().unwrap();
    serde_json::from_slice(&o.stdout).unwrap()
}

fn req(path: &PathBuf, s: Option<u32>, e: Option<u32>) -> Vec<u8> {
    let mut args = json!({"Path": path.to_string_lossy()});
    if let (Some(s), Some(e)) = (s, e) {
        args["StartLine"] = json!(s);
        args["EndLine"] = json!(e);
    }
    json!({"tool_name": "read_file", "tool_input": args, "cwd": "ws"}).to_string().into_bytes()
}

fn dec(v: &Value) -> &str {
    v["decision"].as_str().unwrap()
}

#[test]
fn guard_scenarios() {
    let t = tmp("guard");
    let big = t.join("big.txt");
    std::fs::write(&big, (0..300).map(|i| format!("l{i}\n")).collect::<String>()).unwrap();
    let small = t.join("small.txt");
    std::fs::write(&small, "a\nb\n").unwrap();

    // BOM UTF-8 + arquivo grande sem faixa -> deny
    let mut bom = vec![0xEF, 0xBB, 0xBF];
    bom.extend(req(&big, None, None));
    assert_eq!(dec(&guard(&t, &bom)), "deny");
    // com faixa -> allow
    assert_eq!(dec(&guard(&t, &req(&big, Some(1), Some(50)))), "allow");
    // mesma faixa -> deny (anti-releitura)
    let v = guard(&t, &req(&big, Some(1), Some(50)));
    assert_eq!(dec(&v), "deny");
    assert!(v["reason"].as_str().unwrap().contains("já lido"));
    // subfaixa coberta -> deny
    assert_eq!(dec(&guard(&t, &req(&big, Some(10), Some(20)))), "deny");
    // faixa nova -> allow
    assert_eq!(dec(&guard(&t, &req(&big, Some(100), Some(120)))), "allow");
    // arquivo mudou -> allow
    std::fs::write(&big, (0..300).map(|i| format!("m{i}\n")).collect::<String>()).unwrap();
    assert_eq!(dec(&guard(&t, &req(&big, Some(1), Some(50)))), "allow");
    // pequeno sem faixa -> allow
    assert_eq!(dec(&guard(&t, &req(&small, None, None))), "allow");
    // .env.test -> deny
    let env = t.join(".env.test");
    std::fs::write(&env, "X=1").unwrap();
    assert_eq!(dec(&guard(&t, &req(&env, None, None))), "deny");
    // JSON malformado -> allow
    assert_eq!(dec(&guard(&t, b"{nao e json")), "allow");
    assert_eq!(dec(&guard(&t, b"")), "allow");
    // log gravado
    assert!(std::fs::read_to_string(t.join("agy-hook-log.jsonl")).unwrap().lines().count() >= 8);
}

#[test]
fn mem_flow_and_budget() {
    let r = tmp("mem");
    std::fs::write(r.join("router.py"), "class AiRouter:\n    def route(self):\n        pass\n").unwrap();
    let run = |args: &[&str]| {
        let o = Command::new(BIN).args(args).current_dir(&r).output().unwrap();
        String::from_utf8_lossy(&o.stdout).into_owned()
    };
    let o = run(&["mem", "index"]);
    assert!(o.contains("simbolos=2"), "{o}");
    let o = run(&["mem", "index"]);
    assert!(o.contains("novos/modificados=0"), "{o}");
    run(&["mem", "remember", "--kind", "decision", "--tags", "ai", "--text", "IA usada apenas no nivelamento do ai router"]);
    let o = run(&["mem", "recall", "ai router", "--budget", "60"]);
    assert!(o.contains("[DECISIONS/INVARIANTS]") && o.contains("router.py:L1-L3"), "{o}");
    assert!(o.chars().count().div_ceil(4) <= 60);
    let o = run(&["mem", "brief", "--budget", "50"]);
    assert!(o.chars().count().div_ceil(4) <= 50);
}

#[test]
fn exec_preserves_exit_code() {
    let r = tmp("exec");
    let o = Command::new(BIN)
        .args(["exec", "--max-tokens", "50", "--", "powershell", "-NoProfile", "-Command", "1..200 | % { 'x' }; 'ERROR: z'; exit 7"])
        .current_dir(&r)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(7));
    let s = String::from_utf8_lossy(&o.stdout);
    assert!(s.contains("[x200]") || s.contains("[x"), "{s}");
    assert!(r.join(".agents/last-cmd.log").exists());
}

#[test]
fn profile_minimal() {
    let r = tmp("prof");
    let o = Command::new(BIN).args(["profile", "switch", "minimal", "--target"]).arg(&r).output().unwrap();
    assert!(o.status.success());
    let v: Value = serde_json::from_str(&std::fs::read_to_string(r.join(".agents/mcp_config.json")).unwrap()).unwrap();
    assert!(v["mcpServers"].as_object().unwrap().is_empty());
}

#[test]
fn hud_warn_and_reset() {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    let t = tmp("hud");
    // Gera 9 turnos separados por >10s (para r_avg=700, o=450 -> n_star=10 -> turns_remaining == 1 => status == "warn")
    let mut log = String::new();
    let base_ts: u64 = 1_700_000_000_000;
    for i in 0..9u64 {
        let rec = json!({
            "ts_ms": base_ts + i * 15_000,
            "session_id": "s1",
            "tool": "read_file",
            "decision": "allow",
            "reason": "-",
            "est_read_tokens": 700,
            "est_saved_tokens": 0,
            "is_brief": false
        });
        log.push_str(&rec.to_string());
        log.push('\n');
    }
    std::fs::write(t.join("agy-hook-log.jsonl"), log).unwrap();

    let port: u16 = 17432;
    let mut ch = Command::new(BIN)
        .args(["hud", "--port", &port.to_string()])
        .env("AGY_TEMP", &t)
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));

    let http_req = |req_str: &str| -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(std::time::Duration::from_millis(500))).unwrap();
        s.write_all(req_str.as_bytes()).unwrap();
        let mut buf = [0u8; 4096];
        let mut out = String::new();
        while let Ok(n) = s.read(&mut buf) {
            if n == 0 {
                break;
            }
            out.push_str(&String::from_utf8_lossy(&buf[..n]));
            if out.contains("\r\n\r\n") && out.trim_end().ends_with('}') {
                break;
            }
        }
        out
    };

    let resp = http_req("GET /api/state HTTP/1.0\r\nHost: 127.0.0.1\r\n\r\n");
    let body = resp.split("\r\n\r\n").nth(1).unwrap_or("");
    let st: Value = serde_json::from_str(body).unwrap();
    assert_eq!(st["turns_current"].as_u64(), Some(9), "{body}");
    assert_eq!(st["n_star"].as_u64(), Some(10), "{body}");
    assert_eq!(st["turns_remaining"].as_i64(), Some(1), "{body}");
    assert_eq!(st["status"].as_str(), Some("warn"), "{body}");

    let _ = http_req("POST /api/reset HTTP/1.0\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\n\r\n");
    let resp2 = http_req("GET /api/state HTTP/1.0\r\nHost: 127.0.0.1\r\n\r\n");
    let body2 = resp2.split("\r\n\r\n").nth(1).unwrap_or("");
    let st2: Value = serde_json::from_str(body2).unwrap();
    assert_eq!(st2["turns_current"].as_u64(), Some(0), "{body2}");
    assert_eq!(st2["status"].as_str(), Some("ok"), "{body2}");

    let _ = ch.kill();
    let _ = ch.wait();
}
