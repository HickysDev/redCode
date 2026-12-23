// Integrações (integracoes.js): GitHub pelo gh (só leitura), hooks configurados e card do Trello da conversa
use crate::js::*;
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Value as V};

fn roda(cmd: &str, args: &[&str], cwd: &str) -> (Option<String>, String) {
    let mut env: std::collections::HashMap<String, String> = std::env::vars().collect();
    if cmd == "gh" { env.extend(crate::perfis_acoes::env_gh()); }
    let mut c = std::process::Command::new(cmd);
    c.args(args).current_dir(cwd).env_clear().envs(&env).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    let f = match crate::processo::sem_janela(&mut c).spawn() { Ok(f) => f, Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Some("ENOENT".into()), String::new()), Err(e) => return (Some(e.to_string()), String::new()) };
    match crate::processo::espera_com_prazo_parcial(f, 20000) {
        Some((o, false)) if o.status.success() => (None, String::from_utf8_lossy(&o.stdout).to_string()),
        Some((o, _)) => (Some(String::from_utf8_lossy(&o.stderr).trim().to_string()), String::from_utf8_lossy(&o.stdout).to_string()),
        None => (Some("falhou".into()), String::new()),
    }
}
pub fn github(cwd: &str) -> Result<V, String> {
    static AUTH: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)auth|login").unwrap());
    let (e, _) = roda("gh", &["--version"], cwd);
    if e.as_deref() == Some("ENOENT") { return Ok(json!({ "disponivel": false, "motivo": "O GitHub CLI (gh) não está instalado. Para ver PRs e CI aqui: instale com \"winget install GitHub.cli\" e entre com \"gh auth login\" (o login é feito por você, no terminal)." })); }
    let (ep, prs) = roda("gh", &["pr", "list", "--state", "all", "--limit", "10", "--json", "number,title,state,headRefName,url,updatedAt,isDraft"], cwd);
    if let Some(e) = ep { return Ok(json!({ "disponivel": false, "motivo": if AUTH.is_match(&e) { "O gh está instalado, mas sem login. Rode \"gh auth login\" no terminal.".to_string() } else { format!("gh: {}", e.split('\n').next().unwrap_or("")) } })); }
    let (er, runs) = roda("gh", &["run", "list", "--limit", "8", "--json", "name,status,conclusion,headBranch,url,createdAt,event"], cwd);
    let ler = |t: &str| parse(if t.is_empty() { "[]" } else { t }).unwrap_or(json!([]));
    Ok(json!({ "disponivel": true, "prs": ler(&prs), "execucoes": if er.is_some() { json!([]) } else { ler(&runs) }, "avisoCi": er.map(|e| format!("Não consegui ler o CI: {}", e.split('\n').next().unwrap_or(""))) }))
}
// Hooks configurados (seus, locais e do projeto): o que roda e quando
pub fn hooks(cwd: &str) -> V {
    let pc = crate::perfis::pasta_claude();
    let mut fontes = vec![("seu", join(&pc, "settings.json")), ("seu (local)", join(&pc, "settings.local.json"))];
    if !cwd.is_empty() { fontes.push(("projeto", join(&join(cwd, ".claude"), "settings.json"))); fontes.push(("projeto (local)", join(&join(cwd, ".claude"), "settings.local.json"))); }
    let mut lista = vec![];
    for (origem, arquivo) in fontes {
        let Some(j) = std::fs::read_to_string(&arquivo).ok().and_then(|t| parse(&t)) else { continue };
        for (evento, grupos) in j["hooks"].as_object().cloned().unwrap_or_default() {
            for g in grupos.as_array().cloned().unwrap_or_default() {
                for hk in g["hooks"].as_array().cloned().unwrap_or_default() {
                    let cmd = if tru(&hk["command"]) { s(&hk["command"]) } else { s(&hk["url"]) };
                    lista.push(json!({ "origem": origem, "arquivo": arquivo, "evento": evento, "matcher": if tru(&g["matcher"]) { g["matcher"].clone() } else { json!("") }, "tipo": hk.get("type").cloned().unwrap_or(V::Null), "comando": fatia(&cmd, 400), "timeout": if tru(&hk["timeout"]) { hk["timeout"].clone() } else { V::Null } }));
                }
            }
        }
    }
    V::Array(lista)
}
// Trello: só aceita endereço de card do trello.com
pub fn valida_trello(url: &V) -> Result<Option<String>, String> {
    static CARD: Lazy<Regex> = Lazy::new(|| Regex::new(r"^/c/[A-Za-z0-9]+").unwrap());
    if url.is_null() || s(url).is_empty() { return Ok(None); }
    let erro = || "Use o endereço do card: https://trello.com/c/…".to_string();
    let t = s(url);
    let resto = t.strip_prefix("https://").ok_or_else(erro)?;
    let (host, caminho) = resto.split_once('/').map(|(h, c)| (h.to_string(), format!("/{}", c))).unwrap_or((resto.to_string(), "/".into()));
    let caminho = caminho.split(['?', '#']).next().unwrap_or("").to_string();
    if host.to_lowercase() != "trello.com" || !CARD.is_match(&caminho) { return Err(erro()); }
    Ok(Some(format!("https://trello.com{}", caminho)))
}
