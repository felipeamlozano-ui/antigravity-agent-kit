use crate::util::*;
use clap::Subcommand;
use ignore::WalkBuilder;
use regex::Regex;
use rusqlite::{params, Connection};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Instant;

#[derive(Subcommand)]
pub enum MemCmd {
    /// Indexa sÃƒÂ­mbolos (incremental).
    Index,
    Remember {
        #[arg(long)]
        kind: String,
        #[arg(long, default_value = "")]
        tags: String,
        #[arg(long)]
        text: String,
        #[arg(long, default_value = "")]
        files: String,
        #[arg(long, default_value_t = 1.0)]
        weight: f64,
    },
    Recall {
        query: String,
        #[arg(long, default_value_t = 500)]
        budget: usize,
    },
    Brief {
        #[arg(long, default_value_t = 400)]
        budget: usize,
    },
    Forget {
        id: i64,
    },
    List {
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
}

const KINDS: [&str; 5] = ["decision", "invariant", "bug", "fact", "state"];
const IGN_DIRS: [&str; 12] = [
    ".git", ".agents", ".dart_tool", "build", "node_modules", "__pycache__", ".venv", "venv", "target", "dist", ".idea", ".gradle",
];

pub fn run(root: &Path, cmd: MemCmd) -> Res<()> {
    match cmd {
        MemCmd::Index => index(root),
        MemCmd::Remember { kind, tags, text, files, weight } => remember(root, &kind, &tags, &text, &files, weight),
        MemCmd::Recall { query, budget } => {
            println!("{}", recall(root, &query, budget)?);
            Ok(())
        }
        MemCmd::Brief { budget } => {
            println!("{}", brief(root, budget)?);
            Ok(())
        }
        MemCmd::Forget { id } => {
            let c = open(root)?;
            let n = c.execute("DELETE FROM memories WHERE rowid = ?1", params![id])?;
            println!("removidas: {n}");
            Ok(())
        }
        MemCmd::List { limit } => list(root, limit),
    }
}

pub fn open(root: &Path) -> Res<Connection> {
    let dir = root.join(".agents");
    std::fs::create_dir_all(&dir)?;
    let c = Connection::open(dir.join("memory.db"))?;
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS files(path TEXT PRIMARY KEY, hash TEXT NOT NULL);
         CREATE VIRTUAL TABLE IF NOT EXISTS symbols USING fts5(path, name, kind, signature, summary, start_line UNINDEXED, end_line UNINDEXED, tokenize='unicode61');
         CREATE VIRTUAL TABLE IF NOT EXISTS memories USING fts5(text, tags, kind, files, ts UNINDEXED, weight UNINDEXED, tokenize='unicode61');",
    )?;
    Ok(c)
}

