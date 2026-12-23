// Projetos, assuntos, comandos "/", arquivos do "@", regras e exportação (server.js 2157–2350)
use crate::js::*;
use crate::nucleo::{self, Nucleo};
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use regex::Regex;
use serde_json::{json, Value as V};
use std::collections::HashMap;

const PASTAS_IGNORADAS: &[&str] = &["node_modules", ".git", "vendor", ".vs", ".idea", "dist", "build", ".next", ".playwright-mcp", "anexos"];

pub fn data_pt_br(ms: f64) -> String {
    chrono::DateTime::from_timestamp_millis(ms as i64).map(|d| d.with_timezone(&chrono::Local).format("%d/%m/%Y, %H:%M:%S").to_string()).unwrap_or_else(|| "Invalid Date".into())
}

// Regras e agentes (Configurações): as instruções que entram nas conversas e os agentes
pub fn regras_e_agentes(n: &mut Nucleo, cwd: &str) -> V {
    let mut instrucoes = vec![];
    let mut ler = |titulo: String, arquivo: String, origem: &str| {
        let Ok(m) = std::fs::metadata(&arquivo) else { return };
        if !m.is_file() { return; }
        let texto = std::fs::read_to_string(&arquivo).unwrap_or_default();
        instrucoes.push(json!({ "titulo": titulo, "arquivo": arquivo, "origem": origem, "texto": fatia(&texto, 80000), "cortado": m.len() > 80000 }));
    };
    ler("Suas instruções (todas as conversas)".into(), join(&crate::perfis::pasta_claude(), "CLAUDE.md"), "seu");
    if !cwd.is_empty() {
        ler("Instruções do projeto".into(), join(cwd, "CLAUDE.md"), "projeto");
        ler("Instruções do projeto (.claude)".into(), join(&join(cwd, ".claude"), "CLAUDE.md"), "projeto");
        ler("Instruções locais do projeto".into(), join(cwd, "CLAUDE.local.md"), "projeto");
        let pasta = join(&join(cwd, ".claude"), "rules");
        if let Ok(l) = std::fs::read_dir(&pasta) {
            let mut fs_: Vec<String> = l.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|f| f.ends_with(".md")).collect();
            fs_.sort();
            for f in fs_ { ler(format!("Regra: {}", f.trim_end_matches(".md")), join(&pasta, &f), "projeto"); }
        }
    }
    let limite = crate::agentes::aplica_limite_esforco();
    let projetos = lista_projetos(n);
    let mut grupos = crate::agentes::lista_agentes(&projetos);
    for g in grupos.as_array_mut().unwrap() {
        let seu = gs(g, &["escopo"]) == "seu";
        for a in arr_em(g, "agentes").iter_mut() {
            let chave = gs(a, &["arquivo"]).to_lowercase();
            let o = &limite["originais"][&chave];
            if tru(o) { set(a, "esforcoOriginal", o["original"].clone()); }
            if seu { let l = gs(&limite, &["limites", &chave]); set(a, "limiteEsforco", V::String(l)); }
        }
    }
    json!({ "grupos": grupos, "instrucoes": instrucoes })
}

