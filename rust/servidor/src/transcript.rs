// Leitura dos transcripts do Claude Code (.jsonl): o estado de cada conversa, montado linha a linha e lido
// só no que foi acrescentado (server.js: processaRegistro, leIncremental, leSubagentes, situacaoSessao)
use crate::js::*;
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Value as V};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};

pub const LIMITE_PULSOS: usize = 40;
pub const LIMITE_EVENTOS: usize = 400;
pub const LIMITE_TEXTO: usize = 700;
pub const LIMITE_CONVERSA: usize = 60000;
const BLOCO: usize = 8 * 1024 * 1024;
const LIMITE_LINHA: usize = 20 * 1024 * 1024;
pub const LIMITE_LINHAS_CODIGO: usize = 80;
pub const SEGUNDOS_ATIVA: f64 = 90.0;
// Teto do cache em memória (o JS não tinha: crescia com todo transcript aberto durante a vida do processo)
const MAX_CACHE: usize = 3000;
const MAX_IMAGENS: usize = 50000;
const MAX_ARQUIVOS: usize = 20000;

#[derive(Clone)]
pub struct Origem { pub arquivo: String, pub offset: u64, pub tamanho: usize }

struct Item { offset: u64, sobra: Vec<u8>, sobra_bytes: usize, inicio_sobra: u64, estado: V, mtime: f64, uso: u64,
    // O que este arquivo registrou (imagens e "Abrir"): vai junto para o cache em disco
    imagens: Vec<(String, V)>, arquivos: Vec<(String, String)>, gravado_em: f64, offset_gravado: u64 }
// Cache em disco do estado de cada transcript: na próxima abertura o app continua de onde parou, sem reler GBs
const FORMATO_CACHE: &str = "2";
fn pasta_cache() -> String { join(&crate::config::pasta_local(), "cache-transcripts") }
fn arquivo_cache(arquivo: &str) -> String { use sha1::{Digest, Sha1}; join(&pasta_cache(), &format!("{}.z", hex::encode(Sha1::digest(arquivo.to_lowercase().as_bytes())))) }
fn grava_cache(arquivo: &str, i: &Item) {
    use base64::Engine;
    let v = json!({ "formato": FORMATO_CACHE, "arquivo": arquivo, "offset": i.offset, "sobra": base64::engine::general_purpose::STANDARD.encode(&i.sobra), "sobraBytes": i.sobra_bytes, "inicioSobra": i.inicio_sobra,
        "estado": i.estado, "imagens": i.imagens.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(), "arquivos": i.arquivos.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>() });
    let _ = std::fs::create_dir_all(pasta_cache());
    let destino = arquivo_cache(arquivo);
    let tmp = format!("{}.tmp", destino);
    // Comprimido: o estado tem textos longos que se repetem (cabe em ~1/8)
    use std::io::Write;
    let mut z = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::fast());
    let _ = z.write_all(&serde_json::to_vec(&v).unwrap());
    if let Ok(b) = z.finish() { if std::fs::write(&tmp, b).is_ok() { let _ = std::fs::rename(&tmp, &destino); } }
}
fn le_cache(arquivo: &str, tamanho: u64, relogio: u64) -> Option<Item> {
    use base64::Engine;
    let mut cru = vec![];
    std::io::Read::read_to_end(&mut flate2::read::DeflateDecoder::new(&std::fs::read(arquivo_cache(arquivo)).ok()?[..]), &mut cru).ok()?;
    let v: V = serde_json::from_slice(&cru).ok()?;
    if gs(&v, &["formato"]) != FORMATO_CACHE || gs(&v, &["arquivo"]) != arquivo { return None; }
    let offset = n(&v["offset"]) as u64;
    if offset > tamanho { return None; }
    let par = |x: &V| x.as_array().map(|a| (s(&a[0]), a[1].clone()));
    Some(Item { offset, sobra: base64::engine::general_purpose::STANDARD.decode(gs(&v, &["sobra"])).unwrap_or_default(), sobra_bytes: n(&v["sobraBytes"]) as usize, inicio_sobra: n(&v["inicioSobra"]) as u64,
        estado: v["estado"].clone(), mtime: 0.0, uso: relogio,
        imagens: v["imagens"].as_array().map(|a| a.iter().filter_map(par).collect()).unwrap_or_default(),
        arquivos: v["arquivos"].as_array().map(|a| a.iter().filter_map(|x| par(x).map(|(k, c)| (k, s(&c)))).collect()).unwrap_or_default(),
        gravado_em: agora_ms(), offset_gravado: offset })
}
// Cache em disco sem uso há 30 dias (transcript apagado ou parado): sai
pub fn limpa_cache_disco() {
    let Ok(l) = std::fs::read_dir(pasta_cache()) else { return };
    for e in l.flatten() { if e.metadata().map(|m| agora_ms() - mtime_ms(&m) > 30.0 * 86400e3).unwrap_or(false) { let _ = std::fs::remove_file(e.path()); } }
}

pub struct Leitura {
    cache: HashMap<String, Item>,
    // id -> onde a imagem está no transcript (o conteúdo é lido na hora)
    pub imagens: HashMap<String, V>,
    // id secreto -> caminho de relatório/arquivo citado (botão "Abrir")
    pub arquivos_abriveis: HashMap<String, String>,
    sal: [u8; 16],
    pub seq_pulso: f64,
    relogio: u64,
    // Registros feitos durante a leitura do arquivo atual (para o cache em disco dele)
    novas_imagens: Vec<(String, V)>, novos_arquivos: Vec<(String, String)>,
}

impl Leitura {
    pub fn nova() -> Self {
        use rand::RngCore;
        // Sal fixo por computador (os ids de "Abrir" e de imagem continuam valendo depois de reabrir o app)
        let arq_sal = join(&crate::config::pasta_local(), "sal.bin");
        let mut sal = [0u8; 16];
        match std::fs::read(&arq_sal) { Ok(b) if b.len() == 16 => sal.copy_from_slice(&b), _ => { rand::thread_rng().fill_bytes(&mut sal); let _ = std::fs::create_dir_all(crate::config::pasta_local()); let _ = std::fs::write(&arq_sal, sal); } }
        Leitura { cache: HashMap::new(), imagens: HashMap::new(), arquivos_abriveis: HashMap::new(), sal, seq_pulso: agora_ms(), relogio: 0, novas_imagens: vec![], novos_arquivos: vec![] }
    }
    pub fn mtime_cache(&self, arquivo: &str) -> Option<f64> { self.cache.get(arquivo).map(|i| i.mtime) }
    pub fn esquece(&mut self, arquivo: &str) { self.cache.remove(arquivo); }
}

pub fn pasta_do_projeto(cwd: &str) -> String { cwd.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect() }

pub fn nome_projeto(pasta: &str) -> String {
    static RASCUNHO: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)scratch-workspaces").unwrap());
    if RASCUNHO.is_match(pasta) { return "rascunho do app".into(); }
    pasta.split('-').filter(|x| !x.is_empty()).last().map(|x| x.to_string()).unwrap_or_else(|| pasta.to_string())
}

pub fn limpa_texto_usuario(texto: &str) -> String {
    static CMD: Lazy<Regex> = Lazy::new(|| Regex::new(r"<command-name>([\s\S]*?)</command-name>").unwrap());
    static ARGS: Lazy<Regex> = Lazy::new(|| Regex::new(r"<command-args>([\s\S]*?)</command-args>").unwrap());
    static LEMBRETE: Lazy<Regex> = Lazy::new(|| Regex::new(r"<system-reminder>[\s\S]*?</system-reminder>").unwrap());
    static TAGS: Lazy<Regex> = Lazy::new(|| Regex::new(r"</?(command-name|command-message|command-args|local-command-stdout)>").unwrap());
    if let Some(c) = CMD.captures(texto) {
        let args = ARGS.captures(texto).map(|a| a[1].to_string()).unwrap_or_default();
        let nome = c[1].trim().to_string();
        let nome = if nome.starts_with('/') { nome } else { format!("/{}", nome) };
        return format!("{} {}", nome, args.trim()).trim().to_string();
    }
    TAGS.replace_all(&LEMBRETE.replace_all(texto, ""), "").trim().to_string()
}

pub fn estado_vazio() -> V {
    json!({
        "titulo": "", "modelo": "", "esforco": "", "custo": null, "inicio": null, "ultimo": null,
        "eventos": [], "plano": [], "tarefas": {}, "agentes": {}, "tokens": {}, "porId": {},
        "contagem": { "leituras": 0, "edicoes": 0, "comandos": 0, "bloqueios": 0, "refinados": 0, "pedidos": 0 },
        "contexto": 0, "serieContexto": [], "modelos": {}, "trocas": [], "compactacoes": [], "ttlCacheMin": 5,
        "turnoEncerrado": false, "fimTurno": null, "pergunta": null,
        "tarefasNotificadas": {},
        "reescritas": [],
        "custoPorDia": {}, "ultimoIdCusto": null, "ultimoCustoId": 0, "ultimoDiaCusto": null,
    })
}

