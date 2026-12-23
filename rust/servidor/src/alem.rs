// "Além do app" (alem.js): busca em todas as conversas, resumo do dia e modelos de pedido
use crate::js::*;
use crate::nucleo::{self, NUCLEO};
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use regex::Regex;
use serde_json::{json, Value as V};
use std::io::BufRead;

fn texto_de(c: &V) -> String { match c { V::String(t) => t.clone(), V::Array(a) => a.iter().filter(|b| gs(b, &["type"]) == "text").map(|b| crate::transcript::js_str(&b["text"])).collect::<Vec<_>>().join("\n"), _ => String::new() } }
fn limpa(t: &str) -> String {
    static L: Lazy<Regex> = Lazy::new(|| Regex::new(r"<system-reminder>[\s\S]*?</system-reminder>").unwrap());
    static E: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s+").unwrap());
    E.replace_all(&L.replace_all(t, ""), " ").trim().to_string()
}
fn trecho(t: &[char], i: usize, n_: usize) -> String {
    let ini = i.saturating_sub(70);
    let fim = (i + n_ + 110).min(t.len());
    format!("{}{}{}", if ini > 0 { "…" } else { "" }, t[ini..fim].iter().collect::<String>(), if i + n_ + 110 < t.len() { "…" } else { "" })
}
// Busca por texto (o que você e o Claude escreveram) ou por arquivo (ferramentas que tocaram nele); 4 leitores em paralelo
pub fn busca(sessoes: &[V], termo: &str, tipo: &str) -> Result<V, String> {
    let q = termo.trim().to_lowercase();
    if q.chars().count() < 3 { return Err("Digite pelo menos 3 letras.".into()); }
    let limite = 80usize;
    let fim = std::time::Instant::now() + std::time::Duration::from_millis(9000);
    let fila: Mutex<std::collections::VecDeque<V>> = Mutex::new(sessoes.iter().cloned().collect());
    let achados: Mutex<Vec<V>> = Mutex::new(vec![]);
    let parou = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|sc| {
        for _ in 0..4 {
            sc.spawn(|| loop {
                if achados.lock().len() >= limite { return; }
                let Some(sv) = fila.lock().pop_front() else { return };
                if std::time::Instant::now() > fim { parou.store(true, std::sync::atomic::Ordering::Relaxed); return; }
                let Some((arquivo, _)) = nucleo::arquivo_da_sessao(&s(&sv["projeto"]), &s(&sv["id"])) else { continue };
                let Ok(f) = std::fs::File::open(&arquivo) else { continue };
                let mut por = 0;
                for linha in std::io::BufReader::with_capacity(1 << 20, f).split(b'\n').map_while(Result::ok) {
                    if std::time::Instant::now() > fim || por >= 6 || achados.lock().len() >= limite { break; }
                    let linha = String::from_utf8_lossy(&linha);
                    if linha.len() > 150000 && (tipo != "arquivo" || !linha.contains("\"tool_use\"")) { continue; }
                    if !linha.to_lowercase().contains(&q) { continue; }
                    let Some(r) = parse(&linha) else { continue };
                    if gt(&r, &["isSidechain"]) || !gt(&r, &["message"]) { continue; }
                    let base = |extra: V| { let mut o = json!({ "projeto": sv["projeto"], "id": sv["id"], "titulo": sv["titulo"], "nomeProjeto": sv["nomeProjeto"], "hora": r["timestamp"] }); for (k, v) in extra.as_object().unwrap() { set(&mut o, k, v.clone()); } o };
                    if tipo == "arquivo" {
                        for b in r["message"]["content"].as_array().cloned().unwrap_or_default() {
                            if gs(&b, &["type"]) != "tool_use" || !gt(&b, &["input"]) { continue; }
                            let i = &b["input"];
                            let caminho = [&i["file_path"], &i["path"], &i["notebook_path"]].into_iter().find(|v| tru(v)).map(s).unwrap_or_default();
                            if !caminho.is_empty() && caminho.to_lowercase().contains(&q) { achados.lock().push(base(json!({ "ferramenta": b["name"], "caminho": caminho }))); por += 1; }
                            else if i["command"].is_string() && gs(i, &["command"]).to_lowercase().contains(&q) {
                                static E: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s+").unwrap());
                                let desc = if tru(&i["description"]) { format!("{}: ", gs(i, &["description"])) } else { String::new() };
                                achados.lock().push(base(json!({ "ferramenta": b["name"], "caminho": fatia(&E.replace_all(&format!("{}{}", desc, gs(i, &["command"])), " "), 200) }))); por += 1;
                            }
                        }
                    } else if ["user", "assistant"].contains(&gs(&r, &["type"]).as_str()) {
                        let t: Vec<char> = limpa(&texto_de(&r["message"]["content"])).chars().collect();
                        let baixo: Vec<char> = t.iter().flat_map(|c| c.to_lowercase()).collect();
                        let qc: Vec<char> = q.chars().collect();
                        let Some(i) = (0..baixo.len().saturating_sub(qc.len() - 1)).find(|&k| baixo[k..].starts_with(&qc)) else { continue };
                        achados.lock().push(base(json!({ "quem": if gs(&r, &["type"]) == "user" { "você" } else { "Claude" }, "trecho": trecho(&t, i, qc.len()) }))); por += 1;
                    }
                }
            });
        }
    });
    let mut a = achados.into_inner();
    let mut parou_tempo = parou.load(std::sync::atomic::Ordering::Relaxed);
    if !fila.into_inner().is_empty() { parou_tempo = parou_tempo || a.len() < limite; }
    a.truncate(limite.max(a.len().min(limite + 3)));
    a.sort_by(|x, y| crate::transcript::js_str(&y["hora"]).cmp(&crate::transcript::js_str(&x["hora"])));
    Ok(json!({ "achados": a, "parouPorTempo": parou_tempo }))
}
// Resumo do dia: o que cada conversa de hoje fez
pub fn resumo_dia() -> V {
    let hoje = meia_noite_local(&dia_local(None));
    let mut n_ = NUCLEO.lock();
    let sessoes = nucleo::lista_sessoes(&mut n_, false, false);
    let mut conversas = vec![]; let mut arquivos = std::collections::HashSet::new();
    let (mut pedidos, mut edicoes, mut comandos, mut agentes) = (0, 0, 0, 0);
    for sv in sessoes.iter().filter(|x| n_o(x.get("atualizado")) >= hoje) {
        let Some(d) = nucleo::detalhe_sessao(&mut n_, &s(&sv["projeto"]), &s(&sv["id"])) else { continue };
        let ev: Vec<&V> = d["eventos"].as_array().map(|a| a.iter().filter(|e| data_ms_v(&e["hora"]) >= hoje).collect()).unwrap_or_default();
        let ed: Vec<&V> = ev.iter().filter(|e| gs(e, &["tipo"]) == "edicao").copied().collect();
        for e in &ed { arquivos.insert(s(&e["texto"])); }
        let mut arqs: Vec<String> = vec![]; for e in &ed { let t = s(&e["texto"]); if !arqs.contains(&t) { arqs.push(t); } }
        arqs.truncate(12);
        let conta = |t: &str| ev.iter().filter(|e| gs(e, &["tipo"]) == t).count();
        let ag = d["agentes"].as_array().map(|a| a.iter().filter(|x| data_ms_v(&x["inicio"]) >= hoje).count()).unwrap_or(0);
        let c = json!({ "projeto": sv["projeto"], "id": sv["id"], "titulo": sv["titulo"], "nomeProjeto": sv["nomeProjeto"], "modelo": d["modelo"], "pedidos": conta("pedido"), "edicoes": ed.len(), "comandos": conta("comando"), "agentes": ag, "arquivos": arqs });
        pedidos += conta("pedido"); edicoes += ed.len(); comandos += conta("comando"); agentes += ag;
        conversas.push(c);
    }
    json!({ "totais": { "conversas": conversas.len(), "pedidos": pedidos, "edicoes": edicoes, "comandos": comandos, "agentes": agentes, "arquivos": arquivos.len() }, "conversas": conversas })
}
fn modelos_padrao() -> V { json!([
    { "nome": "Tarefa grande: spec antes de codar", "texto": "Esta tarefa é grande ou de risco. Siga o fluxo do meu CLAUDE.md: investigue com o explorer, escreva uma spec curta (objetivo, arquivos e tabelas, o que muda, riscos, critério de pronto), mande ao spec-reviewer e só implemente depois de APROVADA. No fim, rode o test-runner e o reviewer no diff.\n\nTarefa: " },
    { "nome": "Investigar bug", "texto": "Investigue este bug sem alterar nada ainda. Quero: causa provável com arquivo:linha, como reproduzir e a correção mínima proposta.\n\nBug: " },
    { "nome": "Revisar o que mudou", "texto": "Revise o diff atual (git diff) procurando bugs, regressões e quebra de regra do projeto. Liste só o que tiver evidência, com arquivo:linha." },
]) }
pub fn modelos(dados: &V) -> V { if dados["modelosPedido"].is_array() { dados["modelosPedido"].clone() } else { modelos_padrao() } }
pub fn valida_modelos(lista: &V) -> Result<V, String> {
    let Some(a) = lista.as_array().filter(|a| a.len() <= 50) else { return Err("Lista inválida.".into()) };
    Ok(V::Array(a.iter().map(|m| json!({ "nome": fatia(gs(m, &["nome"]).trim(), 80), "texto": fatia(&gs(m, &["texto"]), 8000) })).filter(|m| gt(m, &["nome"]) && gt(m, &["texto"])).collect()))
}
