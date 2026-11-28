use crate::util::*;
use serde::Serialize;
use serde_json::Value;
use std::path::Path;

#[derive(Serialize, Clone)]
pub struct SessionMetrics {
    pub events: usize,
    pub large_blocks: usize,
    pub large_saved: u64,
    pub reread_blocks: usize,
    pub reread_saved: u64,
    pub sensitive_blocks: usize,
    pub tokens_saved: u64,
    pub turns_current: u64,
    pub r_avg: f64,
    pub q_solo: f64,
    pub q_baseline: f64,
    pub savings_pct: f64,
    pub n_star: u64,
    pub turns_remaining: i64,
}

#[derive(Clone)]
pub struct LogEvent {
    pub ts_ms: u64,
    pub session_id: String,
    pub decision: String,
    pub reason: String,
    pub est_read_tokens: f64,
    pub est_saved_tokens: f64,
    pub is_brief: bool,
}

pub fn parse_events_from(text: &str) -> Vec<LogEvent> {
    text.lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .map(|v| LogEvent {
            ts_ms: v["ts_ms"].as_u64().unwrap_or_else(|| v["ts"].as_u64().unwrap_or(0) * 1000),
            session_id: v["session_id"].as_str().unwrap_or("default").to_string(),
            decision: v["decision"].as_str().unwrap_or("allow").to_string(),
            reason: v["reason"].as_str().unwrap_or("-").to_string(),
            est_read_tokens: v["est_read_tokens"]
                .as_f64()
                .or_else(|| v["estimated_tokens_returned"].as_f64())
                .unwrap_or(0.0),
            est_saved_tokens: v["est_saved_tokens"]
                .as_f64()
                .or_else(|| v["estimated_tokens_saved"].as_f64())
                .unwrap_or(0.0),
            is_brief: v["is_brief"].as_bool().unwrap_or(false),
        })
        .collect()
}

/// Calcula métricas da sessão atual a partir de eventos (agrupando rajadas <= 10s como 1 turno).
pub fn compute_metrics(events: &[LogEvent], csys: f64, alpha: f64, o_bar: f64, r_default: f64, presume: f64) -> SessionMetrics {
    let mut start = 0usize;
    let mut cur_sid = events.last().map(|e| e.session_id.as_str()).unwrap_or("");
    for (i, ev) in events.iter().enumerate().rev() {
        if ev.session_id != cur_sid {
            start = i + 1;
            break;
        }
        if ev.is_brief {
            start = i;
            break;
        }
        if i > 0 && ev.ts_ms.saturating_sub(events[i - 1].ts_ms) >= 7200 * 1000 {
            start = i;
            break;
        }
        cur_sid = &ev.session_id;
    }
    let ses = &events[start.min(events.len())..];

    let mut turns = 0u64;
    let mut last_ts = 0u64;
    let (mut large_blocks, mut reread_blocks, mut sensitive_blocks) = (0usize, 0usize, 0usize);
    let (mut large_saved, mut reread_saved) = (0.0_f64, 0.0_f64);
    let (mut allow_sum, mut allow_cnt) = (0.0_f64, 0usize);

    for ev in ses {
        if turns == 0 || ev.ts_ms.saturating_sub(last_ts) > 10_000 {
            turns += 1;
        }
        last_ts = ev.ts_ms;
        match ev.reason.as_str() {
            "large" => {
                large_blocks += 1;
                large_saved += ev.est_saved_tokens;
            }
            "reread" => {
                reread_blocks += 1;
                reread_saved += ev.est_saved_tokens;
            }
            "sensitive" => sensitive_blocks += 1,
            _ => {}
        }
        if ev.decision == "allow" && ev.est_read_tokens > 0.0 {
            allow_sum += ev.est_read_tokens;
            allow_cnt += 1;
        }
    }

    let r_avg = if allow_cnt > 0 { allow_sum / allow_cnt as f64 } else { r_default };
    let saved_total = large_saved + reread_saved;
    let n_f = (turns.max(1)) as f64;
    let s_turn = saved_total / n_f;

    let q_fn = |n: f64, rr: f64| -> f64 {
        csys * (1.0 + (1.0 - alpha) * (n - 1.0))
            + (n * (n - 1.0) / 2.0) * (1.0 - alpha) * (o_bar + rr)
            + n * (rr + 4.0 * o_bar)
    };
    let q_solo = q_fn(n_f, r_avg);
    let q_baseline = q_fn(n_f, r_avg + s_turn);
    let savings_pct = if q_baseline > 0.0 { (1.0 - q_solo / q_baseline) * 100.0 } else { 0.0 };

    let raw_n_star = ((2.0 * alpha * csys + 2.0 * presume) / ((1.0 - alpha) * (o_bar + r_avg))).sqrt();
    let n_star = (raw_n_star.round() as i64).clamp(5, 22) as u64;
    let turns_remaining = n_star as i64 - turns as i64;

    SessionMetrics {
        events: ses.len(),
        large_blocks,
        large_saved: large_saved as u64,
        reread_blocks,
        reread_saved: reread_saved as u64,
        sensitive_blocks,
        tokens_saved: saved_total as u64,
        turns_current: turns,
        r_avg,
        q_solo,
        q_baseline,
        savings_pct,
        n_star,
        turns_remaining,
    }
}

