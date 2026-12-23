// Terminal de verdade (PowerShell, Git Bash ou CMD) para a página, por WebSocket (terminal.js), com ConPTY.
// Só aceita conexão da própria página (Host e Origin locais + token da página) e só em pastas conhecidas.
use crate::js::*;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use portable_pty::{CommandBuilder, PtySize};
use serde_json::Value as V;
use std::collections::HashMap;

const MAXIMO: usize = 8;
static ABERTOS: Lazy<Mutex<HashMap<u64, String>>> = Lazy::new(Default::default);
static SEQ: Lazy<Mutex<u64>> = Lazy::new(Default::default);
pub fn quantos() -> usize { ABERTOS.lock().len() }
pub fn pastas_abertas() -> Vec<String> { ABERTOS.lock().values().cloned().collect() }

pub struct Plano { exe: String, args: Vec<String>, env: HashMap<String, String>, cwd: String, cols: u16, rows: u16, erro: Option<String> }

static BASH: Lazy<Option<String>> = Lazy::new(|| {
    let mut c: Vec<String> = ["ProgramFiles", "ProgramFiles(x86)"].iter().filter_map(|k| std::env::var(k).ok()).map(|p| join(&p, r"Git\bin\bash.exe")).collect();
    if let Ok(l) = std::env::var("LOCALAPPDATA") { c.push(join(&l, r"Programs\Git\bin\bash.exe")); }
    if let Some(o) = crate::processo::roda("where.exe", &["git"], 3000) {
        if let Some(g) = String::from_utf8_lossy(&o.stdout).lines().next() { let g = g.trim(); if !g.is_empty() { c.push(join(&crate::perfis::dirname(&crate::perfis::dirname(g)), r"bin\bash.exe")); } }
    }
    c.into_iter().find(|x| std::path::Path::new(x).is_file())
});
pub fn tem_git_bash() -> bool { BASH.is_some() }