// ---------- sÃƒÂ­mbolos ----------
enum K {
    Fixed(&'static str),
    Grp(usize),
}
struct Rule {
    re: Regex,
    kind: K,
    name: usize,
}
struct Sym {
    name: String,
    kind: String,
    sig: String,
    line: usize,
    indent: usize,
}

fn r(p: &str, kind: K, name: usize) -> Rule {
    Rule { re: Regex::new(p).expect("regex"), kind, name }
}

fn rules_for(lang: &str) -> Vec<Rule> {
    match lang {
        "py" => vec![
            r(r"^(\s*)(?:async\s+)?def\s+(\w+)", K::Fixed("fn"), 2),
            r(r"^(\s*)class\s+(\w+)", K::Fixed("class"), 2),
        ],
        "dart" => vec![
            r(r"^(\s*)(?:(?:abstract|base|final|sealed|interface)\s+)*(class|mixin|enum|extension)\s+(\w+)", K::Grp(2), 3),
            r(r"^()(?:[A-Za-z_][\w<>?,\[\]]*\s+)+(\w+)\s*\([^;]*$", K::Fixed("fn"), 2),
        ],
        "rs" => vec![
            r(
                r#"^(\s*)(?:pub(?:\([^)]*\))?\s+)?(?:(?:async|const|unsafe|default)\s+|extern\s+(?:"[^"]*"\s+)?)*(fn|struct|enum|trait|mod|type)\s+(\w+)"#,
                K::Grp(2),
                3,
            ),
            r(r"^(\s*)(?:unsafe\s+)?impl\b(?:<[^>]*>)?\s+([^{]+?)\s*(?:\{|where|$)", K::Fixed("impl"), 2),
        ],
        "c" => vec![
            r(r"^(\s*)(?:typedef\s+)?(struct|class|enum|union)\s+(\w+)\s*(?:[:{]|$)", K::Grp(2), 3),
            r(r"^()(?:[A-Za-z_][\w:<>,\*&~]*[\s\*&]+)+(\w+)\s*\([^;]*$", K::Fixed("fn"), 2),
        ],
        "js" => vec![
            r(r"^(\s*)(?:export\s+)?(?:default\s+)?(?:async\s+)?function\s*\*?\s*(\w+)", K::Fixed("fn"), 2),
            r(r"^(\s*)(?:export\s+)?(?:default\s+)?(?:abstract\s+)?class\s+(\w+)", K::Fixed("class"), 2),
            r(r"^(\s*)export\s+(?:default\s+)?(?:const|let|var)\s+(\w+)", K::Fixed("const"), 2),
            r(r"^(\s*)(?:export\s+)?(interface|type|enum)\s+(\w+)", K::Grp(2), 3),
        ],
        "java" => vec![
            r(r"^(\s*)(?:(?:public|protected|private|abstract|final|static|sealed)\s+)*(class|interface|enum|record)\s+(\w+)", K::Grp(2), 3),
            r(r"^(\s*)public\s+(?:(?:static|final|synchronized|abstract)\s+)*[\w<>\[\],\.\? ]+?\s+(\w+)\s*\(", K::Fixed("method"), 2),
        ],
        _ => vec![],
    }
}

fn lang_of(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "py" => "py",
        "dart" => "dart",
        "rs" => "rs",
        "c" | "h" | "cpp" | "cc" | "hpp" | "cxx" => "c",
        "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" => "js",
        "java" => "java",
        _ => return None,
    })
}

const KW: [&str; 17] = [
    "if", "for", "while", "switch", "catch", "return", "else", "sizeof", "typedef", "import", "export", "part", "library", "class",
    "mixin", "enum", "extension",
];

fn extract(text: &str, rules: &[Rule]) -> Vec<(Sym, usize)> {
    let mut syms: Vec<Sym> = Vec::new();
    let total = text.lines().count();
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let first = line.trim_start().split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or("");
        for rule in rules {
            if let Some(c) = rule.re.captures(line) {
                let name = c.get(rule.name).map(|m| m.as_str().trim().to_string()).unwrap_or_default();
                if name.is_empty() || KW.contains(&name.as_str()) || (matches!(rule.kind, K::Fixed("fn")) && KW.contains(&first)) {
                    continue;
                }
                let kind = match rule.kind {
                    K::Fixed(k) => k.to_string(),
                    K::Grp(g) => c.get(g).map(|m| m.as_str().to_string()).unwrap_or_default(),
                };
                let mut sig = line.trim();
                if let Some(p) = sig.find('{') {
                    sig = sig[..p].trim_end();
                }
                let sig: String = sig.chars().take(140).collect();
                let indent = c.get(1).map(|m| m.as_str().len()).unwrap_or(0);
                syms.push(Sym { name, kind, sig, line: i + 1, indent });
                break;
            }
        }
    }
    let mut out = Vec::with_capacity(syms.len());
    for i in 0..syms.len() {
        let end = syms[i + 1..]
            .iter()
            .find(|n| n.indent <= syms[i].indent)
            .map(|n| n.line.saturating_sub(1).max(syms[i].line))
            .unwrap_or(total.max(syms[i].line));
        out.push(end);
    }
    syms.into_iter().zip(out).collect()
}