// Preço por milhão de tokens: entrada, saída, leitura de cache, gravação de cache 5 min e 1 h
const PRECOS_MODELO: &[(&str, [f64; 5])] = &[
    ("fable-5-1", [10.0, 50.0, 0.25, 12.5, 20.0]), ("fable", [10.0, 50.0, 1.0, 12.5, 20.0]),
    ("opus-5-5", [4.0, 20.0, 0.2, 5.0, 8.0]), ("opus-4-1", [15.0, 75.0, 1.5, 18.75, 30.0]), ("opus-4-2025", [15.0, 75.0, 1.5, 18.75, 30.0]), ("opus", [5.0, 25.0, 0.5, 6.25, 10.0]),
    ("sonnet-5-5", [2.0, 10.0, 0.2, 2.5, 4.0]), ("sonnet", [3.0, 15.0, 0.3, 3.75, 6.0]),
    ("haiku", [1.0, 5.0, 0.1, 1.25, 2.0]),
];

pub fn custo_da_resposta(modelo: &str, u: &V) -> f64 {
    let Some((_, p)) = PRECOS_MODELO.iter().find(|(c, _)| modelo.contains(c)) else { return 0.0 };
    let cc = g(u, &["cache_creation"]);
    let uma = n(g(cc, &["ephemeral_1h_input_tokens"]));
    let cinco = if !g(cc, &["ephemeral_5m_input_tokens"]).is_null() { n(g(cc, &["ephemeral_5m_input_tokens"])) } else { (n(g(u, &["cache_creation_input_tokens"])) - uma).max(0.0) };
    (n(g(u, &["input_tokens"])) * p[0] + n(g(u, &["output_tokens"])) * p[1] + n(g(u, &["cache_read_input_tokens"])) * p[2] + cinco * p[3] + uma * p[4]) / 1e6
}

fn soma_custo(estado: &mut V, r: &V, msg: &V) {
    let modelo = gs(msg, &["model"]);
    if !gt(msg, &["usage"]) || modelo.is_empty() || modelo == "<synthetic>" || !gt(r, &["timestamp"]) { return; }
    let valor = custo_da_resposta(&modelo, &msg["usage"]);
    let id = gs(msg, &["id"]);
    if !id.is_empty() && V::String(id.clone()) == estado["ultimoIdCusto"] {
        let dia = gs(estado, &["ultimoDiaCusto"]);
        let anterior = n(&estado["ultimoCustoId"]);
        let dias = obj_em(estado, "custoPorDia");
        let atual = n_o(dias.get(&dia));
        dias.insert(dia, num_f(atual + valor - anterior));
    } else {
        let dia = dia_local(Some(data_ms_v(&r["timestamp"])));
        let dias = obj_em(estado, "custoPorDia");
        let atual = n_o(dias.get(&dia));
        dias.insert(dia.clone(), num_f(atual + valor));
        set(estado, "ultimoIdCusto", if id.is_empty() { V::Null } else { V::String(id) });
        set(estado, "ultimoDiaCusto", V::String(dia));
    }
    set(estado, "ultimoCustoId", num_f(valor));
}
// Número de ponto flutuante sem virar inteiro (custos)
pub fn num_f(f: f64) -> V { serde_json::Number::from_f64(f).map(V::Number).unwrap_or(V::from(0)) }

// Custo de hoje da conversa somado ao dos agentes dela (transcripts em <sessão>/subagents)
pub fn custo_hoje_sessao(l: &mut Leitura, pasta_sessao: &str, estado: &V) -> f64 {
    let hoje = dia_local(None);
    let mut total = n(g(estado, &["custoPorDia", &hoje]));
    let pasta = join(pasta_sessao, "subagents");
    if let Ok(lista) = std::fs::read_dir(&pasta) {
        let meia = meia_noite_local(&hoje);
        for e in lista.flatten() {
            let nome = e.file_name().to_string_lossy().to_string();
            if !nome.ends_with(".jsonl") { continue; }
            let arquivo = join(&pasta, &nome);
            if e.metadata().map(|m| mtime_ms(&m)).unwrap_or(0.0) < meia { continue; }
            if let Some(c) = com_estado(l, &arquivo, |e| n(g(e, &["custoPorDia", &hoje]))) { total += c; }
        }
    }
    total
}

pub fn trecho_codigo(texto: &str, max_linhas: usize) -> V {
    let total = texto.bytes().filter(|&b| b == b'\n').count() + 1;
    let fim = if total > max_linhas { texto.match_indices('\n').nth(max_linhas - 1).map(|(i, _)| i).unwrap_or(texto.len()) } else { texto.len() };
    json!({ "total": total, "texto": fatia(&texto[..fim], 12000), "cortado": total > max_linhas })
}

// Resumo curto de uma chamada de ferramenta, para a linha do tempo
pub fn resumo_ferramenta(nome: &str, entrada: &V) -> V {
    let arquivo = [g(entrada, &["file_path"]), g(entrada, &["notebook_path"]), g(entrada, &["path"])].into_iter().find(|v| tru(v)).cloned().unwrap_or(V::Null);
    let es = |k: &str| gs(entrada, &[k]);
    match nome {
        "Bash" | "PowerShell" => {
            let texto = if tru(&entrada["description"]) { es("description") } else { corta(&es("command"), 120) };
            return json!({ "tipo": "comando", "texto": texto, "codigo": { "tipo": "comando", "entrada": trecho_codigo(&es("command"), LIMITE_LINHAS_CODIGO) } });
        }
        "Read" => return json!({ "tipo": "leitura", "texto": arquivo }),
        "Write" => return json!({ "tipo": "edicao", "texto": arquivo, "codigo": { "tipo": "arquivo", "conteudo": trecho_codigo(&es("content"), LIMITE_LINHAS_CODIGO) } }),
        "Edit" => return json!({ "tipo": "edicao", "texto": arquivo, "codigo": { "tipo": "diff", "trocas": [{ "antes": trecho_codigo(&es("old_string"), 40), "depois": trecho_codigo(&es("new_string"), 40) }] } }),
        "MultiEdit" => {
            let trocas: Vec<V> = entrada["edits"].as_array().map(|a| a.iter().take(10).map(|e| json!({ "antes": trecho_codigo(&gs(e, &["old_string"]), 25), "depois": trecho_codigo(&gs(e, &["new_string"]), 25) })).collect()).unwrap_or_default();
            return json!({ "tipo": "edicao", "texto": arquivo, "codigo": { "tipo": "diff", "trocas": trocas } });
        }
        "NotebookEdit" => return json!({ "tipo": "edicao", "texto": arquivo, "codigo": { "tipo": "arquivo", "conteudo": trecho_codigo(&es("new_source"), LIMITE_LINHAS_CODIGO) } }),
        "Grep" => return json!({ "tipo": "busca", "texto": format!("\"{}\"{}", js_str(&entrada["pattern"]), if tru(&entrada["path"]) { format!(" em {}", es("path")) } else { String::new() }) }),
        "Glob" => return json!({ "tipo": "busca", "texto": entrada.get("pattern").cloned().unwrap_or(V::Null) }),
        "Agent" | "Task" => return json!({ "tipo": "agente", "texto": format!("{}: {}", if tru(&entrada["subagent_type"]) { es("subagent_type") } else { "agente".into() }, es("description")), "detalhe": entrada.get("prompt").cloned().unwrap_or(V::Null) }),
        "Skill" => return json!({ "tipo": "skill", "texto": format!("{}{}", js_str(&entrada["skill"]), if tru(&entrada["args"]) { format!(" {}", es("args")) } else { String::new() }) }),
        "AskUserQuestion" => {
            let t: Vec<String> = entrada["questions"].as_array().map(|a| a.iter().map(|q| js_str(&q["question"])).collect()).unwrap_or_default();
            return json!({ "tipo": "pergunta", "texto": t.join(" / ") });
        }
        "WebSearch" => return json!({ "tipo": "web", "texto": entrada.get("query").cloned().unwrap_or(V::Null) }),
        "WebFetch" => return json!({ "tipo": "web", "texto": entrada.get("url").cloned().unwrap_or(V::Null) }),
        "SendMessage" => return json!({ "tipo": "agente", "texto": format!("mensagem para {}", js_str(&entrada["to"])), "detalhe": entrada.get("message").cloned().unwrap_or(V::Null) }),
        _ => {}
    }
    static MCP: Lazy<Regex> = Lazy::new(|| Regex::new(r"^mcp__[^_]+(__)?").unwrap());
    static ULT: Lazy<Regex> = Lazy::new(|| Regex::new(r"^.*__").unwrap());
    let curto = ULT.replace(&MCP.replace(nome, ""), "").to_string();
    let principal = ["url", "query", "text", "command"].iter().map(|k| &entrada[*k]).find(|v| tru(v)).map(s).unwrap_or_default();
    json!({ "tipo": "ferramenta", "texto": format!("{}{}", curto, if principal.is_empty() { String::new() } else { format!(": {}", principal) }) })
}
// `${x}` do JS (undefined vira "undefined")
pub fn js_str(v: &V) -> String { match v { V::Null => "undefined".into(), outro => s(outro) } }

fn texto_de_conteudo(c: &V) -> String {
    match c { V::Array(a) => a.iter().map(|x| gs(x, &["text"])).collect::<Vec<_>>().join("\n"), outro => s(outro) }
}