pub fn run(csys: f64, alpha: f64, o_bar: f64, r_default: f64, presume: f64, root: &Path) -> Res<()> {
    if !(0.0..1.0).contains(&alpha) {
        return Err(KitError::Msg("alpha deve estar em [0,1)".into()));
    }
    let log = temp_dir().join("agy-hook-log.jsonl");
    let text = std::fs::read_to_string(&log).unwrap_or_default();
    let events = parse_events_from(&text);
    let m = compute_metrics(&events, csys, alpha, o_bar, r_default, presume);

    println!("| Métrica | Valor |\n|---|---|");
    println!("| Eventos guard (sessão) | {} |", m.events);
    println!("| Bloqueios arquivo grande | {} ({} tok) |", m.large_blocks, m.large_saved);
    println!("| Bloqueios anti-releitura | {} ({} tok) |", m.reread_blocks, m.reread_saved);
    println!("| Bloqueios sensíveis | {} |", m.sensitive_blocks);
    println!("| Tokens economizados (total) | {} |", m.tokens_saved);
    println!("| Turnos N | {} |", m.turns_current);
    println!("| R médio (tok/turno) | {:.0} |", m.r_avg);
    println!("| Q_solo(N) otimizado | {:.0} |", m.q_solo);
    println!("| Q_base(N) sem otimização | {:.0} |", m.q_baseline);
    println!("| Redução | {:.1}% |", m.savings_pct);
    println!("| N* ótimo (Csys={csys}, α={alpha}) | {} |", m.n_star);
    println!(
        "| Recomendação | {} |",
        if m.turns_remaining <= 0 {
            "RESETAR contexto: `agy-kit mem remember` + atualizar `# Estado Atual`".to_string()
        } else if m.turns_remaining == 1 {
            "ATENÇÃO: falta 1 turno para N* — salve memória e prepare novo chat".to_string()
        } else {
            format!("continuar ({} turnos restantes até N*)", m.turns_remaining)
        }
    );
    let db = root.join(".agents").join("memory.db");
    if db.exists() {
        let c = rusqlite::Connection::open(&db)?;
        let mems: i64 = c.query_row("SELECT count(*) FROM memories", [], |r| r.get(0)).unwrap_or(0);
        let syms: i64 = c.query_row("SELECT count(*) FROM symbols", [], |r| r.get(0)).unwrap_or(0);
        let files: i64 = c.query_row("SELECT count(*) FROM files", [], |r| r.get(0)).unwrap_or(0);
        println!("| memory.db | {mems} memórias, {syms} símbolos, {files} arquivos |");
    }
    Ok(())
}