fn index(root: &Path) -> Res<()> {
    let t0 = Instant::now();
    let mut c = open(root)?;
    let mut existing: HashMap<String, String> = HashMap::new();
    {
        let mut st = c.prepare("SELECT path, hash FROM files")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for x in rows {
            let (p, h) = x?;
            existing.insert(p, h);
        }
    }
    let mut rules: HashMap<&str, Vec<Rule>> = HashMap::new();
    let mut seen: HashSet<String> = HashSet::new();
    let (mut changed, mut same) = (0usize, 0usize);
    let tx = c.transaction()?;
    let walker = WalkBuilder::new(root)
        .require_git(false)
        .filter_entry(|e| {
            if e.depth() == 0 {
                return true;
            }
            if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                let n = e.file_name().to_string_lossy();
                return !IGN_DIRS.contains(&n.as_ref());
            }
            true
        })
        .build();
    for ent in walker.flatten() {
        if !ent.file_type().map(|t| t.is_file()).unwrap_or(false) {
            continue;
        }
        let ext = ent.path().extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let lang = match lang_of(&ext) {
            Some(l) => l,
            None => continue,
        };
        if ent.metadata().map(|m| m.len() > 1_000_000).unwrap_or(true) {
            continue;
        }
        let bytes = match std::fs::read(ent.path()) {
            Ok(b) => b,
            Err(_) => continue,
        };
        let rel = ent.path().strip_prefix(root).unwrap_or(ent.path()).to_string_lossy().replace('\\', "/");
        let hash = blake3::hash(&bytes).to_hex().to_string();
        seen.insert(rel.clone());
        let known = existing.get(&rel);
        if known == Some(&hash) {
            same += 1;
            continue;
        }
        changed += 1;
        if known.is_some() {
            tx.execute("DELETE FROM symbols WHERE path = ?1", params![rel])?;
        }
        let text = String::from_utf8_lossy(&bytes);
        let rs = rules.entry(lang).or_insert_with(|| rules_for(lang));
        let stem = Path::new(&rel).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        {
            let mut ins = tx.prepare_cached(
                "INSERT INTO symbols(path,name,kind,signature,summary,start_line,end_line) VALUES (?1,?2,?3,?4,?5,?6,?7)",
            )?;
            for (s, end) in extract(&text, rs) {
                let summary = format!("{} {}", split_words(&s.name), split_words(&stem));
                ins.execute(params![rel, s.name, s.kind, s.sig, summary, s.line as i64, end as i64])?;
            }
        }
        tx.execute("INSERT OR REPLACE INTO files(path,hash) VALUES (?1,?2)", params![rel, hash])?;
    }
    let mut removed = 0usize;
    for p in existing.keys().filter(|p| !seen.contains(*p)) {
        tx.execute("DELETE FROM symbols WHERE path = ?1", params![p])?;
        tx.execute("DELETE FROM files WHERE path = ?1", params![p])?;
        removed += 1;
    }
    tx.commit()?;
    let n: i64 = c.query_row("SELECT count(*) FROM symbols", [], |r| r.get(0))?;
    println!(
        "indexado: arquivos={} novos/modificados={} inalterados={} removidos={} simbolos={} tempo_ms={}",
        seen.len(),
        changed,
        same,
        removed,
        n,
        t0.elapsed().as_millis()
    );
    Ok(())
}

// ---------- memÃƒÂ³rias ----------
fn remember(root: &Path, kind: &str, tags: &str, text: &str, files: &str, weight: f64) -> Res<()> {
    if !KINDS.contains(&kind) {
        return Err(KitError::Msg(format!("kind invÃƒÂ¡lido: {kind} (use {})", KINDS.join("|"))));
    }
    let c = open(root)?;
    let ts = chrono::Utc::now().to_rfc3339();
    c.execute(
        "INSERT INTO memories(text,tags,kind,files,ts,weight) VALUES (?1,?2,?3,?4,?5,?6)",
        params![text, tags, kind, files, ts, weight.to_string()],
    )?;
    println!("ok id={}", c.last_insert_rowid());
    Ok(())
}

