// Ponte com o VS Code aberto (vscode-ponte.js): o Claude das conversas do painel enxerga o que a extensão do Claude
// Code no VS Code oferece (erros, seleção, abas). Canal local ~/.claude/ide/<porta>.lock, WebSocket com token.
use crate::js::*;
use serde_json::{json, Value as V};

const PERMITIDAS: &[&str] = &["getDiagnostics", "getCurrentSelection", "getLatestSelection", "getOpenEditors", "openFile", "getWorkspaceFolders"];

struct Trava { porta: u16, token: String, m: f64 }
fn travas_da_pasta(cwd: &str) -> Vec<Trava> {
    let pasta = join(&join(&crate::perfis::home(), ".claude"), "ide");
    let alvo = resolve(".", cwd).to_lowercase();
    let Ok(l) = std::fs::read_dir(&pasta) else { return vec![] };
    let mut v: Vec<Trava> = l.flatten().filter_map(|e| {
        let nome = e.file_name().to_string_lossy().to_string();
        let porta: u16 = nome.strip_suffix(".lock")?.parse().ok()?;
        let j = parse(&std::fs::read_to_string(e.path()).ok()?)?;
        let token = gs(&j, &["authToken"]);
        let pastas: Vec<String> = j["workspaceFolders"].as_array().map(|a| a.iter().map(|w| resolve(".", &s(w)).to_lowercase()).collect()).unwrap_or_default();
        if token.is_empty() || !pastas.iter().any(|p| alvo == *p || alvo.starts_with(&format!("{}\\", p))) { return None; }
        Some(Trava { porta, token, m: e.metadata().map(|m| mtime_ms(&m)).unwrap_or(0.0) })
    }).collect();
    v.sort_by(|a, b| b.m.partial_cmp(&a.m).unwrap());
    v
}
fn chama_em(t: &Trava, ferramenta: &str, args: &V) -> Result<String, String> {
    use tungstenite::client::IntoClientRequest;
    let mut pedido = format!("ws://127.0.0.1:{}", t.porta).into_client_request().map_err(|e| e.to_string())?;
    pedido.headers_mut().insert("x-claude-code-ide-authorization", t.token.parse().map_err(|_| "token inválido".to_string())?);
    let fluxo = std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], t.porta).into(), std::time::Duration::from_secs(5)).map_err(|e| format!("ECONNREFUSED {}", e))?;
    fluxo.set_read_timeout(Some(std::time::Duration::from_secs(15))).ok();
    let (mut ws, _) = tungstenite::client(pedido, fluxo).map_err(|e| e.to_string())?;
    let espera = |ws: &mut tungstenite::WebSocket<std::net::TcpStream>, id: i64| -> Result<V, String> {
        loop {
            let m = ws.read().map_err(|_| "O VS Code não respondeu.".to_string())?;
            let Ok(t) = m.into_text() else { continue };
            let Some(d) = parse(&t) else { continue };
            if d["id"] == json!(id) { return if tru(&d["error"]) { Err(if gt(&d, &["error", "message"]) { gs(&d, &["error", "message"]) } else { "erro".into() }) } else { Ok(d["result"].clone()) }; }
        }
    };
    let manda = |ws: &mut tungstenite::WebSocket<std::net::TcpStream>, v: V| ws.send(tungstenite::Message::text(v.to_string())).map_err(|e| e.to_string());
    manda(&mut ws, json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "painel-claude", "version": "1.0.0" } } }))?;
    espera(&mut ws, 1)?;
    manda(&mut ws, json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))?;
    manda(&mut ws, json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": ferramenta, "arguments": args } }))?;
    let r = espera(&mut ws, 2)?;
    let _ = ws.close(None);
    Ok(r["content"].as_array().map(|a| a.iter().map(|x| gs(x, &["text"])).collect::<Vec<_>>().join("\n")).unwrap_or_default())
}
// Chama uma ferramenta do VS Code aberto na pasta (None = não há VS Code nela)
pub fn chama(cwd: &str, ferramenta: &str, args: V) -> Result<Option<String>, String> {
    if !PERMITIDAS.contains(&ferramenta) { return Err("Ferramenta do VS Code não permitida pelo painel.".into()); }
    let travas = travas_da_pasta(cwd);
    if travas.is_empty() { return Ok(None); }
    let mut ultimo = String::new();
    for t in travas.iter().take(4) { match chama_em(t, ferramenta, &args) { Ok(r) => return Ok(Some(r)), Err(e) => ultimo = e } }
    if ultimo.contains("ECONNREFUSED") { return Ok(None); }
    Err(if ultimo.is_empty() { "VS Code indisponível.".into() } else { ultimo })
}
pub fn disponivel(cwd: &str) -> bool { !travas_da_pasta(cwd).is_empty() }
