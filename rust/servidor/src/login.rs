// Login no Claude Code (login.js). O app nunca vê senha nem token: só consulta `claude auth status` e aciona o fluxo
// oficial `claude auth login` (abre o navegador). Não existe logout aqui de propósito.
use crate::js::*;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde_json::{json, Value as V};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};

const VARIAVEIS_AUTH: &[&str] = &["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CODE_OAUTH_TOKEN", "CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_VERTEX", "CLAUDE_CODE_USE_FOUNDRY", "ANTHROPIC_BASE_URL"];
pub fn via_ambiente() -> bool { VARIAVEIS_AUTH.iter().any(|k| std::env::var(k).map(|v| !v.is_empty()).unwrap_or(false)) }
// Sem essas variáveis, para o resultado refletir só o login da conta
pub fn ambiente_limpo() -> HashMap<String, String> { let mut e: HashMap<String, String> = std::env::vars().collect(); for k in VARIAVEIS_AUTH { e.remove(*k); } e.insert("DISABLE_AUTOUPDATER".into(), "1".into()); e }
fn mascara(email: &str) -> V { match email.split_once('@') { Some((u, d)) if !u.is_empty() && !d.is_empty() => json!(format!("{}***@{}", fatia(u, 1), d)), _ => V::Null } }
pub fn url_segura(t: &str) -> Option<String> {
    let resto = t.strip_prefix("https://")?;
    let host = resto.split(['/', '?', '#']).next()?.to_lowercase();
    let host = host.split(':').next()?.to_string();
    let ok = ["claude.ai", "claude.com", "anthropic.com"].contains(&host.as_str()) || host.ends_with(".anthropic.com") || host.ends_with(".claude.ai") || host.ends_with(".claude.com");
    if ok { Some(t.to_string()) } else { None }
}

static CACHE: Lazy<Mutex<(f64, Option<V>)>> = Lazy::new(|| Mutex::new((0.0, None)));
struct Login { filho: Child, url: Option<String> }
static LOGIN: Lazy<Mutex<Option<Login>>> = Lazy::new(Default::default);

pub fn estado() -> V {
    let mut v = ler_estado();
    let ativo = LOGIN.lock().as_mut().map(|l| l.filho.try_wait().ok().flatten().is_none()).unwrap_or(false);
    set(&mut v, "loginEmAndamento", V::Bool(ativo));
    v
}
fn ler_estado() -> V {
    let mut c = CACHE.lock();
    if let Some(v) = &c.1 { if agora_ms() - c.0 < 3000.0 { return v.clone(); } }
    let Some(exe) = crate::claude_bin::caminho() else { return json!({ "loggedIn": null, "erro": "claude não encontrado", "viaAmbiente": via_ambiente() }) };
    let mut cmd = Command::new(exe);
    cmd.args(["auth", "status"]).env_clear().envs(ambiente_limpo()).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    let saida = crate::processo::sem_janela(&mut cmd).spawn().ok().and_then(|f| crate::processo::espera_com_prazo_parcial(f, 15000)).map(|(o, _)| o.stdout).unwrap_or_default();
    let valor = match serde_json::from_slice::<V>(&saida) {
        Ok(j) => json!({ "loggedIn": gt(&j, &["loggedIn"]), "metodo": if gt(&j, &["authMethod"]) { j["authMethod"].clone() } else { V::Null }, "plano": if gt(&j, &["subscriptionType"]) { j["subscriptionType"].clone() } else { V::Null },
            "emailMascarado": mascara(&gs(&j, &["email"])), "viaAmbiente": via_ambiente() || (gt(&j, &["apiProvider"]) && gs(&j, &["apiProvider"]) != "firstParty") }),
        Err(_) => json!({ "loggedIn": null, "erro": "não foi possível ler o estado do login", "viaAmbiente": via_ambiente() }),
    };
    *c = (agora_ms(), Some(valor.clone()));
    valor
}
fn mata(f: &mut Child) { crate::processo::mata_arvore(f.id()); let _ = f.kill(); }