fn list(root: &Path, limit: usize) -> Res<()> {
    let c = open(root)?;
    let mut st = c.prepare("SELECT rowid, kind, ts, tags, text FROM memories ORDER BY rowid DESC LIMIT ?1")?;
    let rows = st.query_map(params![limit as i64], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?))
    })?;
    for x in rows {
        let (id, k, ts, tags, text) = x?;
        let t: String = text.replace('\n', " ").chars().take(100).collect();
        println!("{id} | {k} | {} | {tags} | {t}", &ts[..ts.len().min(10)]);
    }
    Ok(())
}

fn kind_params(kind: &str) -> (f64, f64) {
    // (peso, lambda por dia)
    match kind {
        "invariant" => (2.0, 0.0),
        "decision" => (1.8, 0.005),
        "bug" => (1.2, 0.02),
        "state" => (1.0, 0.05),
        _ => (0.8, 0.03),
    }
}

fn fts_query(q: &str) -> Option<String> {
    let mut seen = HashSet::new();
    let mut parts = Vec::new();
    for w in split_words(q).split_whitespace() {
        if !seen.insert(w.to_string()) {
            continue;
        }
        parts.push(format!("\"{w}\""));
        if w.chars().count() >= 4 {
            parts.push(format!("\"{w}\"*"));
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" OR "))
    }
}

struct Cand {
    sec: usize,
    line: String,
    score: f64,
}

fn render(sec0: &[&str], sec1: &[&str]) -> String {
    let mut out = String::new();
    if !sec0.is_empty() {
        out.push_str("[DECISIONS/INVARIANTS]\n");
        for l in sec0 {
            out.push_str(l);
            out.push('\n');
        }
    }
    if !sec1.is_empty() {
        out.push_str("[SYMBOLS]\n");
        for l in sec1 {
            out.push_str(l);
            out.push('\n');
        }
    }
    out.trim_end().to_string()
}

pub fn recall(root: &Path, query: &str, budget: usize) -> Res<String> {
    let q = match fts_query(query) {
        Some(q) => q,
        None => return Ok("(consulta vazia)".into()),
    };
    let c = open(root)?;
    let now = chrono::Utc::now();
    let mut raw: Vec<(usize, String, f64, f64)> = Vec::new(); // sec, line, bm, factor
    {
        let mut st = c.prepare(
            "SELECT rowid, kind, text, files, ts, weight, bm25(memories) FROM memories WHERE memories MATCH ?1 ORDER BY bm25(memories) LIMIT 50",
        )?;
        let rows = st.query_map(params![q], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, f64>(6)?,
            ))
        })?;
        for x in rows {
            let (id, kind, text, files, ts, w, bm) = x?;
            let age = chrono::DateTime::parse_from_rfc3339(&ts)
                .map(|d| (now - d.with_timezone(&chrono::Utc)).num_seconds() as f64 / 86400.0)
                .unwrap_or(0.0)
                .max(0.0);
            let (kw, lam) = kind_params(&kind);
            let uw: f64 = w.parse().unwrap_or(1.0);
            let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let line = if files.is_empty() {
                format!("[{}#{}] {}", kind, id, flat)
            } else {
                format!("[{}#{}] {} ({})", kind, id, flat, files)
            };
            raw.push((0, line, -bm, kw * uw * (-lam * age).exp()));
        }
    }
    {
        let mut st = c.prepare(
            "SELECT path, signature, start_line, end_line, bm25(symbols) FROM symbols WHERE symbols MATCH ?1 ORDER BY bm25(symbols) LIMIT 50",
        )?;
        let rows = st.query_map(params![q], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?, r.get::<_, f64>(4)?))
        })?;
        for x in rows {
            let (p, sig, s, e, bm) = x?;
            raw.push((1, format!("{p}:L{s}-L{e} {sig}"), -bm, 1.0));
        }
    }
    let maxbm = raw.iter().map(|x| x.2).fold(0.0_f64, f64::max);
    let mut cands: Vec<Cand> = raw
        .into_iter()
        .map(|(sec, line, bm, f)| {
            let norm = if maxbm > 0.0 { (bm / maxbm).max(0.01) } else { 1.0 };
            let score = norm * f / (tokens(&line).max(1) as f64);
            Cand { sec, line, score }
        })
        .collect();
    cands.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    let (mut s0, mut s1): (Vec<&str>, Vec<&str>) = (vec![], vec![]);
    for cd in &cands {
        let mut t0 = s0.clone();
        let mut t1 = s1.clone();
        if cd.sec == 0 { t0.push(&cd.line) } else { t1.push(&cd.line) }
        if tokens(&render(&t0, &t1)) <= budget {
            s0 = t0;
            s1 = t1;
        }
    }
    let out = render(&s0, &s1);
    Ok(if out.is_empty() { "(sem resultados)".into() } else { out })
}

