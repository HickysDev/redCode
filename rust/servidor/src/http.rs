// Pedido e resposta do servidor, no formato que o roteador antigo usava (url.pathname, searchParams, responde())
use crate::js::*;
use serde_json::{json, Value as V};
use std::collections::HashMap;

pub struct Pedido {
    pub metodo: String,
    pub caminho: String,
    pub query: Vec<(String, String)>,
    pub cabecalhos: HashMap<String, String>,
    pub corpo: Vec<u8>,
}
impl Pedido {
    // searchParams.get (primeiro valor) e .has
    pub fn q(&self, k: &str) -> Option<String> { self.query.iter().find(|(a, _)| a == k).map(|(_, b)| b.clone()) }
    pub fn qs(&self, k: &str) -> String { self.q(k).unwrap_or_default() }
    pub fn tem(&self, k: &str) -> bool { self.query.iter().any(|(a, _)| a == k) }
    pub fn h(&self, k: &str) -> Option<&str> { self.cabecalhos.get(&k.to_lowercase()).map(|x| x.as_str()) }
    pub fn get(&self) -> bool { self.metodo == "GET" }
    pub fn post(&self) -> bool { self.metodo == "POST" }
    // JSON do corpo com limite (o leCorpo do JS)
    pub fn json(&self, limite: usize) -> Result<V, String> {
        if self.corpo.len() > limite { return Err("Mensagem grande demais (anexos acima de 25 MB no total).".into()); }
        if self.corpo.is_empty() { return Ok(obj()); }
        serde_json::from_slice(&self.corpo).map_err(|_| "JSON inválido".into())
    }
}

pub struct Resposta { pub status: u16, pub tipo: String, pub corpo: Vec<u8>, pub extra: Vec<(String, String)> }
impl Resposta {
    pub fn json(status: u16, v: &V) -> Self { Resposta { status, tipo: "application/json; charset=utf-8".into(), corpo: serde_json::to_vec(v).unwrap(), extra: vec![("Cache-Control".into(), "no-store".into())] } }
    pub fn erro(status: u16, msg: &str) -> Self { Self::json(status, &json!({ "erro": msg })) }
    pub fn bytes(status: u16, tipo: &str, corpo: Vec<u8>, extra: &[(&str, &str)]) -> Self { Resposta { status, tipo: tipo.into(), corpo, extra: extra.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect() } }
    pub fn vazio(status: u16) -> Self { Resposta { status, tipo: String::new(), corpo: vec![], extra: vec![] } }
    pub fn com(mut self, k: &str, v: &str) -> Self { self.extra.push((k.into(), v.into())); self }
}
pub fn ok(v: V) -> Resposta { Resposta::json(200, &v) }
pub fn recusado() -> Resposta { Resposta::erro(403, "pedido recusado: origem não é o painel") }
pub fn nao_encontrado() -> Resposta { Resposta::erro(404, "não encontrado") }

pub fn porta() -> u16 { crate::config::porta() }
pub fn host_local(p: &Pedido) -> bool { let h = p.h("host").unwrap_or(""); h == format!("127.0.0.1:{}", porta()) || h == format!("localhost:{}", porta()) }
pub fn origem_local(o: &str) -> bool { o == format!("http://localhost:{}", porta()) || o == format!("http://127.0.0.1:{}", porta()) }
// Só a própria página do painel: cabeçalho próprio (obriga preflight CORS, que nunca é aprovado) e Origin local
pub fn confiavel(p: &Pedido) -> bool {
    if p.h("x-painel") != Some("1") { return false; }
    match p.h("origin") { None => true, Some(o) => origem_local(o) }
}
pub fn chave_valida(v: &V) -> bool {
    static RE: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| regex::Regex::new(r"^[A-Za-z0-9-]+/[A-Za-z0-9-]+$").unwrap());
    v.as_str().map(|t| RE.is_match(t)).unwrap_or(false)
}
pub fn sem_barra(t: &str) -> bool {
    static RE: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| regex::Regex::new(r"[\\/]|\.\.").unwrap());
    !RE.is_match(t)
}
pub fn decodifica(t: &str) -> String { percent_encoding::percent_decode_str(t).decode_utf8_lossy().to_string() }