pub fn comando_clear() -> V { json!({ "nome": "clear", "descricao": "Limpa o contexto e continua nesta conversa", "origem": "Red Code" }) }
pub fn com_clear(lista: Vec<V>) -> Vec<V> { let mut v = vec![comando_clear()]; v.extend(lista.into_iter().filter(|x| gs(x, &["nome"]) != "clear")); v }
pub fn lista_comandos(cwd: &str) -> Vec<V> {
    static FM: Lazy<Regex> = Lazy::new(|| Regex::new(r"^---\s*[\r\n]([\s\S]*?)[\r\n]---").unwrap());
    static DESC: Lazy<Regex> = Lazy::new(|| Regex::new(r#"description:\s*["']?([^\r\n]*)"#).unwrap());
    static ASPA_FIM: Lazy<Regex> = Lazy::new(|| Regex::new(r#"["']$"#).unwrap());
    let mut lista = vec![
        comando_clear(),
        json!({ "nome": "compact", "descricao": "Resume a conversa para liberar contexto", "origem": "Claude Code" }),
        json!({ "nome": "context", "descricao": "Mostra o que está ocupando o contexto", "origem": "Claude Code" }),
        json!({ "nome": "cost", "descricao": "Mostra o custo da conversa", "origem": "Claude Code" }),
        json!({ "nome": "mcp", "descricao": "Servidores MCP desta conversa: estado, reconectar, ligar e desligar", "origem": "Red Code" }),
    ];
    let descricao_de = |arq: &str| -> String {
        let Ok(t) = std::fs::read_to_string(arq) else { return String::new() };
        let t = fatia(&t, 4000);
        let d = FM.captures(&t).and_then(|c| DESC.captures(&c[1].to_string()).map(|d| d[1].to_string())).unwrap_or_default();
        corta(&ASPA_FIM.replace(&d, ""), 140)
    };
    let detalhes_de = |arq: &str| -> Obj {
        static CAB: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^#{2,4}\s.*(argument|par[âa]metr|ponto de entrada|uso\b)").unwrap());
        static TIT: Lazy<Regex> = Lazy::new(|| Regex::new(r"^#{1,4}\s").unwrap());
        static SEP: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\|[\s:|-]+\|?$").unwrap());
        static NOMECOL: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^(argumento|par[âa]metro|argumento/par[âa]metro)$").unwrap());
        static BORDA: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\||\|$").unwrap());
        static NEG: Lazy<Regex> = Lazy::new(|| Regex::new(r"\*\*|`").unwrap());
        static ASPAS: Lazy<Regex> = Lazy::new(|| Regex::new(r#"^["']|["']$"#).unwrap());
        let Ok(t) = std::fs::read_to_string(arq) else { return Obj::new() };
        let t = fatia(&t, 20000);
        let fm = FM.captures(&t).map(|c| c[1].to_string()).unwrap_or_default();
        let campo = |nome: &str| { let re = Regex::new(&format!(r"(?m)^{}:\s*(.*)$", regex::escape(nome))).unwrap(); ASPAS.replace_all(re.captures(&fm).map(|c| c[1].trim().to_string()).unwrap_or_default().as_str(), "").to_string() };
        let limpa = |x: &str| NEG.replace_all(x, "").trim().to_string();
        let linhas: Vec<&str> = t.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
        let mut parametros = vec![];
        if let Some(ini) = linhas.iter().position(|l| CAB.is_match(l)) {
            for l in &linhas[ini + 1..] {
                if parametros.len() >= 14 { break; }
                let l = l.trim();
                if TIT.is_match(l) { break; }
                if !l.starts_with('|') || SEP.is_match(l) { continue; }
                let celulas: Vec<String> = BORDA.replace_all(l, "").split('|').map(limpa).collect();
                if celulas[0].is_empty() || NOMECOL.is_match(&celulas[0]) { continue; }
                parametros.push(json!({ "param": corta(&celulas[0], 80), "texto": corta(&celulas[1..].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join(" · "), 260) }));
            }
        }
        let mut o = Obj::new();
        o.insert("argumentos".into(), V::String(corta(&campo("argument-hint"), 160)));
        o.insert("descricaoLonga".into(), V::String(corta(&campo("description"), 600)));
        o.insert("parametros".into(), V::Array(parametros));
        o
    };
    let mut raizes = vec![(crate::perfis::pasta_claude(), "seu")];
    if !cwd.is_empty() { raizes.push((join(cwd, ".claude"), "projeto")); }
    for (raiz, origem) in raizes {
        let pasta_cmd = join(&raiz, "commands");
        if let Ok(l) = std::fs::read_dir(&pasta_cmd) {
            for f in l.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|f| f.ends_with(".md")) {
                let arq = join(&pasta_cmd, &f);
                let mut o = Obj::new();
                o.insert("nome".into(), V::String(f.trim_end_matches(".md").into()));
                o.insert("descricao".into(), V::String(descricao_de(&arq)));
                o.insert("origem".into(), V::String(format!("comando {}", origem)));
                o.extend(detalhes_de(&arq));
                lista.push(V::Object(o));
            }
        }
        let pasta_sk = join(&raiz, "skills");
        if let Ok(l) = std::fs::read_dir(&pasta_sk) {
            for d in l.flatten().map(|e| e.file_name().to_string_lossy().to_string()) {
                let skill = join(&join(&pasta_sk, &d), "SKILL.md");
                if !std::path::Path::new(&skill).exists() { continue; }
                let mut o = Obj::new();
                o.insert("nome".into(), V::String(d));
                o.insert("descricao".into(), V::String(descricao_de(&skill)));
                o.insert("origem".into(), V::String(format!("skill {}", origem)));
                o.extend(detalhes_de(&skill));
                lista.push(V::Object(o));
            }
        }
    }
    lista
}

// Busca de arquivos do projeto para o "@" da caixa de mensagem
static CACHE_ARQUIVOS: Lazy<Mutex<HashMap<String, (f64, Vec<String>)>>> = Lazy::new(Default::default);
fn arquivos_do_projeto(cwd: &str) -> Vec<String> {
    if let Some((q, l)) = CACHE_ARQUIVOS.lock().get(cwd) { if agora_ms() - q < 60000.0 { return l.clone(); } }
    let mut lista = vec![];
    fn anda(dir: &str, rel: &str, nivel: u32, lista: &mut Vec<String>) {
        if nivel > 8 || lista.len() > 20000 { return; }
        let Ok(l) = std::fs::read_dir(dir) else { return };
        for e in l.flatten() {
            let nome = e.file_name().to_string_lossy().to_string();
            if e.file_type().map(|t| t.is_dir()).unwrap_or(false) { if !PASTAS_IGNORADAS.contains(&nome.as_str()) && !nome.starts_with('.') { anda(&join(dir, &nome), &format!("{}{}/", rel, nome), nivel + 1, lista); } }
            else { lista.push(format!("{}{}", rel, nome)); }
        }
    }
    anda(cwd, "", 0, &mut lista);
    let mut c = CACHE_ARQUIVOS.lock();
    if c.len() > 50 { c.clear(); }
    c.insert(cwd.to_string(), (agora_ms(), lista.clone()));
    lista
}
pub fn busca_arquivos(cwd: &str, termo: &str) -> Vec<String> {
    let t = termo.to_lowercase().replace('\\', "/");
    let lista = arquivos_do_projeto(cwd);
    if t.is_empty() { return lista.into_iter().take(15).collect(); }
    let pontua = |p: &str| { let pl = p.to_lowercase(); let nome = pl.rsplit('/').next().unwrap_or("").to_string(); if nome.starts_with(&t) { 0 } else if nome.contains(&t) { 1 } else if pl.contains(&t) { 2 } else { 9 } };
    let mut l: Vec<(String, i32)> = lista.into_iter().map(|p| { let n_ = pontua(&p); (p, n_) }).filter(|x| x.1 < 9).collect();
    l.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.chars().count().cmp(&b.0.chars().count())));
    l.into_iter().take(15).map(|x| x.0).collect()
}

// Conversa em Markdown
pub fn exporta_markdown(n: &mut Nucleo, projeto: &str, id: &str) -> Option<String> {
    let d = nucleo::detalhe_sessao(n, projeto, id)?;
    let mut linhas = vec![format!("# {}", if gt(&d, &["titulo"]) { gs(&d, &["titulo"]) } else { "Conversa".into() }), String::new(), format!("Projeto: {}. Modelo: {}. Exportado em {}.", gs(&d, &["projeto"]), crate::transcript::js_str(&d["modelo"]), data_pt_br(agora_ms())), String::new()];
    for e in d["eventos"].as_array().cloned().unwrap_or_default() {
        let h = data_pt_br(data_ms_v(&e["hora"]));
        let t = s(&e["texto"]);
        match gs(&e, &["tipo"]).as_str() {
            "pedido" => linhas.extend([format!("## Você ({})", h), String::new(), t, String::new()]),
            "fala" => linhas.extend([format!("## Claude ({})", h), String::new(), t, String::new()]),
            "capitulo" => linhas.extend(["---".into(), String::new(), format!("### {}", t), String::new()]),
            x @ ("comando" | "edicao" | "agente") => linhas.extend([format!("> {}: {}", if x == "comando" { "Rodou" } else if x == "edicao" { "Editou" } else { "Delegou" }, t), String::new()]),
            _ => {}
        }
    }
    Some(linhas.join("\n"))
}

// Assuntos de cada projeto, para a Nova conversa sugerir a pasta pelo texto
static CACHE_ASSUNTOS: Lazy<Mutex<HashMap<String, (f64, V)>>> = Lazy::new(Default::default);
fn palavras_de(texto: &str) -> Vec<String> {
    static CAMEL: Lazy<Regex> = Lazy::new(|| Regex::new(r"([a-z])([A-Z])").unwrap());
    static SEP: Lazy<Regex> = Lazy::new(|| Regex::new(r"[^a-z0-9]+").unwrap());
    let t = CAMEL.replace_all(texto, "$1 $2");
    let t = crate::editor::chave_locale(&t);
    SEP.split(&t).filter(|p| p.len() >= 4 && !p.chars().all(|c| c.is_ascii_digit())).map(|p| p.to_string()).collect()
}
pub fn assuntos_do_projeto(cwd: &str, titulos: &[String]) -> V {
    if let Some((q, p)) = CACHE_ASSUNTOS.lock().get(&cwd.to_lowercase()) { if agora_ms() - q < 10.0 * 60.0 * 1000.0 { return p.clone(); } }
    let mut conta: indexmap::IndexMap<String, i64> = indexmap::IndexMap::new();
    let mut soma = |texto: &str, peso: i64| { for p in palavras_de(texto) { *conta.entry(p).or_insert(0) += peso; } };
    let mut vistos = 0;
    fn varre(dir: &str, nivel: u32, vistos: &mut u32, soma: &mut dyn FnMut(&str, i64)) {
        let Ok(l) = std::fs::read_dir(dir) else { return };
        static EXT: Lazy<Regex> = Lazy::new(|| Regex::new(r"\.[^.]+$").unwrap());
        for e in l.flatten() {
            *vistos += 1;
            if *vistos > 1500 { return; }
            let nome = e.file_name().to_string_lossy().to_string();
            if nome.starts_with('.') { continue; }
            if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                if PASTAS_IGNORADAS.contains(&nome.as_str()) { continue; }
                soma(&nome, 2);
                if nivel < 2 { varre(&join(dir, &nome), nivel + 1, vistos, soma); }
            } else { soma(&EXT.replace(&nome, ""), 1); }
        }
    }
    varre(cwd, 1, &mut vistos, &mut soma);
    static TIT: Lazy<Regex> = Lazy::new(|| Regex::new(r"^#{1,3}\s").unwrap());
    for arq in ["CLAUDE.md", "README.md"] {
        if let Ok(t) = std::fs::read_to_string(join(cwd, arq)) { for l in fatia(&t, 60000).split('\n') { let l = l.strip_suffix('\r').unwrap_or(l); if TIT.is_match(l) { soma(l, 3); } } }
    }
    if let Some(p) = std::fs::read_to_string(join(cwd, "package.json")).ok().and_then(|t| parse(&t)) { soma(&s(&p["name"]), 3); soma(&s(&p["description"]), 3); }
    for t in titulos { soma(t, 3); }
    let mut pares: Vec<(String, i64)> = conta.into_iter().collect();
    pares.sort_by(|a, b| b.1.cmp(&a.1));
    let mut o = Obj::new();
    for (k, v) in pares.into_iter().take(400) { o.insert(k, V::from(v)); }
    let palavras = V::Object(o);
    CACHE_ASSUNTOS.lock().insert(cwd.to_lowercase(), (agora_ms(), palavras.clone()));
    palavras
}

// Projetos conhecidos (pastas onde já houve conversa), para iniciar conversa nova
pub fn lista_projetos(n: &mut Nucleo) -> Vec<V> {
    let mut vistos: indexmap::IndexMap<String, V> = indexmap::IndexMap::new();
    for sv in nucleo::lista_sessoes(n, false, false) {
        let cwd = gs(&sv, &["cwd"]);
        if !cwd.is_empty() && !vistos.contains_key(&cwd.to_lowercase()) { vistos.insert(cwd.to_lowercase(), json!({ "cwd": cwd, "nome": sv["nomeProjeto"], "ultimo": sv["atualizado"] })); }
    }
    let mut lista: Vec<V> = vistos.values().filter(|p| gs(p, &["nome"]) != "rascunho do app" && !crate::chat::eh_chat(&gs(p, &["cwd"])) && std::path::Path::new(&gs(p, &["cwd"])).exists())
        .map(|p| { let mut x = p.clone(); set(&mut x, "grupo", json!("Com conversas")); x }).collect();
    let raiz = std::env::var("PAINEL_RAIZ_PROJETOS").unwrap_or_else(|_| r"C:\ProjetosGit".into());
    if let Ok(l) = std::fs::read_dir(&raiz) {
        let mut ds: Vec<_> = l.flatten().collect();
        ds.sort_by_key(|e| e.file_name());
        for d in ds {
            let nome = d.file_name().to_string_lossy().to_string();
            if !d.file_type().map(|t| t.is_dir()).unwrap_or(false) || nome.starts_with('.') { continue; }
            let cwd = join(&raiz, &nome);
            if !vistos.contains_key(&cwd.to_lowercase()) { lista.push(json!({ "cwd": cwd, "nome": nome, "grupo": format!("Em {}", raiz) })); }
        }
    }
    for p in nucleo::le_dados()["pastasExtras"].as_array().cloned().unwrap_or_default() {
        let p = s(&p);
        let k = p.to_lowercase();
        if vistos.contains_key(&k) || lista.iter().any(|x| gs(x, &["cwd"]).to_lowercase() == k) || crate::chat::eh_chat(&p) || !std::path::Path::new(&p).exists() { continue; }
        let nome = { let b = basename(&p); if b.is_empty() { p.clone() } else { b } };
        lista.push(json!({ "cwd": p, "nome": nome, "grupo": "Suas pastas" }));
    }
    let casa = crate::perfis::home();
    let mut sem: Vec<V> = lista.into_iter().filter(|x| gs(x, &["cwd"]).to_lowercase() != casa.to_lowercase()).collect();
    sem.push(json!({ "cwd": casa, "nome": "Sem projeto", "grupo": "Fora de projeto", "semProjeto": true }));
    sem
}
