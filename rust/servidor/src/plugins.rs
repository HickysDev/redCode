// Plugins do Claude Code pelo executável oficial (plugins.js): instalar, atualizar, desinstalar e marketplaces.
// Nada instala sem a confirmação da pessoa: o comando que um marketplace declara só vale com o sha256 da fase 1.
use crate::js::*;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use regex::Regex;
use serde_json::{json, Value as V};
use std::collections::HashMap;

static ID_PLUGIN: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^[a-z0-9][a-z0-9._-]{0,63}(@[a-z0-9][a-z0-9._-]{0,63})?$").unwrap());
static NOME_MERCADO: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^[a-z0-9][a-z0-9._-]{0,63}$").unwrap());
static FONTE_GITHUB: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z0-9][\w.-]{0,38}/[A-Za-z0-9][\w.-]{0,99}$").unwrap());
static SHA256: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[a-f0-9]{64}$").unwrap());
const LIMITE_COMANDO: usize = 4096;
const VALIDADE: f64 = 5.0 * 60.0 * 1000.0;
type Erro = (u16, String);
fn erro(st: u16, m: &str) -> Erro { (st, m.into()) }

static OCUPADO: Lazy<Mutex<bool>> = Lazy::new(Default::default);
pub fn em_andamento() -> bool { *OCUPADO.lock() }
fn com_trava<T>(f: impl FnOnce() -> Result<T, Erro>) -> Result<T, Erro> {
    { let mut o = OCUPADO.lock(); if *o { return Err(erro(409, "Já há uma operação de plugin em andamento. Espere terminar.")); } *o = true; }
    let r = f();
    *OCUPADO.lock() = false;
    r
}
static CONFIRMACOES: Lazy<Mutex<HashMap<String, (String, f64)>>> = Lazy::new(Default::default);