// Confere o pedido de conexão (o "upgrade" do JS); Err = motivo da recusa (vai para o log)
pub fn valida(q: &HashMap<String, String>, host: &str, origem: &str) -> Result<Plano, String> {
    let porta = crate::config::porta();
    if host != format!("127.0.0.1:{}", porta) && host != format!("localhost:{}", porta) { return Err("host".into()); }
    if origem != format!("http://{}", host) { return Err("origem".into()); }
    if q.get("token").map(|t| t.as_str()) != Some(crate::rotas::TOKEN.as_str()) { return Err("token".into()); }
    let g = |k: &str| q.get(k).cloned().unwrap_or_default();
    let mut remoto: Option<(String, Vec<String>)> = None;
    if !g("remoto").is_empty() {
        let sv = crate::remoto::lista(&crate::nucleo::le_dados()).into_iter().find(|r| s(&r["id"]) == g("remoto")).ok_or("servidor remoto")?;
        let pasta = if g("pastaRemota").is_empty() { gs(&sv, &["pastaPadrao"]) } else { g("pastaRemota") };
        remoto = Some(crate::remoto::args_terminal(&sv, &pasta, g("loginRemoto") == "1").map_err(|e| format!("remoto: {}", e))?);
    }
    let cwd = if remoto.is_some() { crate::perfis::home() } else if g("cwd").is_empty() { crate::perfis::home() } else { g("cwd") };
    if remoto.is_none() {
        let alvo = resolve(".", &cwd).to_lowercase();
        let ok_ = crate::nucleo::pasta_conhecida(&mut crate::nucleo::NUCLEO.lock(), &cwd) || alvo == resolve(".", &crate::perfis::home()).to_lowercase();
        if !ok_ { return Err("pasta".into()); }
    }
    if quantos() >= MAXIMO { return Err("limite".into()); }
    let claude = crate::claude_bin::caminho();
    let mut env: HashMap<String, String> = std::env::vars().collect();
    let mut login = false;
    if !g("login").is_empty() {
        static RE: Lazy<regex::Regex> = Lazy::new(|| regex::Regex::new(r"^claude:([a-z0-9-]{1,32})$").unwrap());
        let id = RE.captures(&g("login")).map(|m| m[1].to_string()).ok_or("login")?;
        let pasta = crate::perfis_acoes::pasta_da_conta(&id).ok_or("login")?;
        if claude.is_none() { return Err("login: claude.exe não encontrado".into()); }
        if id == "padrao" { env.remove("CLAUDE_CONFIG_DIR"); } else { env.insert("CLAUDE_CONFIG_DIR".into(), pasta); }
        login = true;
    } else if !g("conversa").is_empty() {
        static RE: Lazy<regex::Regex> = Lazy::new(|| regex::Regex::new(r"(?i)^[^\\/]+/[0-9a-f-]{36}$").unwrap());
        if !RE.is_match(&g("conversa")) { return Err("conversa".into()); }
        let (pj, ss) = g("conversa").split_once('/').map(|(a, b)| (a.to_string(), b.to_string())).unwrap();
        let ent = crate::nucleo::entrada_da_conversa(&pj, &ss);
        if tru(&ent) { env = crate::perfis::env_da_conversa(&ent).map_err(|e| format!("conversa: {}", e.msg))?; }
    }
    env.insert("DISABLE_AUTOUPDATER".into(), "1".into());
    let comando = if login { "/login" } else { match g("claude").as_str() { "mcp" => "/mcp", "login" => "/login", _ => "" } };
    if !comando.is_empty() && claude.is_none() { return Err("claude.exe não encontrado".into()); }
    let num_ = |k: &str, min: f64, max: f64, padrao: f64| { let x = g(k).parse::<f64>().unwrap_or(0.0); (if x == 0.0 { padrao } else { x }).clamp(min, max) as u16 };
    let (cols, rows) = (num_("cols", 20.0, 400.0, 100.0), num_("rows", 5.0, 200.0, 24.0));
    let mut plano = Plano { exe: String::new(), args: vec![], env, cwd, cols, rows, erro: None };
    if let Some((exe, args)) = remoto { plano.exe = exe; plano.args = args; }
    else if !comando.is_empty() { plano.exe = "powershell.exe".into(); plano.args = vec!["-NoLogo".into(), "-NoExit".into(), "-Command".into(), format!("& '{}' {}", claude.unwrap().replace('\'', "''"), comando)]; }
    else {
        match g("shell").as_str() {
            "cmd" => { plano.exe = std::env::var("ComSpec").unwrap_or_else(|_| "cmd.exe".into()); }
            "gitbash" => match BASH.clone() {
                Some(b) => { plano.exe = b; plano.args = vec!["--login".into(), "-i".into()]; plano.env.insert("CHERE_INVOKING".into(), "1".into()); plano.env.insert("MSYSTEM".into(), "MINGW64".into()); }
                None => plano.erro = Some("Git Bash não encontrado. Instale o Git for Windows (git-scm.com) ou escolha outro terminal.".into()),
            },
            _ => { plano.exe = "powershell.exe".into(); plano.args = vec!["-NoLogo".into()]; }
        }
    }
    Ok(plano)
}