fn estado_atual(root: &Path) -> Vec<String> {
    let t = std::fs::read_to_string(root.join("AGENTS.md")).unwrap_or_default();
    let mut on = false;
    let mut v = Vec::new();
    for l in t.lines() {
        if l.trim().eq_ignore_ascii_case("# Estado Atual") {
            on = true;
            continue;
        }
        if on {
            if l.starts_with('#') {
                break;
            }
            if !l.trim().is_empty() && !l.contains("(preencher)") {
                v.push(l.trim_end().to_string());
            }
        }
    }
    v.truncate(15);
    v
}

fn latest(c: &Connection, kind: &str, n: usize) -> Res<Vec<String>> {
    let mut st = c.prepare("SELECT rowid, text FROM memories WHERE kind = ?1 ORDER BY rowid DESC LIMIT ?2")?;
    let rows = st.query_map(params![kind, n as i64], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
    let mut v = Vec::new();
    for x in rows {
        let (id, t) = x?;
        v.push(format!("#{id} {}", t.split_whitespace().collect::<Vec<_>>().join(" ")));
    }
    Ok(v)
}

pub fn brief(root: &Path, budget: usize) -> Res<String> {
    let c = open(root)?;
    let mut secs: Vec<(&str, Vec<String>)> = vec![
        ("[ESTADO ATUAL]", estado_atual(root)),
        ("[STATE]", latest(&c, "state", 1)?),
        ("[INVARIANTS]", latest(&c, "invariant", 5)?),
        ("[DECISIONS]", latest(&c, "decision", 5)?),
    ];
    let git = std::process::Command::new("git")
        .args(["-C", &root.to_string_lossy(), "status", "-sb", "-uno"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).lines().take(8).map(String::from).collect::<Vec<_>>())
        .unwrap_or_default();
    secs.push(("[CHANGED]", git));
    let mut out = String::new();
    for (h, lines) in secs {
        let mut first = true;
        for l in lines {
            let add = if first { format!("{h}\n{l}\n") } else { format!("{l}\n") };
            if tokens(&format!("{out}{add}")) <= budget {
                out.push_str(&add);
                first = false;
            }
        }
    }
    let out = out.trim_end().to_string();
    Ok(if out.is_empty() { "(memÃƒÂ³ria vazia)".into() } else { out })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn extracts_python_and_rust() {
        let py = extract("class A:\n    def f(self):\n        pass\n\ndef g():\n    pass\n", &rules_for("py"));
        assert_eq!(py.len(), 3);
        assert_eq!(py[0].0.name, "A");
        assert_eq!(py[0].1, 4);
        let rs = extract("pub struct S;\nimpl S {\n    pub fn new() -> Self { S }\n}\n", &rules_for("rs"));
        for (s,_) in &rs { eprintln!("SYM {} {} {}", s.name, s.kind, s.line); } assert_eq!(rs.len(), 3);
    }
}
