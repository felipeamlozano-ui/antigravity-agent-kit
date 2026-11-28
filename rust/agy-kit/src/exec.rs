use crate::util::*;
use regex::Regex;
use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::process::Command;

const FOOTER: &str = "[log completo: .agents/last-cmd.log]";

fn shell_quote(a: &str) -> String {
    if a.contains(' ') || a.contains('"') {
        format!("'{}'", a.replace('\'', "''"))
    } else {
        a.to_string()
    }
}

fn powershell(cmdline: &str) -> Command {
    if cfg!(windows) {
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-NonInteractive", "-Command", cmdline]);
        c
    } else {
        let mut c = Command::new("sh");
        c.args(["-c", cmdline]);
        c
    }
}

pub fn run(max_tokens: usize, cmd: Vec<String>) -> Res<()> {
    let output = if cmd.len() == 1 {
        powershell(&cmd[0]).output()?
    } else {
        match Command::new(&cmd[0]).args(&cmd[1..]).output() {
            Ok(o) => o,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                let line = cmd.iter().map(|a| shell_quote(a)).collect::<Vec<_>>().join(" ");
                powershell(&line).output()?
            }
            Err(e) => return Err(e.into()),
        }
    };
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    let err = String::from_utf8_lossy(&output.stderr);
    if !err.is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&err);
    }
    let _ = std::fs::create_dir_all(".agents");
    let _ = std::fs::write(".agents/last-cmd.log", &text);
    let (out, trunc) = compress(&text, max_tokens);
    println!("{out}");
    if trunc {
        println!("{FOOTER}");
    }
    std::process::exit(output.status.code().unwrap_or(1));
}

pub fn compress(text: &str, max_tokens: usize) -> (String, bool) {
    let mut lines: Vec<String> = Vec::new();
    let mut prev: Option<String> = None;
    let mut n = 0usize;
    let flush = |lines: &mut Vec<String>, prev: &Option<String>, n: usize| {
        if let Some(p) = prev {
            let p: String = p.chars().take(200).collect();
            lines.push(if n > 1 { format!("{p} [x{n}]") } else { p });
        }
    };
    for l in text.lines() {
        let l = l.trim_end();
        if prev.as_deref() == Some(l) {
            n += 1;
        } else {
            flush(&mut lines, &prev, n);
            prev = Some(l.to_string());
            n = 1;
        }
    }
    flush(&mut lines, &prev, n);
    let full = lines.join("\n");
    if tokens(&full) <= max_tokens {
        return (full, false);
    }
    let total_chars = max_tokens * 4;
    let reserve = FOOTER.len() + 1 + 3 * 28;
    let budget = total_chars.saturating_sub(reserve);
    let n = lines.len();
    let cost = |i: usize| lines[i].chars().count() + 1;
    let mut sel: BTreeSet<usize> = BTreeSet::new();
    let mut prio: BTreeSet<usize> = BTreeSet::new();
    let mut used = 0usize;
    let (hb, tb) = (budget / 4, budget / 4);
    let mut hu = 0;
    for i in 0..n {
        if hu + cost(i) > hb {
            break;
        }
        hu += cost(i);
        sel.insert(i);
    }
    let mut tu = 0;
    for i in (0..n).rev() {
        if tu + cost(i) > tb || sel.contains(&i) {
            break;
        }
        tu += cost(i);
        sel.insert(i);
    }
    used += hu + tu;
    let re = Regex::new(r"(?i)\b(error|fail(ed|ure|s)?|exception|traceback|panic(ked)?)\b|error\[E").unwrap();
    for i in 0..n {
        if sel.contains(&i) || !re.is_match(&lines[i]) {
            continue;
        }
        if used + cost(i) <= budget {
            used += cost(i);
            sel.insert(i);
            prio.insert(i);
        }
    }
    let build = |sel: &BTreeSet<usize>| -> String {
        let mut out = String::new();
        let mut last: Option<usize> = None;
        for &i in sel {
            let gap = match last {
                None => i,
                Some(l) => i - l - 1,
            };
            if gap > 0 {
                out.push_str(&format!("[... {gap} omitidas]\n"));
            }
            out.push_str(&lines[i]);
            out.push('\n');
            last = Some(i);
        }
        let tail = n - 1 - last.map(|l| l).unwrap_or(0);
        if last.is_some() && tail > 0 {
            out.push_str(&format!("[... {tail} omitidas]\n"));
        }
        out.push_str(FOOTER);
        out
    };
    let mut out = build(&sel);
    while tokens(&out) > max_tokens && !sel.is_empty() {
        let victim = prio.iter().next_back().copied().or_else(|| sel.iter().next_back().copied()).unwrap();
        prio.remove(&victim);
        sel.remove(&victim);
        out = build(&sel);
    }
    // footer é impresso por run(); remove daqui para não duplicar
    let out = out.trim_end_matches(FOOTER).trim_end().to_string();
    (out, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn collapses_and_truncates() {
        let mut t = String::new();
        for _ in 0..50 {
            t.push_str("same\n");
        }
        for i in 0..400 {
            t.push_str(&format!("linha {i}\n"));
        }
        t.push_str("ERROR: boom\n");
        for i in 0..100 {
            t.push_str(&format!("fim {i}\n"));
        }
        let (o, tr) = compress(&t, 100);
        assert!(tr);
        assert!(o.contains("same [x50]"));
        assert!(o.contains("ERROR: boom"));
        assert!(tokens(&o) + tokens(FOOTER) <= 100 + 1);
    }
}
