// Credenciais já usadas nas conversas (credenciais-conversas.js): chave e token do Trello para reaproveitar quando uma
// extensão pede. A página recebe a lista MASCARADA; o valor inteiro só pelo id, quando a pessoa clica. Nada vai para log.
use crate::js::*;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use regex::Regex;
use serde_json::{json, Value as V};
use std::collections::HashMap;

static TRELLO: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)trello").unwrap());
static CHAVE: Lazy<fancy_regex::Regex> = Lazy::new(|| fancy_regex::Regex::new(r#"(?i)(?:\bkey|apiKey|api_key|TRELLO_KEY|chave)[\\"'\s:=>]{1,8}([0-9a-f]{32})(?![0-9a-zA-Z])"#).unwrap());
static TOKEN: Lazy<fancy_regex::Regex> = Lazy::new(|| fancy_regex::Regex::new(r#"(?i)(?:\btoken|TRELLO_TOKEN)[\\"'\s:=>]{1,8}(ATTA[0-9A-Za-z]{60,80}|[0-9a-f]{64})(?![0-9a-zA-Z])"#).unwrap());
fn regra(tipo: &str) -> Option<&'static fancy_regex::Regex> { match tipo { "trello-chave" => Some(&CHAVE), "trello-token" => Some(&TOKEN), _ => None } }

pub fn tipo_do_pedido(titulo: &str, prompt: &str) -> Option<String> {
    static TOK: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)token").unwrap());
    static KEY: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)chave|api key|\bkey\b").unwrap());
    let t = format!("{} {}", titulo, prompt);
    if !TRELLO.is_match(&t) { return None; }
    if TOK.is_match(&t) { return Some("trello-token".into()); }
    if KEY.is_match(&t) { return Some("trello-chave".into()); }
    None
}
// Arquivo -> (mtime, achados por tipo); o cache evita reler transcripts que não mudaram
static CACHE: Lazy<Mutex<HashMap<String, (f64, HashMap<String, Vec<String>>)>>> = Lazy::new(Default::default);
static VALORES: Lazy<Mutex<HashMap<String, String>>> = Lazy::new(Default::default);
fn mascara(v: &str) -> String { let c: Vec<char> = v.chars().collect(); format!("{}…{}", c[..4.min(c.len())].iter().collect::<String>(), c[c.len().saturating_sub(4)..].iter().collect::<String>()) }
fn id_de(v: &str) -> String { use sha2::Digest; hex::encode(sha2::Sha256::digest(v.as_bytes()))[..16].to_string() }

pub fn procura(tipo: &str, raizes: &[String], titulos: &HashMap<String, String>) -> V {
    if regra(tipo).is_none() { return json!([]); }
    let mut por_valor: indexmap::IndexMap<String, Vec<(String, f64)>> = indexmap::IndexMap::new();
    for raiz in raizes {
        let Ok(l) = std::fs::read_dir(raiz) else { continue };
        for p in l.flatten() {
            if !p.file_type().map(|t| t.is_dir()).unwrap_or(false) { continue; }
            let pasta = p.file_name().to_string_lossy().to_string();
            let Ok(arqs) = std::fs::read_dir(p.path()) else { continue };
            for a in arqs.flatten() {
                let nome = a.file_name().to_string_lossy().to_string();
                if !nome.ends_with(".jsonl") { continue; }
                let arq = a.path().to_string_lossy().to_string();
                let Ok(m) = a.metadata() else { continue };
                let mt = mtime_ms(&m);
                let achados = {
                    let mut c = CACHE.lock();
                    match c.get(&arq) { Some((x, ach)) if *x == mt => ach.clone(), _ => {
                        let texto = std::fs::read_to_string(&arq).unwrap_or_default();
                        let mut ach: HashMap<String, Vec<String>> = HashMap::new();
                        if TRELLO.is_match(&texto) {
                            for (t, r) in [("trello-chave", &*CHAVE), ("trello-token", &*TOKEN)] {
                                let mut vs: Vec<String> = vec![];
                                for cap in r.captures_iter(&texto).flatten() { let v = cap[1].to_string(); if !vs.contains(&v) { vs.push(v); } }
                                if !vs.is_empty() { ach.insert(t.into(), vs); }
                            }
                        }
                        c.insert(arq.clone(), (mt, ach.clone()));
                        ach
                    } }
                };
                for v in achados.get(tipo).cloned().unwrap_or_default() {
                    let titulo = titulos.get(nome.trim_end_matches(".jsonl")).cloned().filter(|x| !x.is_empty()).unwrap_or_else(|| pasta.clone());
                    por_valor.entry(v).or_default().push((titulo, mt));
                }
            }
        }
    }
    let mut itens: Vec<V> = por_valor.into_iter().map(|(valor, mut conversas)| {
        let id = id_de(&valor);
        VALORES.lock().insert(id.clone(), valor.clone());
        conversas.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
        json!({ "id": id, "mascara": mascara(&valor), "conversa": conversas[0].0, "data": crate::editor::num_f_ms(conversas[0].1), "conversas": conversas.len() })
    }).collect();
    itens.sort_by(|a, b| n(&b["data"]).partial_cmp(&n(&a["data"])).unwrap());
    itens.truncate(8);
    V::Array(itens)
}
pub fn valor(id: &str) -> Option<String> { VALORES.lock().get(id).cloned() }