fn roda(args: &[&str]) -> (String, bool) {
    let Some(exe) = crate::claude_bin::caminho() else { return (String::new(), false) };
    let mut c = std::process::Command::new(exe);
    c.args(args).env_clear().envs(crate::login::ambiente_limpo()).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    match crate::processo::sem_janela(&mut c).spawn().ok().and_then(|f| crate::processo::espera_com_prazo_parcial(f, 180000)) {
        Some((o, cortado)) => (String::from_utf8_lossy(&o.stdout).to_string(), cortado),
        None => (String::new(), false),
    }
}
// Uma linha só, curta, sem caminho do disco nem nada que pareça token
pub fn linha_segura(t: &str) -> String {
    static WIN: Lazy<Regex> = Lazy::new(|| Regex::new(r#"[A-Za-z]:\\[^\s"']+"#).unwrap());
    static NIX: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?:/[\w.@~-]+){2,}").unwrap());
    static TOK: Lazy<Regex> = Lazy::new(|| Regex::new(r"[A-Za-z0-9_+/=-]{32,}").unwrap());
    let linha = t.split('\n').map(|x| x.trim()).find(|x| !x.is_empty()).unwrap_or("").to_string();
    fatia(&TOK.replace_all(&NIX.replace_all(&WIN.replace_all(&linha, "[caminho]"), "[caminho]"), "[…]"), 200)
}
fn primeira_linha_json(t: &str) -> Option<V> { parse(t.split('\n').find(|l| !l.trim().is_empty()).unwrap_or("")).filter(|v| v.is_object()) }
fn valida_id(id: &V) -> Result<String, Erro> {
    let s_ = s(id).trim().to_string();
    if !ID_PLUGIN.is_match(&s_) || s_.to_lowercase().ends_with("@npm") { return Err(erro(400, "Nome inválido. Use nome@marketplace, por exemplo hostinger@claude-plugins-official.")); }
    Ok(s_)
}
pub fn valida_fonte(t: &V) -> Result<String, Erro> {
    let s_ = s(t).trim().to_string();
    if FONTE_GITHUB.is_match(&s_) { return Ok(s_); }
    let falha = || erro(400, "Fonte inválida. Use dono/repositorio ou um endereço https do GitHub ou GitLab.");
    let resto = s_.strip_prefix("https://").ok_or_else(falha)?;
    if resto.contains('?') || resto.contains('#') { return Err(falha()); }
    let (host, caminho) = resto.split_once('/').ok_or_else(falha)?;
    if host.contains('@') || host.contains(':') || !["github.com", "gitlab.com"].contains(&host.to_lowercase().as_str()) { return Err(falha()); }
    let caminho = caminho.strip_suffix(".git").unwrap_or(caminho);
    if !FONTE_GITHUB.is_match(caminho) { return Err(falha()); }
    Ok(s_)
}
fn fonte_mostrada(m: &V) -> String {
    if gt(m, &["repo"]) && FONTE_GITHUB.is_match(&gs(m, &["repo"])) { return gs(m, &["repo"]); }
    let b = if gt(m, &["url"]) { gs(m, &["url"]) } else { gs(m, &["source"]) };
    match b.split_once("://") { Some((p, r)) => { let sem = r.split(['?', '#']).next().unwrap_or(""); let host_cam = sem.rsplit('@').next().unwrap_or(sem); fatia(&format!("{}://{}", p, host_cam), 120) } None => String::new() }
}
pub fn estado() -> V {
    let (a, _) = roda(&["plugin", "list", "--json"]);
    let (b, _) = roda(&["plugin", "marketplace", "list", "--json"]);
    let lista = parse(&a).unwrap_or(json!([]));
    let mercados = parse(&b).unwrap_or(json!([]));
    json!({
        "instalados": lista.as_array().map(|l| l.iter().filter(|p| ID_PLUGIN.is_match(&s(&p["id"]))).map(|p| json!({ "id": s(&p["id"]), "versao": fatia(&s(&p["version"]), 40), "ligado": tru(&p["enabled"]) })).collect::<Vec<_>>()).unwrap_or_default(),
        "mercados": mercados.as_array().map(|l| l.iter().filter(|m| NOME_MERCADO.is_match(&s(&m["name"]))).map(|m| json!({ "nome": s(&m["name"]), "fonte": fonte_mostrada(m) })).collect::<Vec<_>>()).unwrap_or_default(),
        "contaEspecifica": std::env::var("CLAUDE_CONFIG_DIR").map(|x| !x.is_empty()).unwrap_or(false),
    })
}
fn instalar_ou_atualizar(acao: &str, id: &V, aceitar: bool, sha_aceito: &V) -> Result<V, Erro> {
    let id = valida_id(id)?;
    let chave = format!("{}:{}", acao, id);
    com_trava(|| {
        let mut args: Vec<String> = ["plugin", acao, &id, "--json", "-s", "user"].iter().map(|x| x.to_string()).collect();
        if aceitar {
            let c = CONFIRMACOES.lock().remove(&chave);
            let sha = s(sha_aceito);
            if !SHA256.is_match(&sha) || c.as_ref().map(|(x, em)| *x != sha || agora_ms() - em > VALIDADE).unwrap_or(true) { return Err(erro(400, "Confirmação inválida ou vencida. Comece de novo.")); }
            args.push("--accept-command".into()); args.push(sha);
        }
        let a: Vec<&str> = args.iter().map(|x| x.as_str()).collect();
        let (saida, cortado) = roda(&a);
        let j = primeira_linha_json(&saida);
        if let Some(m) = j.as_ref().and_then(|j| j.get("shownCommand")).filter(|m| tru(m)) {
            if aceitar { return Err(erro(422, "O comando do marketplace mudou desde a confirmação. Nada foi instalado; comece de novo.")); }
            let sha = s(&m["sha256"]);
            let texto = [&m["command"], &m["cmd"], &m["text"]].into_iter().find(|v| !v.is_null()).map(s).unwrap_or_default();
            if !SHA256.is_match(&sha) || texto.is_empty() { return Err(erro(422, "Não foi possível confirmar o comando do marketplace. Nada foi instalado.")); }
            if texto.chars().count() > LIMITE_COMANDO { return Err(erro(422, "O comando do marketplace é grande demais para conferir na tela. Nada foi instalado.")); }
            CONFIRMACOES.lock().insert(chave.clone(), (sha.clone(), agora_ms()));
            return Ok(json!({ "precisaConfirmar": true, "comando": texto, "sha256": sha, "mercado": id.split_once('@').map(|x| json!(x.1)).unwrap_or(V::Null) }));
        }
        if j.as_ref().map(|j| gs(j, &["outcome"]) == "ok").unwrap_or(false) { let m = linha_segura(&gs(j.as_ref().unwrap(), &["message"])); return Ok(json!({ "ok": true, "mensagem": if m.is_empty() { "Pronto.".into() } else { m } })); }
        let m = linha_segura(&j.map(|j| gs(&j, &["message"])).unwrap_or_default());
        Err(erro(422, &if !m.is_empty() { m } else if cortado { "Demorou demais e foi interrompido.".into() } else { "Não foi possível concluir.".into() }))
    })
}
// O sha256 da confirmação vem no próprio campo aceitarComando (como no JS)
pub fn instalar(alvo: &V, aceitar: &V) -> Result<V, Erro> { instalar_ou_atualizar("install", alvo, tru(aceitar), aceitar) }
pub fn atualizar(alvo: &V, aceitar: &V) -> Result<V, Erro> { instalar_ou_atualizar("update", alvo, tru(aceitar), aceitar) }
fn simples(args: &[&str], fixa: Option<&str>) -> Result<V, Erro> {
    let (saida, _) = roda(args);
    let j = primeira_linha_json(&saida);
    if j.as_ref().map(|j| gs(j, &["outcome"]) == "ok").unwrap_or(false) { let m = fixa.map(|x| x.to_string()).unwrap_or_else(|| linha_segura(&gs(j.as_ref().unwrap(), &["message"]))); return Ok(json!({ "ok": true, "mensagem": if m.is_empty() { "Pronto.".into() } else { m } })); }
    let m = linha_segura(&j.map(|j| gs(&j, &["message"])).unwrap_or_default());
    Err(erro(422, if m.is_empty() { "Não foi possível concluir." } else { &m }))
}
pub fn desinstalar(alvo: &V) -> Result<V, Erro> { let id = valida_id(alvo)?; com_trava(|| simples(&["plugin", "uninstall", &id, "--json", "-s", "user"], None)) }
pub fn mercado_adicionar(alvo: &V) -> Result<V, Erro> { let f = valida_fonte(alvo)?; com_trava(|| simples(&["plugin", "marketplace", "add", &f, "--json", "--scope", "user"], Some("Marketplace adicionado."))) }
pub fn mercado_remover(alvo: &V) -> Result<V, Erro> {
    let nome = s(alvo).trim().to_string();
    if !NOME_MERCADO.is_match(&nome) { return Err(erro(400, "Nome de marketplace inválido.")); }
    com_trava(|| simples(&["plugin", "marketplace", "remove", &nome, "--json", "--scope", "user"], None))
}
