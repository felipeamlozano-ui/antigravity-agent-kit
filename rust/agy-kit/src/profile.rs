use crate::util::*;
use std::path::Path;

const DEEP: &str = r#"{
  "mcpServers": {
    "serena": { "command": "uvx", "args": ["--from", "git+https://github.com/oraios/serena", "serena", "start-mcp-server", "--context", "ide-assistant"] },
    "context7": { "command": "npx", "args": ["-y", "@upstash/context7-mcp"] },
    "graphify": { "command": "graphify", "args": ["serve"] }
  }
}
"#;

pub fn switch(name: &str, target: &Path) -> Res<()> {
    let body: &str = match name {
        "minimal" => "{\n  \"mcpServers\": {}\n}\n",
        "deep" => DEEP,
        "fullstack-mobile-web" => include_str!("../../../profiles/fullstack-mobile-web/.agents/mcp_config.json"),
        "gamedev-systems" => include_str!("../../../profiles/gamedev-systems/.agents/mcp_config.json"),
        "multiagent-orchestrator" => include_str!("../../../profiles/multiagent-orchestrator/.agents/mcp_config.json"),
        "minimal-study" => include_str!("../../../profiles/minimal-study/.agents/mcp_config.json"),
        other => {
            return Err(KitError::Msg(format!(
                "perfil desconhecido: {other} (minimal|deep|fullstack-mobile-web|gamedev-systems|multiagent-orchestrator|minimal-study)"
            )))
        }
    };
    let dir = target.join(".agents");
    std::fs::create_dir_all(&dir)?;
    let f = dir.join("mcp_config.json");
    if f.exists() {
        let bak = dir.join(format!("mcp_config.json.bak-{}", chrono::Local::now().format("%Y%m%d-%H%M%S")));
        std::fs::copy(&f, &bak)?;
        println!("backup: {}", bak.display());
    }
    std::fs::write(&f, body)?;
    println!("perfil '{name}' aplicado em {}", f.display());
    Ok(())
}
