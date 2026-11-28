use crate::stats::{compute_metrics, parse_events_from, LogEvent};
use crate::util::*;
use serde::Serialize;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tiny_http::{Header, Method, Response, Server, StatusCode};

const HTML: &str = include_str!("hud.html");

#[derive(Serialize)]
struct HudState {
    turns_current: u64,
    n_star: u64,
    turns_remaining: i64,
    tokens_saved: u64,
    q_solo: f64,
    q_baseline: f64,
    savings_pct: f64,
    status: &'static str,
    ide_closed: bool,
}

struct Tracker {
    log_path: PathBuf,
    offset: u64,
    events: Vec<LogEvent>,
    warned_session: bool,
}

impl Tracker {
    fn new() -> Self {
        let log_path = temp_dir().join("agy-hook-log.jsonl");
        let mut t = Self { log_path, offset: 0, events: Vec::new(), warned_session: false };
        t.refresh();
        t
    }

    fn refresh(&mut self) {
        let meta = match std::fs::metadata(&self.log_path) {
            Ok(m) => m,
            Err(_) => return,
        };
        if meta.len() < self.offset {
            self.offset = 0;
            self.events.clear();
        }
        if meta.len() == self.offset {
            return;
        }
        if let Ok(mut f) = std::fs::File::open(&self.log_path) {
            if f.seek(SeekFrom::Start(self.offset)).is_ok() {
                let mut buf = String::new();
                if f.read_to_string(&mut buf).is_ok() {
                    self.offset = meta.len();
                    let new_evs = parse_events_from(&buf);
                    if new_evs.iter().any(|e| e.is_brief) {
                        self.warned_session = false;
                    }
                    self.events.extend(new_evs);
                    if self.events.len() > 2000 {
                        let drain = self.events.len() - 1000;
                        self.events.drain(0..drain);
                    }
                }
            }
        }
    }

    fn reset(&mut self) {
        self.events.clear();
        self.offset = std::fs::metadata(&self.log_path).map(|m| m.len()).unwrap_or(0);
        self.warned_session = false;
    }

    fn state(&mut self, ide_closed: bool) -> HudState {
        self.refresh();
        let m = compute_metrics(&self.events, 15000.0, 0.80, 450.0, 700.0, 400.0);
        let status = if m.turns_remaining <= 0 && m.turns_current > 0 {
            "reset"
        } else if m.turns_remaining == 1 && m.turns_current > 0 {
            if !self.warned_session {
                self.warned_session = true;
                toast_warn();
            }
            "warn"
        } else {
            if m.turns_remaining > 1 {
                self.warned_session = false;
            }
            "ok"
        };
        HudState {
            turns_current: m.turns_current,
            n_star: m.n_star,
            turns_remaining: m.turns_remaining,
            tokens_saved: m.tokens_saved,
            q_solo: m.q_solo,
            q_baseline: m.q_baseline,
            savings_pct: m.savings_pct,
            status,
            ide_closed,
        }
    }
}

fn toast_warn() {
    if std::env::var_os("AGY_TEMP").is_some() {
        return;
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::Stdio;
        let ps = "[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] > $null; \
                  $t = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02); \
                  $n = $t.GetElementsByTagName('text'); \
                  $n.Item(0).AppendChild($t.CreateTextNode('agy-kit HUD')) > $null; \
                  $n.Item(1).AppendChild($t.CreateTextNode('FALTA 1 TURNO PARA N* — SALVE A MEMORIA')) > $null; \
                  [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('agy-kit').Show([Windows.UI.Notifications.ToastNotification]::new($t))";
        let _ = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", ps])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(0x08000000 | 0x00000008)
            .spawn();
    }
}

pub fn find_browser() -> Option<String> {
    let candidates = [
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
    ];
    for c in candidates {
        if std::path::Path::new(c).exists() {
            return Some(c.to_string());
        }
    }
    for name in ["msedge.exe", "chrome.exe"] {
        if std::process::Command::new("where").arg(name).output().map(|o| o.status.success()).unwrap_or(false) {
            return Some(name.to_string());
        }
    }
    None
}

pub fn open_app_window(port: u16) {
    if let Some(browser) = find_browser() {
        let mut cmd = std::process::Command::new(browser);
        cmd.args([
            &format!("--app=http://127.0.0.1:{port}"),
            "--new-window",
            "--window-size=420,380",
        ]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000 | 0x00000008);
        }
        let _ = cmd.spawn();
    }
}

pub fn serve(port: u16, stop: Arc<AtomicBool>, ide_closed: Arc<AtomicBool>) -> Res<()> {
    let addr = format!("127.0.0.1:{port}");
    let server = Server::http(&addr).map_err(|e| KitError::Msg(format!("hud bind {addr}: {e}")))?;
    let tracker = Arc::new(Mutex::new(Tracker::new()));

    while !stop.load(Ordering::Relaxed) {
        let req = match server.recv_timeout(Duration::from_millis(250)) {
            Ok(Some(r)) => r,
            Ok(None) => continue,
            Err(_) => break,
        };
        let url = req.url().split('?').next().unwrap_or("/");
        match (req.method(), url) {
            (Method::Get, "/") => {
                let h = Header::from_bytes("Content-Type", "text/html; charset=utf-8").unwrap();
                let _ = req.respond(Response::from_string(HTML).with_header(h));
            }
            (Method::Get, "/api/state") => {
                let closed = ide_closed.load(Ordering::Relaxed);
                let json = {
                    let mut tr = tracker.lock().unwrap();
                    serde_json::to_string(&tr.state(closed)).unwrap_or_else(|_| "{}".into())
                };
                let h1 = Header::from_bytes("Content-Type", "application/json; charset=utf-8").unwrap();
                let h2 = Header::from_bytes("Cache-Control", "no-store").unwrap();
                let _ = req.respond(Response::from_string(json).with_header(h1).with_header(h2));
            }
            (Method::Post, "/api/reset") => {
                tracker.lock().unwrap().reset();
                let h = Header::from_bytes("Content-Type", "application/json").unwrap();
                let _ = req.respond(Response::from_string(r#"{"ok":true}"#).with_header(h));
            }
            _ => {
                let _ = req.respond(Response::empty(StatusCode(404)));
            }
        }
    }
    Ok(())
}

pub fn run_standalone(port: u16, open_app: bool) -> Res<()> {
    if open_app {
        open_app_window(port);
    }
    let stop = Arc::new(AtomicBool::new(false));
    let closed = Arc::new(AtomicBool::new(false));
    serve(port, stop, closed)
}