// TaskCreate ganha id sequencial na hora; o resultado ("Task #N created") traz o id real que o TaskUpdate usa
fn acerta_id_tarefa(estado: &mut V, b: &V) {
    static RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"Task #(\d+) created").unwrap());
    let tid = gs(b, &["tool_use_id"]);
    let provisorio = gs(estado, &["tarefasCriadas", &tid]);
    if provisorio.is_empty() { return; }
    obj_em(estado, "tarefasCriadas").remove(&tid);
    let texto = texto_de_conteudo(&b["content"]);
    let real = RE.captures(&texto).map(|c| c[1].to_string()).unwrap_or_default();
    if gt(b, &["is_error"]) || real.is_empty() || real == provisorio || !estado["tarefas"].get(&provisorio).is_some() || estado["tarefas"].get(&real).is_some() { return; }
    let mut reordenadas = Obj::new();
    for (id, t) in estado["tarefas"].as_object().cloned().unwrap_or_default() { reordenadas.insert(if id == provisorio { real.clone() } else { id }, t); }
    let plano: Vec<V> = reordenadas.values().cloned().collect();
    set(estado, "tarefas", V::Object(reordenadas));
    set(estado, "plano", V::Array(plano));
    let ult = n(&estado["ultimaTarefa"]).max(real.parse::<f64>().unwrap_or(0.0));
    set(estado, "ultimaTarefa", num(ult));
}

// Atualiza a lista de progresso a partir das ferramentas de plano/tarefas
fn atualiza_plano(estado: &mut V, nome: &str, entrada: &V) -> bool {
    if nome == "TodoWrite" && entrada["todos"].is_array() {
        let p: Vec<V> = entrada["todos"].as_array().unwrap().iter().map(|t| json!({ "texto": if tru(&t["content"]) { t["content"].clone() } else { t.get("activeForm").cloned().unwrap_or(V::Null) }, "status": t.get("status").cloned().unwrap_or(V::Null) })).collect();
        set(estado, "plano", V::Array(p));
        return true;
    }
    if nome.ends_with("wrap_up") {
        for i in arr_em(estado, "plano").iter_mut() { if gs(i, &["status"]) == "in_progress" { set(i, "status", json!("completed")); } }
        return true;
    }
    if nome.ends_with("update_plan") {
        if let Some(itens) = entrada["items"].as_array() {
            let p: Vec<V> = itens.iter().map(|i| json!({ "texto": i.get("content").cloned().unwrap_or(V::Null), "status": i.get("status").cloned().unwrap_or(V::Null) })).collect();
            set(estado, "plano", V::Array(p));
        } else {
            let p = arr_em(estado, "plano");
            if tru(&entrada["advance"]) {
                if let Some(atual) = p.iter().position(|i| gs(i, &["status"]) == "in_progress") { set(&mut p[atual], "status", json!("completed")); }
                if let Some(prox) = p.iter().position(|i| gs(i, &["status"]) == "pending") { set(&mut p[prox], "status", json!("in_progress")); }
            }
            if let Some(feitos) = entrada["done"].as_array() {
                for nv in feitos { let k = n(nv) as i64 - 1; if k >= 0 && (k as usize) < p.len() { set(&mut p[k as usize], "status", json!("completed")); } }
            }
            let ini = n(&entrada["start"]) as i64;
            if ini > 0 && (ini as usize) <= p.len() {
                for i in p.iter_mut() { if gs(i, &["status"]) == "in_progress" { set(i, "status", json!("pending")); } }
                set(&mut p[ini as usize - 1], "status", json!("in_progress"));
            }
        }
        return true;
    }
    if nome == "TaskCreate" {
        let ult = n(&estado["ultimaTarefa"]) + 1.0;
        set(estado, "ultimaTarefa", num(ult));
        let id = num_str(ult);
        let texto = if tru(&entrada["subject"]) { entrada["subject"].clone() } else { entrada.get("description").cloned().unwrap_or(V::Null) };
        obj_em(estado, "tarefas").insert(id, json!({ "texto": texto, "status": "pending" }));
        let plano: Vec<V> = estado["tarefas"].as_object().unwrap().values().cloned().collect();
        set(estado, "plano", V::Array(plano));
        return true;
    }
    if nome == "TaskUpdate" {
        let tid = s(&entrada["taskId"]);
        if estado["tarefas"].get(&tid).is_none() { return false; }
        let tarefas = obj_em(estado, "tarefas");
        if gs(entrada, &["status"]) == "deleted" { tarefas.remove(&tid); } else {
            let t = tarefas.get_mut(&tid).unwrap();
            if tru(&entrada["subject"]) { set(t, "texto", entrada["subject"].clone()); }
            if tru(&entrada["status"]) { set(t, "status", entrada["status"].clone()); }
        }
        let plano: Vec<V> = estado["tarefas"].as_object().unwrap().values().cloned().collect();
        set(estado, "plano", V::Array(plano));
        return true;
    }
    false
}

fn soma_tokens(estado: &mut V, modelo: &V, uso: &V) {
    if !tru(modelo) || !tru(uso) { return; }
    let tokens = obj_em(estado, "tokens");
    let t = tokens.entry(s(modelo)).or_insert_with(|| json!({ "entrada": 0, "cacheLido": 0, "cacheGravado": 0, "saida": 0, "chamadas": 0 }));
    soma(t, "entrada", n(&uso["input_tokens"]));
    soma(t, "cacheLido", n(&uso["cache_read_input_tokens"]));
    soma(t, "cacheGravado", n(&uso["cache_creation_input_tokens"]));
    soma(t, "saida", n(&uso["output_tokens"]));
    soma(t, "chamadas", 1.0);
}

fn registra_pulso(l: &mut Leitura, estado: &mut V, hora: &V, dir: &str) {
    if !tru(hora) { return; }
    l.seq_pulso += 1.0;
    let pulsos = arr_em(estado, "pulsos");
    pulsos.push(json!({ "hora": hora, "dir": dir, "seq": num(l.seq_pulso) }));
    if pulsos.len() > LIMITE_PULSOS { let tirar = pulsos.len() - LIMITE_PULSOS; pulsos.drain(0..tirar); }
}

fn adiciona_evento(l: &mut Leitura, estado: &mut V, evento: V) {
    let tipo = gs(&evento, &["tipo"]);
    if tipo == "pedido" && estado["reescritas"].is_array() {
        let hora = data_ms_v(&evento["hora"]);
        let texto = evento["texto"].clone();
        if let Some(p) = arr_em(estado, "reescritas").iter_mut().rev().find(|x| !tru(&x["original"]) && (hora - data_ms_v(&x["hora"])).abs() <= 120000.0) { set(p, "original", texto); }
        set(estado, "ultimoPedido", evento.clone());
    }
    let dir = if tipo == "pedido" || tipo == "retorno" { "in" } else if ["notificacao", "interrompido", "compactacao", "troca", "capitulo", "proximo", "refinado"].contains(&tipo.as_str()) { "" } else { "out" };
    if !dir.is_empty() { registra_pulso(l, estado, &evento["hora"].clone(), dir); }
    let id = gs(&evento, &["id"]);
    arr_em(estado, "eventos").push(evento);
    if !id.is_empty() {
        // porId guarda o índice do evento (no JS era a referência ao mesmo objeto)
        let idx = estado["eventos"].as_array().unwrap().len() - 1;
        obj_em(estado, "porIdx").insert(id, V::from(idx));
    }
    let total = estado["eventos"].as_array().unwrap().len();
    if total as f64 > LIMITE_EVENTOS as f64 * 1.5 {
        let tirar = total - LIMITE_EVENTOS;
        let removidos: Vec<V> = arr_em(estado, "eventos").drain(0..tirar).collect();
        let por = obj_em(estado, "porIdx");
        for e in removidos { let id = gs(&e, &["id"]); if !id.is_empty() { por.remove(&id); } }
        for (_, v) in por.iter_mut() { *v = V::from(n(v) as usize - tirar); }
    }
}
// Evento pelo id da ferramenta (o porId do JS)
fn evento_por_id<'a>(estado: &'a mut V, id: &str) -> Option<&'a mut V> {
    let idx = estado["porIdx"].get(id).map(|v| n(v) as usize)?;
    estado["eventos"].as_array_mut()?.get_mut(idx)
}

// Imagens vistas nas conversas: guarda só onde está no transcript
fn guarda_imagens(l: &mut Leitura, blocos: &V, origem: Option<&Origem>, chave_bloco: &str) -> Vec<V> {
    use sha1::{Digest, Sha1};
    let mut ids = vec![];
    let Some(o) = origem else { return ids };
    let mut k = 0;
    for c in blocos.as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        if gs(c, &["type"]) != "image" || gs(c, &["source", "type"]) != "base64" || !gt(c, &["source", "data"]) { continue; }
        let id = hex::encode(Sha1::digest(format!("{}:{}:{}:{}", o.arquivo, o.offset, chave_bloco, k).as_bytes()))[..20].to_string();
        let tipo = { let t = gs(c, &["source", "media_type"]); if t.is_empty() { "image/png".into() } else { t } };
        if l.imagens.len() >= MAX_IMAGENS { l.imagens.clear(); }
        let ponteiro = json!({ "arquivo": o.arquivo, "offset": o.offset, "tamanho": o.tamanho, "chaveBloco": chave_bloco, "n": k, "tipo": tipo });
        l.novas_imagens.push((id.clone(), ponteiro.clone()));
        l.imagens.insert(id.clone(), ponteiro);
        ids.push(V::String(id));
        k += 1;
    }
    ids
}