pub fn entrar(tipo: &str) -> Result<V, (u16, String)> {
    let exe = crate::claude_bin::caminho().ok_or((503, "O executável do Claude Code não foi encontrado neste app.".to_string()))?;
    {
        let mut g = LOGIN.lock();
        if let Some(l) = g.as_mut() { if l.filho.try_wait().ok().flatten().is_none() { return Ok(json!({ "iniciado": true, "url": l.url })); } }
    }
    let mut cmd = Command::new(exe);
    cmd.args(["auth", "login", if tipo == "console" { "--console" } else { "--claudeai" }]).env_clear().envs(ambiente_limpo()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut filho = crate::processo::sem_janela(&mut cmd).spawn().map_err(|_| (502, "Não foi possível iniciar o login. Tente de novo.".to_string()))?;
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    // A URL pode chegar quebrada em dois pedaços: procura no texto acumulado (a saída nunca vai para o log)
    for leitor in [filho.stdout.take().map(|x| Box::new(x) as Box<dyn Read + Send>), filho.stderr.take().map(|x| Box::new(x) as Box<dyn Read + Send>)].into_iter().flatten() {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let mut r = leitor; let mut acumulado = String::new(); let mut buf = [0u8; 4096];
            static URL: Lazy<fancy_regex::Regex> = Lazy::new(|| fancy_regex::Regex::new(r#"https://[^\s"'<>]+(?=[\s"'<>])"#).unwrap());
            while let Ok(k) = r.read(&mut buf) {
                if k == 0 { break; }
                acumulado.push_str(&String::from_utf8_lossy(&buf[..k]));
                if acumulado.len() > 8192 { let c: Vec<char> = acumulado.chars().collect(); acumulado = c[c.len().saturating_sub(8192)..].iter().collect(); }
                if let Ok(Some(m)) = URL.find(&acumulado) { if let Some(u) = url_segura(m.as_str()) { let _ = tx.send(u); return; } }
            }
        });
    }
    drop(tx);
    let pid = filho.id();
    *LOGIN.lock() = Some(Login { filho, url: None });
    // Prazo de 5 min para o login inteiro
    std::thread::spawn(move || { std::thread::sleep(std::time::Duration::from_secs(300)); let mut g = LOGIN.lock(); if let Some(l) = g.as_mut() { if l.filho.id() == pid { mata(&mut l.filho); *g = None; } } });
    let url = rx.recv_timeout(std::time::Duration::from_secs(3)).ok();
    let mut g = LOGIN.lock();
    match g.as_mut() {
        Some(l) if l.filho.id() == pid => {
            if l.filho.try_wait().ok().flatten().is_some() && url.is_none() { *g = None; CACHE.lock().1 = None; return Err((502, "Não foi possível iniciar o login. Tente de novo.".into())); }
            l.url = url.clone();
            Ok(json!({ "iniciado": true, "url": url }))
        }
        _ => Err((502, "Não foi possível iniciar o login. Tente de novo.".into())),
    }
}
// Entrega ao `auth login` o código que o site do Claude mostrou. Não é gravado, nem registrado, nem devolvido
pub fn codigo(texto: &str) -> Result<V, (u16, String)> {
    static RE: Lazy<regex::Regex> = Lazy::new(|| regex::Regex::new(r"^[A-Za-z0-9#._~-]{8,800}$").unwrap());
    let c = texto.trim().to_string();
    {
        let mut g = LOGIN.lock();
        let Some(l) = g.as_mut() else { return Err((409, "O login não está mais aberto. Clique em Entrar de novo.".into())) };
        if l.filho.try_wait().ok().flatten().is_some() { return Err((409, "O login não está mais aberto. Clique em Entrar de novo.".into())); }
        if !RE.is_match(&c) { return Err((400, "Esse código não parece o do site do Claude. Copie o código inteiro.".into())); }
        if let Some(e) = l.filho.stdin.as_mut() { let _ = e.write_all(format!("{}\r\n", c).as_bytes()); let _ = e.flush(); }
    }
    let inicio = agora_ms();
    loop {
        let acabou = LOGIN.lock().as_mut().map(|l| l.filho.try_wait().ok().flatten().is_some()).unwrap_or(true);
        if acabou || agora_ms() - inicio > 90000.0 { break; }
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    if let Some(mut l) = LOGIN.lock().take() { if l.filho.try_wait().ok().flatten().is_none() { mata(&mut l.filho); } }
    CACHE.lock().1 = None;
    let s_ = ler_estado();
    Ok(if gt(&s_, &["loggedIn"]) { json!({ "logado": true }) } else { json!({ "logado": false, "erro": "O login não foi concluído. Confira o código e tente de novo." }) })
}
pub fn cancelar() -> bool { match LOGIN.lock().take() { Some(mut l) => { mata(&mut l.filho); CACHE.lock().1 = None; true } None => false } }