// Liga o WebSocket ao pseudo-terminal até um dos dois fechar
pub async fn conecta(mut ws: axum::extract::ws::WebSocket, plano: Plano) {
    use axum::extract::ws::Message;
    use futures_util::SinkExt;
    if let Some(e) = &plano.erro { let _ = ws.send(Message::Text(format!("\r\n\x1b[31m{}\x1b[0m\r\n", e).into())).await; let _ = ws.close().await; return; }
    let sistema = portable_pty::native_pty_system();
    let par = match sistema.openpty(PtySize { rows: plano.rows, cols: plano.cols, pixel_width: 0, pixel_height: 0 }) {
        Ok(p) => p,
        Err(e) => { let _ = ws.send(Message::Text(format!("\r\nNão consegui abrir o terminal: {}\r\n", e).into())).await; return; }
    };
    let mut cmd = CommandBuilder::new(&plano.exe);
    cmd.args(&plano.args); cmd.cwd(&plano.cwd); cmd.env_clear();
    for (k, v) in &plano.env { cmd.env(k, v); }
    cmd.env("TERM", "xterm-256color");
    let mut filho = match par.slave.spawn_command(cmd) { Ok(f) => f, Err(e) => { let _ = ws.send(Message::Text(format!("\r\nNão consegui abrir o terminal: {}\r\n", e).into())).await; return; } };
    drop(par.slave);
    let id = { let mut s_ = SEQ.lock(); *s_ += 1; *s_ };
    ABERTOS.lock().insert(id, plano.cwd.clone());
    let mut leitor = par.master.try_clone_reader().unwrap();
    let mut escritor = par.master.take_writer().unwrap();
    let mestre = par.master;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
    std::thread::spawn(move || { let mut b = [0u8; 16384]; loop { match leitor.read(&mut b) { Ok(0) | Err(_) => break, Ok(k) => { if tx.send(b[..k].to_vec()).is_err() { break; } } } } });
    let mut pendente: Vec<u8> = vec![];
    loop {
        tokio::select! {
            dados = rx.recv() => match dados {
                Some(d) => {
                    // UTF-8 pode vir partido no meio de um caractere: guarda a sobra para o próximo pedaço
                    pendente.extend(d);
                    let corte = match std::str::from_utf8(&pendente) { Ok(_) => pendente.len(), Err(e) => e.valid_up_to() };
                    if corte > 0 { let t = String::from_utf8_lossy(&pendente[..corte]).to_string(); pendente.drain(..corte); if ws.send(Message::Text(t.into())).await.is_err() { break; } }
                    if pendente.len() > 8 { pendente.clear(); }
                }
                None => { let _ = ws.close().await; break; }
            },
            m = ws.recv() => match m {
                Some(Ok(Message::Text(t))) => {
                    let Some(v) = parse(t.as_str()) else { continue };
                    match gs(&v, &["tipo"]).as_str() {
                        "entrada" if v["dados"].is_string() => { use std::io::Write; let _ = escritor.write_all(gs(&v, &["dados"]).as_bytes()); }
                        "tamanho" => { let c = n(&v["cols"]).clamp(20.0, 400.0) as u16; let r = n(&v["rows"]).clamp(5.0, 200.0) as u16; let _ = mestre.resize(PtySize { rows: r, cols: c, pixel_width: 0, pixel_height: 0 }); }
                        _ => {}
                    }
                }
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                _ => {}
            }
        }
    }
    ABERTOS.lock().remove(&id);
    let _ = filho.kill();
    let _ = filho.wait();
}

// Abrir fora do Red Code: janela própria do Windows com o mesmo terminal, na mesma pasta (ou acompanhando um arquivo)
pub fn abre_externo(pasta: &str, nome: &str, arquivo: &str) -> Result<(), String> {
    let abre = |args: Vec<String>, cwd: &str| -> Result<(), String> {
        let mut a = vec!["/c".to_string(), "start".into(), "\"\"".into()]; a.extend(args);
        std::process::Command::new("cmd.exe").args(a).current_dir(cwd).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().map(|_| ()).map_err(|e| e.to_string())
    };
    if !arquivo.is_empty() {
        let titulo = format!("Acompanhando {}", basename(arquivo));
        return abre(vec!["powershell.exe".into(), "-NoExit".into(), "-NoLogo".into(), "-Command".into(), format!("$Host.UI.RawUI.WindowTitle = '{}'; Get-Content -LiteralPath '{}' -Wait -Tail 60", titulo.replace('\'', "''"), arquivo.replace('\'', "''"))], &crate::perfis::dirname(arquivo));
    }
    if nome == "cmd" { return abre(vec![std::env::var("ComSpec").unwrap_or_else(|_| "cmd.exe".into()), "/K".into()], pasta); }
    if nome == "gitbash" {
        let bash = BASH.clone().ok_or("Git Bash não encontrado.")?;
        let git_bash = join(&crate::perfis::dirname(&crate::perfis::dirname(&bash)), "git-bash.exe");
        if std::path::Path::new(&git_bash).exists() { return abre(vec![git_bash, format!("--cd={}", pasta)], pasta); }
        return abre(vec![bash, "--login".into(), "-i".into()], pasta);
    }
    abre(vec!["powershell.exe".into(), "-NoExit".into(), "-NoLogo".into()], pasta)
}
pub fn _uso(_: &V) {}
use std::io::Read;