static EXTENSOES_RELATORIO: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)\.(html?|pdf|md|csv|tsv|txt|json|xlsx?|docx?|pptx?|png|jpe?g|gif|svg|webp)$").unwrap());
static ESQUEMA: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^[a-z]+://").unwrap());
static FILE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^file:///?").unwrap());
static ANCORA: Lazy<Regex> = Lazy::new(|| Regex::new(r"[#?].*$").unwrap());

pub fn registra_arquivo(l: &mut Leitura, caminho: &str, cwd: &str) -> Option<String> {
    use hmac::{Hmac, Mac};
    if caminho.is_empty() || !EXTENSOES_RELATORIO.is_match(caminho) || ESQUEMA.is_match(caminho) { return None; }
    let limpo = ANCORA.replace(&FILE.replace(caminho, ""), "").to_string();
    let absoluto = resolve(if cwd.is_empty() { "." } else { cwd }, &limpo);
    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(&l.sal).unwrap();
    mac.update(absoluto.to_lowercase().as_bytes());
    let id = hex::encode(mac.finalize().into_bytes())[..24].to_string();
    if l.arquivos_abriveis.len() >= MAX_ARQUIVOS { l.arquivos_abriveis.clear(); }
    l.novos_arquivos.push((id.clone(), absoluto.clone()));
    l.arquivos_abriveis.insert(id.clone(), absoluto);
    Some(id)
}

// Links para arquivos citados numa resposta: [texto](caminho), `caminho` e imagem com caminho absoluto solto
fn arquivos_citados(l: &mut Leitura, texto: &str, cwd: &str) -> Vec<V> {
    static LINK: Lazy<Regex> = Lazy::new(|| Regex::new(r"\[([^\]\n]+)\]\(([^)\s]+)\)").unwrap());
    static CRASE: Lazy<Regex> = Lazy::new(|| Regex::new(r"`([^`\n]+\.[A-Za-z]{2,5})`").unwrap());
    static SOLTO: Lazy<fancy_regex::Regex> = Lazy::new(|| fancy_regex::Regex::new(r#"(?im)(?:^|[\s(:"'])([A-Za-z]:[\\/][^\s`"'<>|*?()]+\.(?:png|jpe?g|gif|webp|svg))(?=$|[\s),.;:!?"'])"#).unwrap());
    let mut candidatos: Vec<String> = vec![];
    for m in LINK.captures_iter(texto) { candidatos.push(m[2].to_string()); }
    for m in CRASE.captures_iter(texto) { candidatos.push(m[1].to_string()); }
    if texto.contains(":\\") || texto.contains(":/") { for m in SOLTO.captures_iter(texto).flatten() { if let Some(c) = m.get(1) { candidatos.push(c.as_str().to_string()); } } }
    let mut achados: Vec<(String, V)> = vec![];
    for c in candidatos {
        if !EXTENSOES_RELATORIO.is_match(&ANCORA.replace(&c, "")) { continue; }
        let absoluto = resolve(if cwd.is_empty() { "." } else { cwd }, &ANCORA.replace(&FILE.replace(&c, ""), ""));
        if achados.iter().any(|(a, _)| *a == absoluto) || !std::path::Path::new(&absoluto).exists() { continue; }
        let id = registra_arquivo(l, &absoluto, "");
        achados.push((absoluto.clone(), json!({ "id": id, "nome": basename(&absoluto) })));
    }
    achados.into_iter().map(|(_, v)| v).collect()
}

// Relê a linha do transcript e devolve os bytes da imagem
pub fn le_imagem(ponteiro: &V) -> Option<Vec<u8>> {
    use base64::Engine;
    let mut f = std::fs::File::open(gs(ponteiro, &["arquivo"])).ok()?;
    let tamanho = n(&ponteiro["tamanho"]) as usize;
    let mut buf = vec![0u8; tamanho];
    f.seek(SeekFrom::Start(n(&ponteiro["offset"]) as u64)).ok()?;
    f.read_exact(&mut buf).ok()?;
    let registro: V = serde_json::from_slice(&buf).ok()?;
    let chave = gs(ponteiro, &["chaveBloco"]);
    let mut blocos = g(&registro, &["message", "content"]).clone();
    if chave == "comentario" {
        let p = g(&registro, &["attachment", "prompt"]);
        blocos = if p.is_array() { p.clone() } else { json!([]) };
    } else if chave != "mensagem" {
        let r = blocos.as_array().and_then(|a| a.iter().find(|b| gs(b, &["type"]) == "tool_result" && gs(b, &["tool_use_id"]) == chave)).cloned();
        blocos = r.map(|x| x["content"].clone()).unwrap_or(json!([]));
    }
    let imgs: Vec<&V> = blocos.as_array()?.iter().filter(|c| gs(c, &["type"]) == "image").collect();
    let img = imgs.get(n(&ponteiro["n"]) as usize)?;
    base64::engine::general_purpose::STANDARD.decode(gs(img, &["source", "data"])).ok()
}

fn campo_tag(texto: &str, nome: &str) -> String {
    let re = Regex::new(&format!(r"<{0}>([\s\S]*?)</{0}>", regex::escape(nome))).unwrap();
    re.captures(texto).map(|c| c[1].trim().to_string()).unwrap_or_default()
}

static NULO: V = V::Null;
static OBJ_VAZIO: Lazy<V> = Lazy::new(|| json!({}));
// Processa um registro do .jsonl (origem = arquivo e posição da linha, para achar imagens depois)
pub fn processa_registro(l: &mut Leitura, estado: &mut V, r: &V, origem: Option<&Origem>) {
    static NOTIF: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\s*<task-notification>").unwrap());
    static LOCAL: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\s*<local-command-(stdout|stderr)>").unwrap());
    static INTERROMPIDO: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\s*\[Request interrupted by user").unwrap());
    static HANDBACK: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\[Subagent hand-back\][\s\S]*?The report follows:\s*").unwrap());
    static RECUO: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?m)^ {2}").unwrap());
    static ACOMPANHAR: Lazy<fancy_regex::Regex> = Lazy::new(|| fancy_regex::Regex::new(r#"ACOMPANHAR:\s*([A-Za-z]:\\[^'"`$;&|<>\r\n*?]+?\.[A-Za-z0-9]{1,8})(?=["'\s]|$)"#).unwrap());
    static BLOQUEADO: Lazy<Regex> = Lazy::new(|| Regex::new(r"Bloqueado:").unwrap());
    let lateral = gt(r, &["isSidechain"]);
    let ts = r.get("timestamp").cloned().unwrap_or(V::Null);
    let tipo_r = gs(r, &["type"]);
    if tru(&ts) {
        if !tru(&estado["inicio"]) { set(estado, "inicio", ts.clone()); }
        set(estado, "ultimo", ts.clone());
    }
    if gt(r, &["cwd"]) && !lateral {
        set(estado, "cwd", r["cwd"].clone());
        obj_em(estado, "cwds").insert(pasta_do_projeto(&gs(r, &["cwd"])).to_lowercase(), r["cwd"].clone());
    }
    if tipo_r == "ai-title" { set(estado, "titulo", r.get("aiTitle").cloned().unwrap_or(V::Null)); return; }
    if tipo_r == "queue-operation" && gs(r, &["operation"]) == "enqueue" && NOTIF.is_match(&gs(r, &["content"])) {
        let c = gs(r, &["content"]);
        let id = campo_tag(&c, "task-id");
        if !id.is_empty() {
            obj_em(estado, "tarefasNotificadas").insert(id.clone(), V::String(campo_tag(&c, "status")));
            obj_em(estado, "horaNotificacao").insert(id, ts.clone());
        }
        return;
    }
    if tipo_r == "user" && gt(r, &["permissionMode"]) && !lateral { set(estado, "modo", r["permissionMode"].clone()); }
    if tipo_r == "cost-state" { set(estado, "custo", r.get("totalCostUSD").cloned().unwrap_or(V::Null)); return; }
    if tipo_r == "system" && gs(r, &["subtype"]) == "stop_hook_summary" && !lateral {
        set(estado, "turnoEncerrado", V::Bool(true));
        set(estado, "fimTurno", ts.clone());
        return;
    }
    if tipo_r == "system" && gs(r, &["subtype"]) == "compact_boundary" {
        let m: &V = r.get("compactMetadata").unwrap_or(&OBJ_VAZIO);
        let auto = gs(&m, &["trigger"]) == "auto";
        let antes = if tru(&m["preTokens"]) { m["preTokens"].clone() } else { V::from(0) };
        let depois = if tru(&m["postTokens"]) { m["postTokens"].clone() } else { V::from(0) };
        arr_em(estado, "compactacoes").push(json!({ "hora": ts, "automatico": auto, "antes": antes, "depois": depois }));
        let fmt = |v: &V| if tru(v) { s(v) } else { "?".into() };
        let texto = format!("A conversa foi resumida{}: de {} para {} tokens", if auto { " automaticamente" } else { "" }, fmt(&m["preTokens"]), fmt(&m["postTokens"]));
        adiciona_evento(l, estado, json!({ "tipo": "compactacao", "hora": ts, "texto": texto }));
        return;
    }
    if tipo_r == "attachment" {
        let anexo: &V = r.get("attachment").unwrap_or(&OBJ_VAZIO);
        let blocos_com = if anexo["prompt"].is_array() { Some(anexo["prompt"].clone()) } else { None };
        let texto_com = match &blocos_com {
            Some(b) => b.as_array().unwrap().iter().filter(|x| gs(x, &["type"]) == "text").map(|x| js_str(&x["text"])).collect::<Vec<_>>().join("\n"),
            None => s(&anexo["prompt"]),
        };
        if gs(&anexo, &["type"]) == "queued_command" && tru(&anexo["prompt"]) && !lateral && !texto_com.trim().starts_with('<') {
            soma(obj_em_v(estado, "contagem"), "pedidos", 1.0);
            let coladas = match &blocos_com { Some(b) => guarda_imagens(l, b, origem, "comentario"), None => vec![] };
            let mut ev = json!({ "tipo": "pedido", "hora": ts, "texto": corta(&limpa_texto_usuario(&texto_com), LIMITE_CONVERSA), "comentario": true });
            if !coladas.is_empty() { set(&mut ev, "imagens", V::Array(coladas)); }
            adiciona_evento(l, estado, ev);
            return;
        }
        if gs(&anexo, &["type"]) == "hook_additional_context" && anexo.get("content").map(|c| c.to_string()).unwrap_or_else(|| "\"\"".into()).contains("PROMPT REFINADO") {
            let conteudo = if tru(&anexo["content"]) { anexo["content"].clone() } else if tru(&anexo["additionalContext"]) { anexo["additionalContext"].clone() } else { V::String(String::new()) };
            soma(obj_em_v(estado, "contagem"), "refinados", 1.0);
            let bruto = match &conteudo { V::Array(a) => a.iter().map(s).collect::<Vec<_>>().join("\n"), o => s(o) };
            let refinado = corta(&bruto, LIMITE_CONVERSA);
            adiciona_evento(l, estado, json!({ "tipo": "refinado", "hora": ts, "texto": refinado }));
            static CAB: Lazy<Regex> = Lazy::new(|| Regex::new(r"^PROMPT REFINADO[^\n]*\n").unwrap());
            arr_em(estado, "reescritas").push(json!({ "hora": ts, "original": null, "reescrito": CAB.replace(&refinado, "").trim() }));
            let ultimo = estado.get("ultimoPedido").cloned();
            if let Some(u) = ultimo {
                if tru(&u) && (data_ms_v(&ts) - data_ms_v(&u["hora"])).abs() <= 120000.0 && !estado["reescritas"].as_array().unwrap().iter().any(|x| x["original"] == u["texto"]) {
                    let re = arr_em(estado, "reescritas"); let k = re.len() - 1; set(&mut re[k], "original", u["texto"].clone());
                }
            }
            let re = arr_em(estado, "reescritas"); if re.len() > 300 { re.remove(0); }
        }
        return;
    }
    let msg: &V = match r.get("message") { Some(m) if tru(m) => m, _ => return };
    let conteudo: &V = msg.get("content").unwrap_or(&NULO);
    if tipo_r == "user" {
        if !lateral { set(estado, "esperaModelo", ts.clone()); }
        let texto_bruto = match &conteudo { V::String(t) => t.clone(), V::Array(a) => a.iter().find(|b| gs(b, &["type"]) == "text").map(|b| gs(b, &["text"])).unwrap_or_default(), _ => String::new() };
        if !lateral && LOCAL.is_match(&texto_bruto) {
            set(estado, "esperaModelo", V::Null);
            set(estado, "turnoEncerrado", V::Bool(true));
            set(estado, "fimTurno", ts.clone());
            return;
        }
        if NOTIF.is_match(&texto_bruto) {
            let situacao = campo_tag(&texto_bruto, "status");
            let tid = campo_tag(&texto_bruto, "task-id");
            if !tid.is_empty() {
                obj_em(estado, "tarefasNotificadas").insert(tid.clone(), V::String(situacao.clone()));
                obj_em(estado, "horaNotificacao").insert(tid, ts.clone());
            }
            if lateral { return; }
            set(estado, "turnoEncerrado", V::Bool(false));
            let resumo = campo_tag(&texto_bruto, "summary");
            adiciona_evento(l, estado, json!({ "tipo": "notificacao", "hora": ts, "situacao": situacao, "texto": if resumo.is_empty() { "Aviso do sistema sobre uma tarefa em segundo plano".to_string() } else { resumo }, "detalhe": campo_tag(&texto_bruto, "note") }));
            return;
        }
        if gt(r, &["isMeta"]) && gs(r, &["origin", "kind"]) == "peer" && !lateral {
            set(estado, "turnoEncerrado", V::Bool(false));
            let corpo = HANDBACK.replace(&gs(r, &["origin", "body"]), "").to_string();
            let nome = if gt(r, &["origin", "name"]) { gs(r, &["origin", "name"]) } else { "em segundo plano".into() };
            adiciona_evento(l, estado, json!({ "tipo": "retorno", "hora": ts, "texto": format!("O agente {} terminou e devolveu o relatório", nome), "detalhe": corta(&RECUO.replace_all(&corpo, ""), 4000) }));
            return;
        }
        let textos: Vec<String> = match &conteudo { V::String(t) => vec![t.clone()], V::Array(a) => a.iter().filter(|b| gs(b, &["type"]) == "text").map(|b| js_str(&b["text"])).collect(), _ => vec![] };
        let interrompeu = textos.iter().any(|t| INTERROMPIDO.is_match(t));
        if lateral && interrompeu { set(estado, "interrompidoEm", ts.clone()); return; }
        if !lateral && interrompeu {
            set(estado, "turnoEncerrado", V::Bool(true));
            set(estado, "fimTurno", ts.clone());
            adiciona_evento(l, estado, json!({ "tipo": "interrompido", "hora": ts, "texto": "Você interrompeu a resposta" }));
            return;
        }
        let meta = gt(r, &["isMeta"]) || gt(r, &["isCompactSummary"]);
        let uuid = if lateral { V::Null } else { r.get("uuid").cloned().unwrap_or(V::Null) };
        if let V::String(t) = &conteudo {
            let texto = limpa_texto_usuario(t);
            if !texto.is_empty() && !meta {
                if !lateral { set(estado, "turnoEncerrado", V::Bool(false)); }
                soma(obj_em_v(estado, "contagem"), "pedidos", 1.0);
                let mut ev = json!({ "tipo": "pedido", "hora": ts, "texto": corta(&texto, LIMITE_CONVERSA) });
                if !uuid.is_null() { set(&mut ev, "uuid", uuid.clone()); }
                adiciona_evento(l, estado, ev);
            }
            return;
        }
        for b in conteudo.as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
            let tb = gs(&b, &["type"]);
            if tb == "text" && !meta {
                let texto = limpa_texto_usuario(&gs(&b, &["text"]));
                if !texto.is_empty() {
                    if !lateral { set(estado, "turnoEncerrado", V::Bool(false)); }
                    soma(obj_em_v(estado, "contagem"), "pedidos", 1.0);
                    let coladas = guarda_imagens(l, &conteudo, origem, "mensagem");
                    let mut ev = json!({ "tipo": "pedido", "hora": ts, "texto": corta(&texto, LIMITE_CONVERSA) });
                    if !uuid.is_null() { set(&mut ev, "uuid", uuid.clone()); }
                    if !coladas.is_empty() { set(&mut ev, "imagens", V::Array(coladas)); }
                    adiciona_evento(l, estado, ev);
                }
            }
            if tb == "tool_result" {
                registra_pulso(l, estado, &ts, "in");
                let tid = gs(&b, &["tool_use_id"]);
                if gs(estado, &["pergunta", "id"]) == tid && tru(&estado["pergunta"]) { set(estado, "pergunta", V::Null); }
                acerta_id_tarefa(estado, &b);
                let erro = gt(&b, &["is_error"]);
                if erro && gs(estado, &["planoAntes", "id"]) == tid && tru(&estado["planoAntes"]) {
                    let pa = estado["planoAntes"].clone();
                    set(estado, "plano", pa["plano"].clone());
                    set(estado, "tarefas", pa["tarefas"].clone());
                    set(estado, "planoHora", pa.get("hora").cloned().unwrap_or(V::Null));
                    set(estado, "ultimaTarefa", pa.get("ultimaTarefa").cloned().unwrap_or(V::Null));
                    set(estado, "planoAntes", V::Null);
                }
                let ids_imagens = guarda_imagens(l, &b["content"], origem, &tid);
                let texto = texto_de_conteudo(&b["content"]);
                if !lateral {
                    if texto.contains("ACOMPANHAR:") { if let Ok(Some(c)) = ACOMPANHAR.captures(&texto) {
                        let arq = c.get(1).unwrap().as_str().to_string();
                        let ac = obj_em(estado, "acompanhados");
                        ac.insert(arq, ts.clone());
                        if ac.len() > 5 { let primeiro = ac.keys().next().cloned().unwrap(); ac.shift_remove(&primeiro); }
                    } }
                }
                let mut bloqueio = false;
                if let Some(alvo) = evento_por_id(estado, &tid) {
                    if !ids_imagens.is_empty() { set(alvo, "imagens", V::Array(ids_imagens.clone())); }
                    set(alvo, "fim", ts.clone());
                    set(alvo, "erro", V::Bool(erro));
                    if erro && BLOQUEADO.is_match(&texto) { set(alvo, "bloqueado", V::String(corta(&texto, 400))); bloqueio = true; }
                    else if gs(alvo, &["tipo"]) == "comando" && tru(&alvo["codigo"]) { set(alvo.get_mut("codigo").unwrap(), "saida", trecho_codigo(&texto, 40)); }
                    else if erro { set(alvo, "saida", V::String(corta(&texto, 400))); }
                    else if gs(alvo, &["tipo"]) == "agente" { set(alvo, "saida", V::String(corta(&texto, 1200))); }
                }
                if bloqueio { soma(obj_em_v(estado, "contagem"), "bloqueios", 1.0); }
                let tur: &V = r.get("toolUseResult").unwrap_or(&NULO);
                if let Some(agente) = estado["agentes"].get_mut(&tid) {
                    if tru(&tur) && gs(&tur, &["status"]) != "async_launched" {
                        set(agente, "status", json!(if erro { "erro" } else { "concluido" }));
                        set(agente, "fim", ts.clone());
                    }
                    if tru(&tur) && gt(&tur, &["resolvedModel"]) { set(agente, "modelo", tur["resolvedModel"].clone()); }
                }
            }
        }
        return;
    }
    if tipo_r == "assistant" {
        if !lateral { set(estado, "esperaModelo", V::Null); }
        let modelo = gs(&msg, &["model"]);
        let modelo_valido = !modelo.is_empty() && modelo != "<synthetic>" && !lateral;
        if modelo_valido {
            let anterior = gs(estado, &["modelo"]);
            if !anterior.is_empty() && anterior != modelo {
                arr_em(estado, "trocas").push(json!({ "hora": ts, "de": anterior, "para": modelo }));
                adiciona_evento(l, estado, json!({ "tipo": "troca", "hora": ts, "de": anterior, "para": modelo, "texto": format!("Modelo trocado de {} para {}", anterior, modelo) }));
            }
            set(estado, "modelo", V::String(modelo.clone()));
            let modelos = obj_em(estado, "modelos");
            let uso = modelos.entry(modelo.clone()).or_insert_with(|| json!({ "respostas": 0, "primeiro": ts, "ultimo": ts }));
            soma(uso, "respostas", 1.0);
            set(uso, "ultimo", ts.clone());
        }
        if gt(r, &["effort"]) { set(estado, "esforco", r["effort"].clone()); }
        let u: &V = msg.get("usage").unwrap_or(&NULO);
        if tru(&u) {
            let total = n(&u["input_tokens"]) + n(&u["cache_read_input_tokens"]) + n(&u["cache_creation_input_tokens"]);
            if total > 0.0 { set(estado, "ultimoContexto", num(total)); }
        }
        if !lateral && gt(&msg, &["stop_reason"]) {
            let sr = gs(&msg, &["stop_reason"]);
            let fim = sr == "end_turn" || sr == "stop_sequence";
            set(estado, "turnoEncerrado", V::Bool(fim));
            if fim { set(estado, "fimTurno", ts.clone()); }
        }
        if modelo != "<synthetic>" { soma_tokens(estado, &msg["model"], &u); }
        soma_custo(estado, r, &msg);
        if modelo_valido && tru(&u) {
            let tamanho = n(&u["input_tokens"]) + n(&u["cache_read_input_tokens"]) + n(&u["cache_creation_input_tokens"]);
            if tamanho > 0.0 {
                set(estado, "contexto", num(tamanho));
                let serie = arr_em(estado, "serieContexto");
                if serie.last().map(|p| n(&p["v"]) != tamanho).unwrap_or(true) { serie.push(json!({ "t": ts, "v": num(tamanho) })); }
                if serie.len() > 600 { let ult = serie.len() - 1; let nova: Vec<V> = serie.iter().enumerate().filter(|(i, _)| i % 2 == 0 || *i == ult).map(|(_, p)| p.clone()).collect(); *serie = nova; }
            }
            if n(g(&u, &["cache_creation", "ephemeral_1h_input_tokens"])) > 0.0 { set(estado, "ttlCacheMin", V::from(60)); }
        }
        let mut falou = false;
        for b in conteudo.as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
            let tb = gs(&b, &["type"]);
            if tb == "text" && !gs(&b, &["text"]).trim().is_empty() {
                falou = true;
                let cwd = gs(estado, &["cwd"]);
                let citados = arquivos_citados(l, &gs(&b, &["text"]), &cwd);
                let mut ev = json!({ "tipo": "fala", "hora": ts, "modelo": if modelo == "<synthetic>" { V::String("aviso do Claude Code".into()) } else { msg.get("model").cloned().unwrap_or(V::Null) }, "texto": corta(&gs(&b, &["text"]), LIMITE_CONVERSA) });
                if !citados.is_empty() { set(&mut ev, "arquivos", V::Array(citados)); }
                adiciona_evento(l, estado, ev);
            } else if tb == "thinking" && n(&r["thinkingDurationMs"]) > 1500.0 && !falou {
                adiciona_evento(l, estado, json!({ "tipo": "pensou", "hora": ts, "texto": format!("por {} s", (n(&r["thinkingDurationMs"]) / 1000.0).round() as i64), "conteudo": corta(&gs(&b, &["thinking"]), 1500) }));
            } else if tb == "tool_use" {
                let nome = gs(&b, &["name"]);
                let bid = gs(&b, &["id"]);
                let ent: &V = b.get("input").filter(|x| tru(x)).unwrap_or(&OBJ_VAZIO);
                if nome.ends_with("mark_chapter") && !lateral {
                    adiciona_evento(l, estado, json!({ "id": bid, "tipo": "capitulo", "hora": ts, "texto": corta(&gs(&ent, &["title"]), 120), "detalhe": corta(&gs(&ent, &["summary"]), 300), "fim": ts }));
                    continue;
                }
                if nome.ends_with("wrap_up") && !lateral {
                    let mut acoes = ent.get("actions").cloned().unwrap_or(V::Null);
                    if let V::String(t) = &acoes { acoes = parse(t).unwrap_or(json!([])); }
                    let botoes: Vec<V> = acoes.as_array().map(|a| a.iter().filter(|x| tru(x) && !tru(&x["action"]) && (tru(&x["label"]) || tru(&x["message"]))).take(3)
                        .map(|x| { let rot = if tru(&x["label"]) { gs(x, &["label"]) } else { gs(x, &["message"]) }; let m = if tru(&x["message"]) { gs(x, &["message"]) } else { gs(x, &["label"]) }; json!({ "rotulo": corta(&rot, 40), "mensagem": corta(&m, 600) }) }).collect()).unwrap_or_default();
                    adiciona_evento(l, estado, json!({ "id": format!("p:{}", bid), "tipo": "proximo", "hora": ts, "texto": corta(&gs(&ent, &["recap"]), 600), "pergunta": corta(&gs(&ent, &["ask"]), 200), "botoes": botoes, "fim": ts }));
                }
                let plano_antes = json!({ "id": bid, "plano": estado["plano"].clone(), "tarefas": estado["tarefas"].clone(), "hora": estado.get("planoHora").cloned().unwrap_or(V::Null), "ultimaTarefa": estado.get("ultimaTarefa").cloned().unwrap_or(V::Null) });
                if atualiza_plano(estado, &nome, &ent) {
                    registra_pulso(l, estado, &ts, "out");
                    if nome == "TaskCreate" {
                        let ult = num_str(n(&estado["ultimaTarefa"]));
                        obj_em(estado, "tarefasCriadas").insert(bid.clone(), V::String(ult.clone()));
                        if let Some(t) = estado["tarefas"].get_mut(&ult) { set(t, "criada", ts.clone()); }
                    }
                    set(estado, "planoAntes", plano_antes);
                    if !lateral { set(estado, "planoHora", ts.clone()); }
                    continue;
                }
                let resumo = resumo_ferramenta(&nome, &ent);
                let rt = gs(&resumo, &["tipo"]);
                let cont = obj_em_v(estado, "contagem");
                if rt == "leitura" || rt == "busca" { soma(cont, "leituras", 1.0); }
                if rt == "edicao" { soma(cont, "edicoes", 1.0); }
                if rt == "comando" { soma(cont, "comandos", 1.0); }
                let texto_resumo = s(&resumo["texto"]);
                let cwd = gs(estado, &["cwd"]);
                let abrir = if nome == "Write" { registra_arquivo(l, &texto_resumo, &cwd) } else { None };
                let mut ev = json!({ "id": bid, "tipo": rt, "ferramenta": nome, "hora": ts, "texto": corta(&texto_resumo, 400), "detalhe": corta(&s(&resumo["detalhe"]), 2000) });
                if let Some(c) = resumo.get("codigo") { set(&mut ev, "codigo", c.clone()); }
                if let Some(a) = abrir { set(&mut ev, "abrir", V::String(a)); }
                adiciona_evento(l, estado, ev);
                if nome == "AskUserQuestion" && !lateral {
                    set(estado, "pergunta", json!({ "id": bid, "hora": ts, "texto": corta(&texto_resumo, 300) }));
                }
                if nome == "Agent" || nome == "Task" {
                    let tarefa_pai = estado["plano"].as_array().and_then(|p| p.iter().position(|i| gs(i, &["status"]) == "in_progress")).map(|x| x as i64).unwrap_or(-1);
                    let tarefa_pai_id = estado["tarefas"].as_object().and_then(|t| t.iter().find(|(_, t)| gs(t, &["status"]) == "in_progress").map(|(k, _)| V::String(k.clone()))).unwrap_or(V::Null);
                    let tipo_ag = if gt(&ent, &["subagent_type"]) { gs(&ent, &["subagent_type"]) } else { "general-purpose".into() };
                    obj_em(estado, "agentes").insert(bid.clone(), json!({
                        "id": bid, "tipoAgente": tipo_ag, "descricao": gs(&ent, &["description"]), "briefing": corta(&gs(&ent, &["prompt"]), 3000),
                        "status": "rodando", "inicio": ts, "modelo": "", "tarefaPai": tarefa_pai, "tarefaPaiId": tarefa_pai_id,
                    }));
                }
            }
        }
    }
}
fn obj_em_v<'a>(v: &'a mut V, k: &str) -> &'a mut V { obj_em(v, k); v.get_mut(k).unwrap() }

// Lê só o que foi acrescentado ao arquivo desde a última leitura (None = arquivo sumiu)
fn atualiza(l: &mut Leitura, arquivo: &str) -> bool {
    let Ok(meta) = std::fs::metadata(arquivo) else { return false };
    let tamanho = meta.len();
    l.relogio += 1;
    let relogio = l.relogio;
    let mut item = match l.cache.remove(arquivo) {
        Some(i) if tamanho >= i.offset => i,
        // Encolheu (reescrito): recomeça do zero
        Some(_) => Item { offset: 0, sobra: vec![], sobra_bytes: 0, inicio_sobra: 0, estado: estado_vazio(), mtime: 0.0, uso: relogio, imagens: vec![], arquivos: vec![], gravado_em: 0.0, offset_gravado: 0 },
        // Fora da memória: tenta o cache em disco (e devolve aos registros o que ele tinha)
        None => match le_cache(arquivo, tamanho, relogio) {
            Some(i) => { for (k, v) in &i.imagens { l.imagens.insert(k.clone(), v.clone()); } for (k, v) in &i.arquivos { l.arquivos_abriveis.insert(k.clone(), v.clone()); } i }
            None => Item { offset: 0, sobra: vec![], sobra_bytes: 0, inicio_sobra: 0, estado: estado_vazio(), mtime: 0.0, uso: relogio, imagens: vec![], arquivos: vec![], gravado_em: 0.0, offset_gravado: 0 },
        },
    };
    item.uso = relogio;
    if tamanho > item.offset {
        if let Ok(mut f) = std::fs::File::open(arquivo) {
            let mut buffer = vec![0u8; BLOCO.min((tamanho - item.offset) as usize).max(1)];
            const IGNORADO: &[u8] = b"{\"type\":\"api-request";
            while item.offset < tamanho {
                let inicio_bloco = item.offset;
                let quer = BLOCO.min((tamanho - item.offset) as usize);
                if buffer.len() < quer { buffer.resize(quer, 0); }
                if f.seek(SeekFrom::Start(item.offset)).is_err() { break; }
                let lidos = match f.read(&mut buffer[..quer]) { Ok(0) | Err(_) => break, Ok(x) => x };
                item.offset += lidos as u64;
                let bloco = &buffer[..lidos];
                let Some(indice_quebra) = bloco.iter().rposition(|&b| b == b'\n') else {
                    // Bloco sem fim de linha: pedaço de uma linha gigante
                    if item.sobra_bytes == 0 { item.inicio_sobra = inicio_bloco; }
                    item.sobra_bytes += lidos;
                    if item.sobra_bytes < LIMITE_LINHA { item.sobra.extend_from_slice(bloco); }
                    continue;
                };
                let (dados, base): (Vec<u8>, u64) = if item.sobra_bytes >= LIMITE_LINHA {
                    let fim_gigante = bloco.iter().position(|&b| b == b'\n').unwrap();
                    (bloco[fim_gigante + 1..indice_quebra].to_vec(), inicio_bloco + fim_gigante as u64 + 1)
                } else {
                    let mut d = std::mem::take(&mut item.sobra);
                    d.extend_from_slice(&bloco[..indice_quebra]);
                    (d, if item.sobra_bytes > 0 { item.inicio_sobra } else { inicio_bloco })
                };
                item.sobra = bloco[indice_quebra + 1..].to_vec();
                item.sobra_bytes = lidos - indice_quebra - 1;
                item.inicio_sobra = inicio_bloco + indice_quebra as u64 + 1;
                let mut pos = 0usize;
                while pos < dados.len() {
                    let quebra = dados[pos..].iter().position(|&b| b == b'\n').map(|q| q + pos);
                    let fim = quebra.unwrap_or(dados.len());
                    let tam = fim - pos;
                    if tam > 0 && tam <= LIMITE_LINHA && !dados[pos..fim].starts_with(IGNORADO) {
                        if let Ok(registro) = serde_json::from_slice::<V>(&dados[pos..fim]) {
                            let origem = Origem { arquivo: arquivo.to_string(), offset: base + pos as u64, tamanho: tam };
                            processa_registro(l, &mut item.estado, &registro, Some(&origem));
                        }
                    }
                    match quebra { Some(q) => pos = q + 1, None => break }
                }
            }
        }
    }
    item.mtime = mtime_ms(&meta);
    if l.cache.len() >= MAX_CACHE {
        // Esquece o menos usado
        if let Some(velho) = l.cache.iter().min_by_key(|(_, i)| i.uso).map(|(k, _)| k.clone()) { l.cache.remove(&velho); }
    }
    // Guarda no cache em disco o que esta leitura registrou; grava quando leu bastante coisa nova (ou de tempos em tempos)
    item.imagens.append(&mut l.novas_imagens);
    item.arquivos.append(&mut l.novos_arquivos);
    if item.imagens.len() > 4000 { let tirar = item.imagens.len() - 4000; item.imagens.drain(0..tirar); }
    if item.arquivos.len() > 4000 { let tirar = item.arquivos.len() - 4000; item.arquivos.drain(0..tirar); }
    let novos = item.offset.saturating_sub(item.offset_gravado);
    if novos > 4 * 1024 * 1024 || (novos > 0 && agora_ms() - item.gravado_em > 60000.0) {
        grava_cache(arquivo, &item);
        item.gravado_em = agora_ms();
        item.offset_gravado = item.offset;
    }
    l.cache.insert(arquivo.to_string(), item);
    true
}
// Lê só o que foi acrescentado e devolve uma cópia do estado (None = arquivo sumiu)
pub fn le_incremental(l: &mut Leitura, arquivo: &str) -> Option<V> { com_estado(l, arquivo, |e| e.clone()) }
// Mesma leitura, mas só olha o estado no cache (sem copiar: transcripts grandes têm estados de vários MB)
pub fn com_estado<T>(l: &mut Leitura, arquivo: &str, f: impl FnOnce(&V) -> T) -> Option<T> {
    if !atualiza(l, arquivo) { return None; }
    l.cache.get(arquivo).map(|i| f(&i.estado))
}

// Atualiza o estado guardado no cache (o JS mexia no mesmo objeto por referência: agentes vindos dos subagentes)
pub fn grava_estado(l: &mut Leitura, arquivo: &str, estado: V) { if let Some(i) = l.cache.get_mut(arquivo) { i.estado = estado; } }

pub fn acao_atual_do_estado(estado: &V) -> V {
    let ev = estado["eventos"].as_array().cloned().unwrap_or_default();
    if let Some(aberta) = ev.iter().rev().find(|x| gt(x, &["id"]) && !gt(x, &["fim"])) {
        let tipo = gs(aberta, &["tipo"]);
        let texto = if tipo == "edicao" || tipo == "leitura" { basename(&js_str(&aberta["texto"])) } else { s(&aberta["texto"]) };
        return json!({ "tipo": tipo, "texto": corta(&texto, 60) });
    }
    ev.last().map(|u| json!({ "tipo": u["tipo"], "texto": "" })).unwrap_or(V::Null)
}

// Subagentes da sessão: pasta <sessao>/subagents com .jsonl + .meta.json
pub fn le_subagentes(l: &mut Leitura, pasta_sessao: &str, estado_pai: &mut V) {
    let pasta = join(pasta_sessao, "subagents");
    let Ok(lista) = std::fs::read_dir(&pasta) else { return };
    let agora = agora_ms();
    let mut nomes: Vec<String> = lista.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
    nomes.sort();
    for nome in nomes {
        if !nome.ends_with(".meta.json") { continue; }
        let Some(meta) = std::fs::read_to_string(join(&pasta, &nome)).ok().and_then(|t| parse(&t)) else { continue };
        let arquivo = join(&pasta, &nome.replace(".meta.json", ".jsonl"));
        if !std::path::Path::new(&arquivo).exists() { continue; }
        let Some(sub) = com_estado(l, &arquivo, |e| {
            let ev: Vec<V> = e["eventos"].as_array().map(|a| { let f: Vec<&V> = a.iter().filter(|x| !["pedido", "pensou"].contains(&gs(x, &["tipo"]).as_str())).collect(); f[f.len().saturating_sub(8)..].iter().map(|x| json!({ "tipo": x["tipo"], "texto": x.get("texto").cloned().unwrap_or(V::Null) })).collect() }).unwrap_or_default();
            json!({ "inicio": e["inicio"], "ultimo": e["ultimo"], "modelo": e["modelo"], "tokens": e["tokens"], "ultimoContexto": e.get("ultimoContexto").cloned().unwrap_or(V::Null), "ultimas": ev,
                "contagem": e["contagem"], "plano": e["plano"], "pulsos": e.get("pulsos").cloned().unwrap_or(json!([])), "acaoAtual": acao_atual_do_estado(e), "interrompidoEm": e.get("interrompidoEm").cloned().unwrap_or(V::Null) })
        }) else { continue };
        let mtime = std::fs::metadata(&arquivo).map(|m| mtime_ms(&m)).unwrap_or(0.0);
        let chave = if gt(&meta, &["toolUseId"]) { gs(&meta, &["toolUseId"]) } else { nome.clone() };
        let id_agente = nome.trim_start_matches("agent-").trim_end_matches(".meta.json").to_string();
        // Só o aviso de término deste agente e a hora dele (no JS: o estado inteiro da conversa e do agente pai)
        let aviso_de = |e: &V| json!({ "horaNotificacao": { &id_agente: e["horaNotificacao"].get(&id_agente).cloned().unwrap_or(V::Null) }, "tarefasNotificadas": { &id_agente: e["tarefasNotificadas"].get(&id_agente).cloned().unwrap_or(V::Null) } });
        let mut fontes = vec![aviso_de(estado_pai)];
        if gt(&meta, &["parentAgentId"]) {
            let arq_pai = join(&pasta, &format!("agent-{}.jsonl", gs(&meta, &["parentAgentId"])));
            if std::path::Path::new(&arq_pai).exists() { if let Some(p) = com_estado(l, &arq_pai, |e| aviso_de(e)) { fontes.push(p); } }
        }
        let hora_de = |e: &V| gs(e, &["horaNotificacao", &id_agente]);
        fontes.sort_by(|a, b| data_ms(&hora_de(b)).partial_cmp(&data_ms(&hora_de(a))).unwrap_or(std::cmp::Ordering::Equal));
        let dono = fontes[0].clone();
        let aviso = gs(&dono, &["tarefasNotificadas", &id_agente]);
        let hora_aviso = hora_de(&dono);
        let agentes = obj_em(estado_pai, "agentes");
        let agente = agentes.entry(chave.clone()).or_insert_with(|| json!({ "id": chave, "tipoAgente": meta.get("agentType").cloned().unwrap_or(V::Null), "descricao": meta.get("description").cloned().unwrap_or(V::Null), "inicio": sub["inicio"], "status": "rodando" }));
        if gt(&meta, &["agentType"]) { set(agente, "tipoAgente", meta["agentType"].clone()); }
        let modelo = [&sub["modelo"], &agente["modelo"], &meta["model"]].into_iter().find(|v| tru(v)).cloned().unwrap_or(V::String(String::new()));
        set(agente, "modelo", modelo);
        set(agente, "tokens", sub["tokens"].clone());
        set(agente, "contexto", if tru(&sub["ultimoContexto"]) { sub["ultimoContexto"].clone() } else { V::from(0) });
        set(agente, "ultimasAcoes", sub["ultimas"].clone());
        set(agente, "contagem", sub["contagem"].clone());
        set(agente, "plano", sub["plano"].clone());
        set(agente, "pulsos", sub.get("pulsos").cloned().unwrap_or(json!([])));
        set(agente, "acaoAtual", sub["acaoAtual"].clone());
        let parado = agora - mtime > 10.0 * 60.0 * 1000.0;
        let interrompido_em = gs(&sub, &["interrompidoEm"]);
        let parado_pelo_usuario = (meta["stoppedByUser"] == V::Bool(true) || !interrompido_em.is_empty()) && (interrompido_em.is_empty() || data_ms_v(&sub["ultimo"]) <= data_ms(&interrompido_em));
        static PAROU: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)stopped|failed|killed|error").unwrap());
        static TERMINOU: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)completed|finished|done|success").unwrap());
        if (!aviso.is_empty() && PAROU.is_match(&aviso)) || parado_pelo_usuario { set(agente, "status", json!("interrompido")); }
        else if !aviso.is_empty() && TERMINOU.is_match(&aviso) { set(agente, "status", json!("concluido")); }
        else if meta["finished"] == V::Bool(true) || (gs(agente, &["status"]) == "rodando" && parado) {
            let st = if gs(agente, &["status"]) == "erro" { "erro" } else { "concluido" };
            set(agente, "status", json!(st));
        }
        let recente = agora - mtime < SEGUNDOS_ATIVA * 1000.0;
        let retomado = gt(&sub, &["ultimo"]) && recente && !hora_aviso.is_empty() && data_ms_v(&sub["ultimo"]) > data_ms(&hora_aviso);
        if retomado { set(agente, "status", json!("rodando")); set(agente, "fim", V::Null); }
        if gs(agente, &["status"]) != "rodando" && gt(&sub, &["ultimo"]) { set(agente, "fim", sub["ultimo"].clone()); }
        if !gt(agente, &["inicio"]) { set(agente, "inicio", sub["inicio"].clone()); }
        if gs(agente, &["status"]) == "rodando" && !parado { set(agente, "ativoHa", num(((agora - mtime) / 1000.0).round())); }
        set(agente, "arquivoVisto", V::Bool(true));
    }
    for (_, agente) in obj_em(estado_pai, "agentes").iter_mut() {
        if gs(agente, &["status"]) == "rodando" && !gt(agente, &["arquivoVisto"]) && agora - data_ms_v(&agente["inicio"]) > 30.0 * 60.0 * 1000.0 {
            set(agente, "status", json!("concluido"));
        }
    }
}

// Trabalhando, esperando você, ou parada (orfa = estava rodando no painel quando ele fechou)
pub fn situacao_sessao(estado: &V, mtime: f64, orfa_antes_do_inicio: bool) -> V {
    if orfa_antes_do_inicio { return json!({ "ativa": false, "esperando": false, "agentesRodando": 0, "agentesTipos": [] }); }
    let agora = agora_ms();
    let vivos: Vec<&V> = estado["agentes"].as_object().map(|a| a.values().filter(|a| gs(a, &["status"]) == "rodando" && (a.get("ativoHa").map(|x| !x.is_null()).unwrap_or(false) || agora - data_ms_v(&a["inicio"]) < 30.0 * 60.0 * 1000.0)).collect()).unwrap_or_default();
    let tipos: Vec<V> = vivos.iter().take(4).map(|a| json!({ "tipo": if gt(a, &["tipoAgente"]) { gs(a, &["tipoAgente"]) } else { "agente".into() }, "modelo": gs(a, &["modelo"]) })).collect();
    let ultimo = estado["eventos"].as_array().and_then(|e| e.last());
    let ferramenta_aberta = ultimo.map(|u| gt(u, &["id"]) && !gt(u, &["fim"]) && gs(u, &["tipo"]) != "agente" && agora - data_ms_v(&u["hora"]) < 15.0 * 60.0 * 1000.0).unwrap_or(false);
    let pensando = gt(estado, &["esperaModelo"]) && agora - mtime < 15.0 * 60.0 * 1000.0 && agora - data_ms_v(&estado["esperaModelo"]) < 15.0 * 60.0 * 1000.0;
    let recente = agora - mtime < SEGUNDOS_ATIVA * 1000.0 || ferramenta_aberta || pensando;
    let pergunta = tru(&estado["pergunta"]);
    let encerrado = tru(&estado["turnoEncerrado"]);
    let ativa = (!encerrado && !pergunta && recente) || (!vivos.is_empty() && !pergunta);
    json!({ "ativa": ativa, "esperando": !ativa && (encerrado || pergunta), "agentesRodando": vivos.len(), "agentesTipos": tipos })
}

// Arquivos de andamento (ACOMPANHAR) ainda sendo escritos: mexido nos últimos 2 min, pedido nas últimas 24 h
pub fn arquivos_acompanhados(estado: &V) -> V {
    let agora = agora_ms();
    let mut lista = vec![];
    if let Some(a) = estado["acompanhados"].as_object() {
        for (arquivo, hora) in a {
            if agora - data_ms_v(hora) > 24.0 * 3600.0 * 1000.0 { continue; }
            if let Ok(m) = std::fs::metadata(arquivo) { if agora - mtime_ms(&m) < 120.0 * 1000.0 { lista.push(json!({ "arquivo": arquivo, "nome": basename(arquivo) })); } }
        }
    }
    V::Array(lista)
}

#[cfg(test)]
mod medida {
    // cargo test --profile teste -p servidor medida -- --ignored --nocapture  (RC_ARQ = um .jsonl grande)
    #[test]
    #[ignore]
    fn medida() {
        let arq = std::env::var("RC_ARQ").unwrap();
        let b = std::fs::read(&arq).unwrap();
        let t0 = std::time::Instant::now();
        let mut n = 0;
        for l in b.split(|&x| x == b'\n') { if l.is_empty() { continue; } if serde_json::from_slice::<serde_json::Value>(l).is_ok() { n += 1; } }
        println!("parse: {} linhas em {:.2}s ({} MB)", n, t0.elapsed().as_secs_f64(), b.len() / 1048576);
        let t1 = std::time::Instant::now();
        let mut l = super::Leitura::nova();
        super::le_incremental(&mut l, &arq);
        println!("le_incremental: {:.2}s", t1.elapsed().as_secs_f64());
    }
}
