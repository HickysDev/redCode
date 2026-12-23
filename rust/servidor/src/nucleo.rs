// Núcleo do servidor (server.js): dados.json, lista de conversas, detalhe, visão Tasks, vigia de arquivos e o que
// cada comando mudou. Um Mutex só (como o Node, que tinha uma thread): quem pega não chama o chat segurando ele.
use crate::js::*;
use crate::transcript::{self as tr, Leitura};
use indexmap::IndexMap;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use regex::Regex;
use serde_json::{json, Value as V};
use std::collections::{HashMap, HashSet};

pub const DIAS_LISTADOS: f64 = 7.0;
const HORAS_TASKS: f64 = 24.0;
const SEGUNDOS_PULSOS: f64 = 30.0;
const LIMITE_PULSOS_NO: usize = 60;
const CACHE_SESSOES_TASKS_MS: f64 = 4500.0;
const LIMITE_VERSAO: u64 = 1024 * 1024;
// Teto de bytes do histórico de versões (o JS podia chegar a ~2,4 GB em memória)
const LIMITE_BYTES_HISTORICO: usize = 64 * 1024 * 1024;
const LIMITE_BYTES_RETRATOS: usize = 32 * 1024 * 1024;

pub struct Versao { pub t: f64, pub conteudo: String }
pub struct RegHistorico { pub abs: String, pub versoes: Vec<Versao> }
struct Vigia { _w: notify::RecommendedWatcher, uso: f64 }

pub struct Nucleo {
    pub l: Leitura,
    cache_leves: HashMap<String, (f64, u64, V)>,
    pub historico: IndexMap<String, RegHistorico>,
    bytes_historico: usize,
    vigias: HashMap<String, Vigia>,
    pub retratos: IndexMap<String, String>,
    bytes_retratos: usize,
    devolvidos: HashMap<String, HashMap<String, f64>>,
    pub arquivos_por_comando: HashMap<String, HashSet<String>>,
    raizes_git_cache: HashMap<String, Option<String>>,
    pub repos_vistos: HashSet<String>,
    sessoes_tasks: (f64, Vec<V>, HashSet<String>),
    corpo_tasks: (String, V),
    outras_ativas: (f64, Vec<V>),
    ultimo_espelho: HashMap<String, f64>,
    orfas: HashSet<String>,
    vivas_gravadas: String,
    pub inicio_painel: f64,
    icones: (f64, Option<String>, HashMap<String, (String, V)>),
    pub trocando_conta: HashSet<String>,
}

pub static NUCLEO: Lazy<Mutex<Nucleo>> = Lazy::new(|| {
    let orfas: HashSet<String> = std::fs::read_to_string(arquivo_vivas()).ok().and_then(|t| parse(&t)).and_then(|v| v.as_array().map(|a| a.iter().map(s).collect())).unwrap_or_default();
    Mutex::new(Nucleo {
        l: Leitura::nova(), cache_leves: HashMap::new(), historico: IndexMap::new(), bytes_historico: 0, vigias: HashMap::new(),
        retratos: IndexMap::new(), bytes_retratos: 0, devolvidos: HashMap::new(), arquivos_por_comando: HashMap::new(),
        raizes_git_cache: HashMap::new(), repos_vistos: HashSet::new(), sessoes_tasks: (0.0, vec![], HashSet::new()),
        corpo_tasks: (String::new(), V::Null), outras_ativas: (0.0, vec![]), ultimo_espelho: HashMap::new(), orfas,
        vivas_gravadas: "[]".into(), inicio_painel: agora_ms(), icones: (0.0, None, HashMap::new()), trocando_conta: HashSet::new(),
    })
});

pub fn raiz_projetos() -> String { join(&crate::perfis::pasta_claude(), "projects") }
fn pasta_chat() -> String { tr::pasta_do_projeto(&crate::config::chat_dir()).to_lowercase() }
fn resolve_min(p: &str) -> String { resolve(".", p).to_lowercase() }
pub fn perfis_bastidor() -> String { format!("{}\\", crate::perfis::pasta_perfis().to_lowercase()) }
pub static ARQ_BASTIDOR: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)[\\/](AppData[\\/]Local[\\/]Temp|scratchpad|\.claude|node_modules|\.git)([\\/]|$)").unwrap());
pub static EXT_TEXTO: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)\.(php|html?|tpl|inc|js|mjs|cjs|ts|css|scss|less|sql|json|md|txt|xml|ini|ps1|py|bat|cmd)$").unwrap());

// ---------- dados.json ----------
pub fn arquivo_dados() -> String { join(&crate::config::pasta_dados(), "dados.json") }
fn arquivo_vivas() -> String { join(&crate::config::pasta_dados(), "vivas.json") }
fn dados_vazio() -> V { json!({ "favoritos": [], "vinculos": {}, "vinculosClear": {}, "nomes": {}, "arquivadas": [], "grupos": [], "pastasExtras": [], "navegador": "padrao" }) }
static DADOS_CORROMPIDO: Lazy<Mutex<Option<String>>> = Lazy::new(|| Mutex::new(None));
pub fn le_dados() -> V {
    let mut base = dados_vazio();
    match std::fs::read_to_string(arquivo_dados()) {
        Ok(t) => match parse(t.trim_start_matches('\u{feff}')) {
            Some(V::Object(o)) => { for (k, v) in o { set(&mut base, &k, v); } }
            _ => {
                // JSON quebrado: guarda uma cópia antes de qualquer gravação (o JS sobrescrevia e perdia tudo)
                let mut c = DADOS_CORROMPIDO.lock();
                if c.is_none() {
                    let copia = format!("{}.corrompido-{}", arquivo_dados(), agora_ms() as u64);
                    let _ = std::fs::copy(arquivo_dados(), &copia);
                    *c = Some(copia);
                }
            }
        },
        Err(_) => {}
    }
    base
}
pub fn grava_dados(dados: &V) {
    let destino = arquivo_dados();
    let tmp = format!("{}.{}.tmp", destino, std::process::id());
    if std::fs::write(&tmp, serde_json::to_string_pretty(dados).unwrap()).is_ok() {
        if std::fs::rename(&tmp, &destino).is_err() { let _ = std::fs::write(&destino, serde_json::to_string_pretty(dados).unwrap()); let _ = std::fs::remove_file(&tmp); }
    }
}
pub fn aviso_dados_corrompidos() -> Option<String> { DADOS_CORROMPIDO.lock().clone() }

// Conversas que o painel estava tocando quando foi fechado: o processo morreu junto, ficam livres na hora
fn registra_vivas(n: &mut Nucleo) {
    let mut ids: Vec<String> = crate::chat::estado().iter().filter(|c| gt(c, &["vivo"]) && gt(c, &["sessionId"]) && ["rodando", "parando"].contains(&gs(c, &["status"]).as_str())).map(|c| gs(c, &["sessionId"])).collect();
    ids.sort();
    let texto = serde_json::to_string(&ids).unwrap();
    if texto == n.vivas_gravadas { return; }
    n.vivas_gravadas = texto.clone();
    let _ = std::fs::write(arquivo_vivas(), texto);
}

// ---------- Conta e Git por conversa ----------
pub fn chave_conversa(projeto: &str, sessao: &str) -> String { format!("{}/{}", projeto, sessao).to_lowercase() }
pub fn entrada_da_conversa(projeto: &str, sessao: &str) -> V { le_dados()["porConversa"].get(chave_conversa(projeto, sessao)).cloned().unwrap_or(V::Null) }
pub fn raizes_extras(dados: &V) -> Vec<(String, String)> {
    let principal = resolve_min(&raiz_projetos());
    let mut vistas: HashSet<String> = [principal].into_iter().collect();
    let mut lista = vec![];
    if let Some(o) = dados["porConversa"].as_object() {
        for e in o.values() {
            let c = gs(e, &["claude"]);
            if c.is_empty() || !crate::perfis::existe_conta(&c) { continue; }
            let r = crate::perfis::raiz_da_conta(&c);
            if !vistas.insert(resolve_min(&r)) { continue; }
            lista.push((r, c));
        }
    }
    lista
}
// Onde está o transcript: primeiro na conta escolhida para a conversa, depois na do perfil e nas outras
pub fn arquivo_da_sessao(projeto: &str, id: &str) -> Option<(String, String)> {
    let dados = le_dados();
    let e = dados["porConversa"].get(chave_conversa(projeto, id)).cloned().unwrap_or(V::Null);
    let mut ordem = vec![];
    let rem = gs(&e, &["remoto"]);
    if !rem.is_empty() && crate::remoto::RE_ID.is_match(&rem) { ordem.push(crate::remoto::dir_espelho(&rem)); }
    let c = gs(&e, &["claude"]);
    if !c.is_empty() && crate::perfis::existe_conta(&c) { ordem.push(crate::perfis::raiz_da_conta(&c)); }
    ordem.push(raiz_projetos());
    ordem.extend(raizes_extras(&dados).into_iter().map(|x| x.0));
    ordem.extend(crate::remoto::lista(&dados).iter().map(|r| crate::remoto::dir_espelho(&s(&r["id"]))));
    let mut vistas = HashSet::new();
    for raiz in ordem {
        if !vistas.insert(resolve_min(&raiz)) { continue; }
        let arquivo = join(&join(&raiz, projeto), &format!("{}.jsonl", id));
        if std::path::Path::new(&arquivo).exists() { return Some((arquivo, raiz)); }
    }
    None
}
pub fn assinatura_de(entrada: &V) -> String { if tru(entrada) { format!("{}|{}", gs(entrada, &["claude"]), gs(entrada, &["git"])) } else { String::new() } }

// Conversa parada há mais de DIAS_LISTADOS: título, pasta e modelo lidos só do começo do arquivo
fn resumo_leve(n: &mut Nucleo, arquivo: &str, meta: &std::fs::Metadata) -> V {
    let mt = mtime_ms(meta);
    if let Some((m, t, r)) = n.cache_leves.get(arquivo) { if *m == mt && *t == meta.len() { return r.clone(); } }
    let mut resumo = json!({ "titulo": "", "primeiro": "", "cwd": "", "modelo": "", "inicio": "" });
    if let Ok(mut f) = std::fs::File::open(arquivo) {
        use std::io::Read;
        let mut buf = vec![0u8; (meta.len() as usize).min(256 * 1024)];
        let lidos = f.read(&mut buf).unwrap_or(0);
        static CMD: Lazy<Regex> = Lazy::new(|| Regex::new(r"^<(command|local-command|system)").unwrap());
        static ESP: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s+").unwrap());
        for linha in String::from_utf8_lossy(&buf[..lidos]).split('\n') {
            if !linha.starts_with('{') { continue; }
            let Some(r) = parse(linha) else { continue };
            if gs(&r, &["type"]) == "ai-title" && gt(&r, &["aiTitle"]) { set(&mut resumo, "titulo", r["aiTitle"].clone()); }
            if gt(&r, &["cwd"]) && !gt(&resumo, &["cwd"]) { set(&mut resumo, "cwd", r["cwd"].clone()); }
            if gt(&r, &["timestamp"]) && !gt(&resumo, &["inicio"]) { set(&mut resumo, "inicio", r["timestamp"].clone()); }
            if gs(&r, &["type"]) == "assistant" && gt(&r, &["message", "model"]) && !gt(&resumo, &["modelo"]) { set(&mut resumo, "modelo", r["message"]["model"].clone()); }
            if gs(&r, &["type"]) == "user" && !gt(&resumo, &["primeiro"]) && gt(&r, &["message"]) && !gt(&r, &["isMeta"]) {
                let c = &r["message"]["content"];
                let texto = match c { V::String(t) => t.clone(), V::Array(a) => a.iter().find(|p| gs(p, &["type"]) == "text").map(|p| gs(p, &["text"])).unwrap_or_default(), _ => String::new() };
                if !texto.is_empty() && !CMD.is_match(&texto) { set(&mut resumo, "primeiro", V::String(ESP.replace_all(&texto, " ").trim().to_string())); }
            }
        }
    }
    n.cache_leves.insert(arquivo.to_string(), (mt, meta.len(), resumo.clone()));
    if n.cache_leves.len() > 5000 { n.cache_leves.clear(); }
    resumo
}

pub fn cwd_da_pasta(estado: &V, projeto: &str) -> V {
    let c = &estado["cwds"][projeto.to_lowercase()];
    if tru(c) { c.clone() } else { estado.get("cwd").cloned().unwrap_or(V::Null) }
}

// Orfã (o painel morreu tocando ela): livre enquanto o transcript não for mexido depois da subida
fn orfa_parada(n: &mut Nucleo, id: &str, mtime: f64) -> bool {
    if !n.orfas.contains(id) { return false; }
    if mtime <= n.inicio_painel { return true; }
    n.orfas.remove(id);
    false
}

pub fn plano_do_pedido(estado: &V) -> (Option<V>, bool, Vec<V>, f64) {
    let ev = estado["eventos"].as_array().cloned().unwrap_or_default();
    let atual = ev.iter().filter(|e| gs(e, &["tipo"]) == "pedido" && !gt(e, &["comentario"]) && gt(e, &["uuid"])).last().cloned();
    let inicio = atual.as_ref().map(|a| data_ms_v(&a["hora"])).unwrap_or(0.0);
    let antigo = gt(estado, &["planoHora"]) && atual.is_some() && data_ms_v(&estado["planoHora"]) < inicio;
    let tarefas: Vec<V> = estado["plano"].as_array().cloned().unwrap_or_default().into_iter().filter(|t| do_pedido(t, inicio)).collect();
    let plano_atual = !antigo && !tarefas.is_empty();
    (atual, plano_atual, tarefas, inicio)
}
fn do_pedido(t: &V, inicio: f64) -> bool { !(gt(t, &["criada"]) && data_ms_v(&t["criada"]) < inicio && gs(t, &["status"]) == "completed") }

// Lista de conversas (/api/sessoes): uma por .jsonl das últimas 7 dias (antigas = item leve para a aba Arquivadas)
pub fn lista_sessoes(n: &mut Nucleo, antigas: bool, sem_vigia: bool) -> Vec<V> {
    let inicio_perf = std::time::Instant::now();
    registra_vivas(n);
    let agora = agora_ms();
    let limite = agora - DIAS_LISTADOS * 24.0 * 3600.0 * 1000.0;
    let dados = le_dados();
    let por_conversa = dados["porConversa"].clone();
    let remotos = crate::remoto::lista(&dados);
    espelha_remotos(n, &remotos, 5000.0);
    let mut raizes: Vec<(String, Option<String>, Option<V>)> = vec![(raiz_projetos(), None, None)];
    raizes.extend(raizes_extras(&dados).into_iter().map(|(r, c)| (r, Some(c), None)));
    raizes.extend(remotos.iter().map(|r| (crate::remoto::dir_espelho(&s(&r["id"])), None, Some(r.clone()))));
    let hoje_meia = meia_noite_local(&dia_local(None));
    let mut sessoes = vec![];
    static MCP: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^/mcp$").unwrap());
    static TEMP: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)[\\/]AppData[\\/]Local[\\/]Temp([\\/]|$)|scratch-workspaces").unwrap());
    for (raiz, conta, remoto) in raizes {
        let Ok(pastas) = std::fs::read_dir(&raiz) else { continue };
        let mut pastas: Vec<_> = pastas.flatten().collect();
        pastas.sort_by_key(|e| e.file_name());
        for p in pastas {
            if !p.file_type().map(|t| t.is_dir()).unwrap_or(false) { continue; }
            let pasta = p.file_name().to_string_lossy().to_string();
            let caminho_pasta = join(&raiz, &pasta);
            let Ok(arquivos) = std::fs::read_dir(&caminho_pasta) else { continue };
            let mut arquivos: Vec<_> = arquivos.flatten().collect();
            arquivos.sort_by_key(|e| e.file_name());
            for a in arquivos {
                let nome = a.file_name().to_string_lossy().to_string();
                if !nome.ends_with(".jsonl") { continue; }
                let id = nome.trim_end_matches(".jsonl").to_string();
                let en = por_conversa.get(chave_conversa(&pasta, &id)).cloned().unwrap_or(V::Null);
                if remoto.is_some() {}
                else if let Some(c) = &conta { if !tru(&en) || gs(&en, &["claude"]) != *c { continue; } }
                else {
                    let c = gs(&en, &["claude"]);
                    if !c.is_empty() && crate::perfis::existe_conta(&c) && resolve_min(&crate::perfis::raiz_da_conta(&c)) != resolve_min(&raiz)
                        && std::path::Path::new(&join(&join(&crate::perfis::raiz_da_conta(&c), &pasta), &nome)).exists() { continue; }
                }
                let arquivo = join(&caminho_pasta, &nome);
                let Ok(meta) = std::fs::metadata(&arquivo) else { continue };
                let mt = mtime_ms(&meta);
                let conta_v = conta.clone().map(V::String).unwrap_or(V::Null);
                if mt < limite {
                    if !antigas || remoto.is_some() { continue; }
                    let leve = resumo_leve(n, &arquivo, &meta);
                    if MCP.is_match(&gs(&leve, &["primeiro"])) { continue; }
                    let onde = if gt(&leve, &["cwd"]) { gs(&leve, &["cwd"]) } else { pasta.clone() };
                    if TEMP.is_match(&onde) { continue; }
                    let titulo = if gt(&leve, &["titulo"]) { gs(&leve, &["titulo"]) } else if gt(&leve, &["primeiro"]) { corta(&gs(&leve, &["primeiro"]), 80) } else { "(sem título)".into() };
                    sessoes.push(json!({
                        "projeto": pasta, "nomeProjeto": tr::nome_projeto(&pasta), "id": id, "chat": pasta.to_lowercase() == pasta_chat(),
                        "titulo": titulo, "modelo": leve["modelo"], "atualizado": crate::editor::num_f_ms(mt),
                        "contexto": 0, "compactacoes": 0, "inicio": leve["inicio"], "cwd": leve["cwd"], "custo": 0, "custoHoje": 0,
                        "ativa": false, "esperando": false, "agentesRodando": 0, "agentesTipos": [], "pergunta": false, "fimTurno": null, "acompanhando": [], "tarefasAndamento": 0, "acaoAtual": null,
                        "porConversa": if tru(&en) { en.clone() } else { V::Null }, "contaOutra": conta_v, "antiga": true,
                    }));
                    continue;
                }
                let t0 = std::time::Instant::now();
                let Some(mut estado) = tr::le_incremental(&mut n.l, &arquivo) else { continue };
                PERF.lock().0 += t0.elapsed().as_secs_f64();
                let t1 = std::time::Instant::now();
                if agora - mt < 3600.0 * 1000.0 {
                    tr::le_subagentes(&mut n.l, &join(&caminho_pasta, &id), &mut estado);
                    tr::grava_estado(&mut n.l, &arquivo, estado.clone());
                }
                PERF.lock().1 += t1.elapsed().as_secs_f64();
                PERF.lock().3 += 1;
                let orfa = orfa_parada(n, &id, mt);
                let situacao = tr::situacao_sessao(&estado, mt, orfa);
                let cwd = cwd_da_pasta(&estado, &pasta);
                if gt(&situacao, &["ativa"]) && !sem_vigia && remoto.is_none() {
                    for r in repos_da_sessao(n, &estado, &s(&cwd)) { vigia_repo(n, &r); }
                }
                let pedidos: Vec<&V> = estado["eventos"].as_array().map(|a| a.iter().filter(|e| gs(e, &["tipo"]) == "pedido").collect()).unwrap_or_default();
                if !pedidos.is_empty() && pedidos.iter().all(|p| gs(p, &["texto"]).trim().to_lowercase() == "/mcp") { continue; }
                let titulo = if gt(&estado, &["titulo"]) { gs(&estado, &["titulo"]) } else if let Some(p) = pedidos.first() { corta(&gs(p, &["texto"]), 80) } else { "(sem título)".into() };
                let custo_hoje = if mt >= hoje_meia { tr::custo_hoje_sessao(&mut n.l, &join(&caminho_pasta, &id), &estado) } else { 0.0 };
                let (_, plano_atual, tarefas, _) = plano_do_pedido(&estado);
                let andamento = if plano_atual { tarefas.iter().filter(|t| gs(t, &["status"]) == "in_progress").count() } else { 0 };
                let acao = if gt(&situacao, &["ativa"]) {
                    estado["eventos"].as_array().and_then(|e| e.iter().rev().find(|x| gt(x, &["id"]) && !gt(x, &["fim"])).cloned()).map(|e| {
                        let tipo = gs(&e, &["tipo"]);
                        json!({ "tipo": tipo, "texto": corta(&if tipo == "edicao" || tipo == "leitura" { basename(&tr::js_str(&e["texto"])) } else { s(&e["texto"]) }, 60) })
                    }).unwrap_or(V::Null)
                } else { V::Null };
                let mut item = json!({
                    "projeto": pasta, "nomeProjeto": tr::nome_projeto(&pasta), "id": id, "chat": pasta.to_lowercase() == pasta_chat(),
                    "titulo": titulo, "modelo": estado["modelo"], "atualizado": crate::editor::num_f_ms(mt), "contexto": estado["contexto"],
                    "compactacoes": estado["compactacoes"].as_array().map(|a| a.len()).unwrap_or(0), "inicio": estado["inicio"], "cwd": cwd, "custo": estado["custo"],
                    "custoHoje": tr::num_f(custo_hoje),
                    "ativa": situacao["ativa"], "esperando": situacao["esperando"], "agentesRodando": situacao["agentesRodando"], "agentesTipos": situacao["agentesTipos"],
                    "pergunta": tru(&estado["pergunta"]), "fimTurno": estado["fimTurno"], "acompanhando": tr::arquivos_acompanhados(&estado),
                    "tarefasAndamento": andamento, "acaoAtual": acao,
                    "porConversa": if tru(&en) { en.clone() } else { V::Null }, "contaOutra": conta_v,
                });
                if let Some(r) = &remoto { set(&mut item, "remoto", r["id"].clone()); set(&mut item, "nomeRemoto", r["nome"].clone()); }
                sessoes.push(item);
            }
        }
    }
    sessoes.sort_by(|a, b| n_o(b.get("atualizado")).partial_cmp(&n_o(a.get("atualizado"))).unwrap_or(std::cmp::Ordering::Equal));
    if std::env::var("REDCODE_PERF").is_ok() { let mut p = PERF.lock(); crate::log::linha(&format!("perf lista_sessoes: total {:.1}s le {:.1}s sub {:.1}s arquivos {}", inicio_perf.elapsed().as_secs_f64(), p.0, p.1, p.3)); *p = (0.0, 0.0, 0.0, 0); }
    sessoes
}
static PERF: Lazy<Mutex<(f64, f64, f64, u64)>> = Lazy::new(|| Mutex::new((0.0, 0.0, 0.0, 0)));

// Espelho dos servidores remotos: um ciclo por vez por servidor, nunca mais do que a cada "intervalo"
pub fn espelha_remotos(n: &mut Nucleo, lista: &[V], intervalo: f64) {
    if !crate::remoto::tem_chave() { return; }
    for r in lista {
        let id = s(&r["id"]);
        if agora_ms() - n.ultimo_espelho.get(&id).copied().unwrap_or(0.0) < intervalo { continue; }
        n.ultimo_espelho.insert(id.clone(), agora_ms());
        let r = r.clone();
        std::thread::spawn(move || { crate::remoto::sincroniza(&r); NUCLEO.lock().ultimo_espelho.insert(id, agora_ms()); });
    }
}

// ---------- Visão Tasks ----------
fn pulsos_recentes(pulsos: &V) -> V {
    let desde = agora_ms() - SEGUNDOS_PULSOS * 1000.0;
    let f: Vec<V> = pulsos.as_array().map(|a| a.iter().filter(|p| data_ms_v(&p["hora"]) >= desde).cloned().collect()).unwrap_or_default();
    V::Array(f[f.len().saturating_sub(LIMITE_PULSOS_NO)..].to_vec())
}
fn tarefas_do_plano(plano: &V) -> Vec<V> {
    plano.as_array().map(|a| a.iter().map(|t| json!({ "texto": corta(&s(&t["texto"]), 120), "status": if gt(t, &["status"]) { t["status"].clone() } else { json!("pending") } })).collect()).unwrap_or_default()
}
fn sessoes_para_tasks(n: &mut Nucleo) -> Vec<V> {
    if agora_ms() - n.sessoes_tasks.0 > CACHE_SESSOES_TASKS_MS {
        let lista = lista_sessoes(n, false, true);
        let arquivadas = le_dados()["arquivadas"].as_array().map(|a| a.iter().map(s).collect()).unwrap_or_default();
        n.sessoes_tasks = (agora_ms(), lista, arquivadas);
    }
    n.sessoes_tasks.1.clone()
}
fn indice_tarefa_pai(estado: &V, a: &V) -> i64 {
    if !a["tarefaPaiId"].is_null() && a.get("tarefaPaiId").is_some() {
        let id = s(&a["tarefaPaiId"]);
        return estado["tarefas"].as_object().and_then(|t| t.keys().position(|k| *k == id)).map(|x| x as i64).unwrap_or(-1);
    }
    a.get("tarefaPai").map(|v| n(v) as i64).unwrap_or(-1)
}
fn normaliza_texto(t: &str) -> String {
    static ESP: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s+").unwrap());
    fatia(ESP.replace_all(&tr::limpa_texto_usuario(t), " ").trim(), 60)
}
fn solicitacoes(sv: &V, estado: &V) -> V {
    let ev = estado["eventos"].as_array().cloned().unwrap_or_default();
    let pedidos: Vec<V> = ev.into_iter().filter(|e| gs(e, &["tipo"]) == "pedido").collect();
    let atual = pedidos.iter().filter(|e| !gt(e, &["comentario"]) && gt(e, &["uuid"])).last().cloned();
    let complementos: Vec<V> = match &atual { Some(a) => pedidos.iter().filter(|e| gt(e, &["comentario"]) && data_ms_v(&e["hora"]) >= data_ms_v(&a["hora"])).map(|e| json!({ "texto": corta(&s(&e["texto"]), 200), "hora": e["hora"] })).collect(), None => vec![] };
    let peds = pedidos.clone();
    let restantes = crate::chat::poda_enfileiradas(&s(&sv["id"]), &move |item: &V| peds.iter().any(|e| data_ms_v(&e["hora"]) >= data_ms_v(&item["hora"]) - 1000.0 && normaliza_texto(&s(&e["texto"])) == normaliza_texto(&s(&item["texto"]))));
    let fila: Vec<V> = restantes.unwrap_or_default().iter().map(|i| json!({ "texto": corta(&s(&i["texto"]), 200), "hora": i["hora"] })).collect();
    let plano_atual = !(gt(estado, &["planoHora"]) && atual.is_some() && data_ms_v(&estado["planoHora"]) < data_ms_v(&atual.as_ref().unwrap()["hora"]));
    json!({ "pedidoAtual": atual.map(|a| json!({ "texto": corta(&s(&a["texto"]), 200), "hora": a["hora"] })).unwrap_or(V::Null), "complementos": complementos, "fila": fila, "planoAtual": plano_atual, "planoHora": if gt(estado, &["planoHora"]) { estado["planoHora"].clone() } else { V::Null } })
}
fn falas_recentes(estado: &V) -> Vec<V> {
    static CODIGO: Lazy<Regex> = Lazy::new(|| Regex::new(r"```[\s\S]*?```").unwrap());
    static LINK: Lazy<Regex> = Lazy::new(|| Regex::new(r"!?\[([^\]]*)\]\([^)]*\)").unwrap());
    static MARCAS: Lazy<Regex> = Lazy::new(|| Regex::new(r"[*_`#>|]+").unwrap());
    static ESP: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s+").unwrap());
    let falas: Vec<&V> = estado["eventos"].as_array().map(|a| a.iter().filter(|e| gs(e, &["tipo"]) == "fala" && gs(e, &["modelo"]) != "aviso do Claude Code").collect()).unwrap_or_default();
    falas[falas.len().saturating_sub(3)..].iter().map(|e| {
        let t = s(&e["texto"]);
        let t = CODIGO.replace_all(&t, " "); let t = LINK.replace_all(&t, "$1"); let t = MARCAS.replace_all(&t, ""); let t = ESP.replace_all(&t, " ");
        json!({ "hora": e["hora"], "texto": corta(t.trim(), 220) })
    }).filter(|f| gt(f, &["texto"])).collect()
}
fn monta_tasks(itens: &[(V, V, Vec<String>, Vec<V>)]) -> V {
    let agora = agora_ms();
    let conversas: Vec<V> = itens.iter().map(|(sv, estado, fundo, andamento)| {
        let mut sol = solicitacoes(sv, estado);
        let plano = estado["plano"].as_array().cloned().unwrap_or_default();
        let mut todas: Vec<V> = tarefas_do_plano(&estado["plano"]).into_iter().enumerate().map(|(i, mut t)| { set(&mut t, "subagentes", json!([])); set(&mut t, "criada", plano[i].get("criada").cloned().unwrap_or(V::Null)); t }).collect();
        let mut soltos: Vec<V> = vec![];
        let agentes: Vec<V> = estado["agentes"].as_object().map(|a| a.values().cloned().collect()).unwrap_or_default();
        let rodando: Vec<V> = agentes.iter().filter(|a| gs(a, &["status"]) == "rodando").cloned().collect();
        let mut concluidos: Vec<V> = agentes.iter().filter(|a| gs(a, &["status"]) != "rodando").cloned().collect();
        let quando = |a: &V| data_ms_v(if gt(a, &["fim"]) { &a["fim"] } else { &a["inicio"] });
        concluidos.sort_by(|a, b| quando(b).partial_cmp(&quando(a)).unwrap_or(std::cmp::Ordering::Equal));
        concluidos.truncate(5);
        for a in rodando.iter().chain(concluidos.iter()) {
            let ativo = gs(a, &["status"]) == "rodando";
            let recem = !ativo && gt(a, &["fim"]) && agora - data_ms_v(&a["fim"]) < SEGUNDOS_PULSOS * 1000.0;
            let sub = json!({
                "id": a["id"], "tipo": if gt(a, &["tipoAgente"]) { a["tipoAgente"].clone() } else { json!("agente") }, "descricao": corta(&s(&a["descricao"]), 80), "status": a["status"],
                "modelo": if gt(a, &["modelo"]) { a["modelo"].clone() } else { V::Null }, "inicio": if gt(a, &["inicio"]) { a["inicio"].clone() } else { V::Null }, "fim": if gt(a, &["fim"]) { a["fim"].clone() } else { V::Null },
                "pulsos": if ativo || recem { pulsos_recentes(&a["pulsos"]) } else { json!([]) }, "tarefas": if ativo { V::Array(tarefas_do_plano(&a["plano"])) } else { json!([]) },
                "acaoAtual": if ativo && gt(a, &["acaoAtual"]) { a["acaoAtual"].clone() } else { V::Null },
            });
            let idx = indice_tarefa_pai(estado, a);
            if idx >= 0 && (idx as usize) < todas.len() { arr_em(&mut todas[idx as usize], "subagentes").push(sub); } else { soltos.push(sub); }
        }
        let (_, _, _, inicio) = plano_do_pedido(estado);
        let mut tarefas: Vec<V> = todas.iter().filter(|t| do_pedido(t, inicio)).cloned().collect();
        if tarefas.is_empty() { set(&mut sol, "planoAtual", V::Bool(false)); tarefas = todas.clone(); }
        else { for t in todas.iter().filter(|t| !do_pedido(t, inicio)) { for x in t["subagentes"].as_array().unwrap() { if gs(x, &["status"]) == "rodando" { soltos.push(x.clone()); } } } }
        for t in tarefas.iter_mut() { t.as_object_mut().unwrap().shift_remove("criada"); }
        let mut c = json!({
            "id": sv["id"], "projeto": sv["projeto"], "nomeProjeto": sv["nomeProjeto"], "titulo": sv["titulo"], "modelo": sv["modelo"],
            "vivo": gt(sv, &["ativa"]) || !fundo.is_empty(), "esperando": !gt(sv, &["ativa"]) && tru(&estado["pergunta"]), "ultimo": sv["atualizado"], "segundoPlano": fundo,
            "pergunta": if tru(&estado["pergunta"]) { V::String(corta(&gs(estado, &["pergunta", "texto"]), 140)) } else { V::Null }, "acaoAtual": if gt(sv, &["acaoAtual"]) { sv["acaoAtual"].clone() } else { V::Null },
        });
        for (k, v) in sol.as_object().unwrap() { set(&mut c, k, v.clone()); }
        set(&mut c, "pulsos", pulsos_recentes(&estado["pulsos"]));
        set(&mut c, "tarefas", V::Array(tarefas));
        set(&mut c, "subagentesSoltos", V::Array(soltos));
        set(&mut c, "falas", V::Array(falas_recentes(estado)));
        set(&mut c, "andamento", V::Array(andamento.clone()));
        c
    }).collect();
    json!({ "conversas": conversas })
}
// Últimas linhas de um arquivo de andamento (lê só o fim, tira cores do terminal e linhas vazias)
pub fn rabo_do_arquivo(arquivo: &str, linhas: usize) -> Vec<V> {
    use std::io::{Read, Seek, SeekFrom};
    static COR: Lazy<Regex> = Lazy::new(|| Regex::new(r"\x1b\[[0-9;]*[A-Za-z]").unwrap());
    let Ok(mut f) = std::fs::File::open(arquivo) else { return vec![] };
    let tam = f.metadata().map(|m| m.len()).unwrap_or(0);
    let ler = tam.min(4096);
    let mut buf = vec![0u8; ler as usize];
    if f.seek(SeekFrom::Start(tam - ler)).is_err() || f.read_exact(&mut buf).is_err() { return vec![]; }
    let texto = String::from_utf8_lossy(&buf).replace('\r', "");
    let l: Vec<String> = texto.split('\n').map(|x| COR.replace_all(x, "").trim_end().to_string()).filter(|x| !x.is_empty()).collect();
    l[l.len().saturating_sub(linhas)..].iter().map(|x| V::String(corta(x, 160))).collect()
}
fn andamento_de(sv: &V, estado: &V, bg_painel: &[V]) -> Vec<V> {
    let mut lista: Vec<V> = sv["acompanhando"].as_array().map(|a| a.iter().map(|x| json!({ "nome": x["nome"], "arquivo": x["arquivo"], "linhas": rabo_do_arquivo(&s(&x["arquivo"]), 6) })).collect()).unwrap_or_default();
    static LIMPA: Lazy<Regex> = Lazy::new(|| Regex::new(r"[^\w-]").unwrap());
    for t in bg_painel {
        let limpo = LIMPA.replace_all(&s(&t["id"]), "").to_string();
        let Ok(padrao) = Regex::new(&format!(r#"ID: {0}\b[\s\S]*?([A-Za-z]:\\[^'"`$;&|<>\r\n*?]+?\\{0}\.output)"#, regex::escape(&limpo))) else { continue };
        let achado = estado["eventos"].as_array().and_then(|a| a.iter().find_map(|e| padrao.captures(&gs(e, &["codigo", "saida", "texto"])).map(|m| m[1].to_string())));
        if let Some(arq) = achado { lista.push(json!({ "nome": corta(&if gt(t, &["descricao"]) { gs(t, &["descricao"]) } else { "comando".into() }, 60), "arquivo": arq, "linhas": rabo_do_arquivo(&arq, 6) })); }
    }
    lista.truncate(3);
    lista
}
pub fn lista_tasks(n: &mut Nucleo) -> V {
    let limite = agora_ms() - HORAS_TASKS * 3600.0 * 1000.0;
    let sessoes = sessoes_para_tasks(n);
    let arquivadas = n.sessoes_tasks.2.clone();
    let vivas: Vec<V> = crate::chat::estado().into_iter().filter(|c| gt(c, &["vivo"]) && gt(c, &["sessionId"]) && c["tarefasBg"].as_array().map(|a| !a.is_empty()).unwrap_or(false)).collect();
    let bg_de = |id: &V| vivas.iter().find(|c| c["sessionId"] == *id).map(|c| c["tarefasBg"].as_array().cloned().unwrap_or_default()).unwrap_or_default();
    let mut itens: Vec<(V, V, Vec<String>, Vec<V>)> = vec![];
    for sv in sessoes {
        let mut fundo: Vec<String> = bg_de(&sv["id"]).iter().map(|t| corta(&if gt(t, &["descricao"]) { gs(t, &["descricao"]) } else { "tarefa".into() }, 80)).collect();
        fundo.extend(sv["acompanhando"].as_array().map(|a| a.iter().map(|x| gs(x, &["nome"])).collect::<Vec<_>>()).unwrap_or_default());
        if n_o(sv.get("atualizado")) < limite || arquivadas.contains(&format!("{}/{}", s(&sv["projeto"]), s(&sv["id"]))) || !(gt(&sv, &["ativa"]) || gt(&sv, &["pergunta"]) || !fundo.is_empty()) { continue; }
        let Some((arquivo, _)) = arquivo_da_sessao(&s(&sv["projeto"]), &s(&sv["id"])) else { continue };
        if n.l.mtime_cache(&arquivo).is_none() { continue; }
        let Some(estado) = tr::le_incremental(&mut n.l, &arquivo) else { continue };
        let bg: Vec<V> = bg_de(&sv["id"]).into_iter().filter(|t| !gt(t, &["agente"]) && gs(t, &["tipo"]) != "local_agent").collect();
        let andamento = andamento_de(&sv, &estado, &bg);
        itens.push((sv, estado, fundo, andamento));
    }
    let versao = itens.iter().map(|(sv, estado, fundo, andamento)| {
        let plano = estado["plano"].as_array().map(|a| a.iter().map(|t| format!("{}{}", s(&t["status"]), tr::js_str(&t["texto"]))).collect::<Vec<_>>().join(",")).unwrap_or_default();
        let agentes = estado["agentes"].as_object().map(|a| a.values().map(|x| [s(&x["id"]), s(&x["status"]), s(&x["modelo"]), s(&x["fim"]), x["plano"].as_array().map(|p| p.iter().map(|t| format!("{}{}", s(&t["status"]), s(&t["texto"]))).collect::<Vec<_>>().join(";")).unwrap_or_default(), if gt(x, &["acaoAtual"]) { format!("{}:{}", gs(x, &["acaoAtual", "tipo"]), gs(x, &["acaoAtual", "texto"])) } else { String::new() }].join("|")).collect::<Vec<_>>().join(",")).unwrap_or_default();
        [s(&sv["id"]), s(&sv["atualizado"]), s(&sv["ativa"]), s(&sv["esperando"]), fundo.join(";"), s(&sv["titulo"]), s(&sv["modelo"]), gs(estado, &["pergunta", "texto"]), gs(sv, &["acaoAtual", "texto"]),
            serde_json::to_string(andamento).unwrap(), serde_json::to_string(&solicitacoes(sv, estado)).unwrap(), plano, agentes].join("|")
    }).collect::<Vec<_>>().join("\n") + "|" + &num_str(n.l.seq_pulso);
    if n.corpo_tasks.0 != versao || n.corpo_tasks.1.is_null() {
        use md5::{Digest, Md5};
        let mut corpo = monta_tasks(&itens);
        set(&mut corpo, "hash", V::String(hex::encode(Md5::digest(versao.as_bytes()))[..16].to_string()));
        set(&mut corpo, "seq", num(n.l.seq_pulso));
        n.corpo_tasks = (versao, corpo);
    }
    let mut r = n.corpo_tasks.1.clone();
    set(&mut r, "agora", V::String(iso_agora()));
    r
}

// ---------- Repositórios da conversa e vigia de arquivos ----------
pub fn raiz_git_sync(n: &mut Nucleo, caminho: &str) -> Option<String> {
    let mut d = resolve(".", caminho);
    if !std::path::Path::new(&d).is_dir() { d = crate::perfis::dirname(&d); }
    let chave = d.to_lowercase();
    if let Some(r) = n.raizes_git_cache.get(&chave) { return r.clone(); }
    let mut raiz = None;
    let mut x = d.clone();
    for _ in 0..40 {
        if std::path::Path::new(&join(&x, ".git")).exists() { raiz = Some(x.clone()); break; }
        let pai = crate::perfis::dirname(&x);
        if pai.is_empty() || pai == x { break; }
        x = pai;
    }
    if n.raizes_git_cache.len() > 5000 { n.raizes_git_cache.clear(); }
    n.raizes_git_cache.insert(chave, raiz.clone());
    raiz
}
pub fn repos_da_sessao(n: &mut Nucleo, estado: &V, cwd: &str) -> Vec<String> {
    static CAMINHO: Lazy<Regex> = Lazy::new(|| Regex::new(r#"[A-Za-z]:[\\/](?:[^\s"'`<>|*?;&]+)"#).unwrap());
    static FIM: Lazy<Regex> = Lazy::new(|| Regex::new(r"[),.:]+$").unwrap());
    let bastidor = perfis_bastidor();
    let mut vistos: IndexMap<String, (String, f64)> = IndexMap::new();
    let ev = estado["eventos"].as_array().cloned().unwrap_or_default();
    let mut anota = |n: &mut Nucleo, caminho: &str, hora: &V| {
        if caminho.is_empty() || !std::path::Path::new(caminho).is_absolute() || ARQ_BASTIDOR.is_match(caminho) || caminho.to_lowercase().starts_with(&bastidor) { return; }
        let Some(raiz) = raiz_git_sync(n, caminho) else { return };
        let k = raiz.to_lowercase();
        let t = data_ms_v(hora);
        if vistos.get(&k).map(|v| v.1 < t).unwrap_or(true) { vistos.insert(k, (raiz, t)); }
    };
    for e in ev[ev.len().saturating_sub(1500)..].iter() {
        let tipo = gs(e, &["tipo"]);
        if tipo == "edicao" { anota(n, &gs(e, &["texto"]), &e["hora"]); }
        else if tipo == "comando" {
            let txt: String = [gs(e, &["codigo", "entrada", "texto"]), gs(e, &["texto"])].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("\n");
            let txt = fatia(&txt, 4000);
            for m in CAMINHO.find_iter(&txt) { anota(n, &FIM.replace(m.as_str(), ""), &e["hora"]); }
        }
    }
    let mut lista: Vec<(String, f64)> = vistos.into_values().collect();
    lista.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let mut lista: Vec<String> = lista.into_iter().map(|x| x.0).collect();
    if !cwd.is_empty() { if let Some(rc) = raiz_git_sync(n, cwd) { if !lista.iter().any(|r| r.to_lowercase() == rc.to_lowercase()) { lista.push(rc); } } }
    for r in &lista { n.repos_vistos.insert(r.to_lowercase()); }
    lista.truncate(6);
    lista
}
fn ignora_na_vigia(abs: &str) -> bool { ARQ_BASTIDOR.is_match(abs) || abs.to_lowercase().starts_with(&perfis_bastidor()) || !EXT_TEXTO.is_match(abs) }
fn le_versao(abs: &str) -> Option<String> {
    let m = std::fs::metadata(abs).ok()?;
    if !m.is_file() || m.len() > LIMITE_VERSAO { return None; }
    crate::editor::conteudo(&crate::perfis::dirname(abs), &basename(abs))
}
pub fn anota_versao(n: &mut Nucleo, abs: &str, t: f64, conteudo: String) {
    let k = abs.to_lowercase();
    let mut reg = n.historico.shift_remove(&k).unwrap_or(RegHistorico { abs: abs.to_string(), versoes: vec![] });
    if reg.versoes.last().map(|u| u.conteudo == conteudo).unwrap_or(false) { n.historico.insert(k, reg); return; }
    n.bytes_historico += conteudo.len();
    reg.versoes.push(Versao { t, conteudo });
    if reg.versoes.len() > 6 { let v = reg.versoes.remove(0); n.bytes_historico -= v.conteudo.len(); }
    n.historico.insert(k, reg);
    while n.historico.len() > 400 || (n.bytes_historico > LIMITE_BYTES_HISTORICO && n.historico.len() > 1) {
        if let Some((_, velho)) = n.historico.shift_remove_index(0) { n.bytes_historico -= velho.versoes.iter().map(|v| v.conteudo.len()).sum::<usize>(); } else { break; }
    }
}
pub fn vigia_repo(n: &mut Nucleo, raiz: &str) {
    use notify::Watcher;
    if raiz.is_empty() { return; }
    let k = raiz.to_lowercase();
    if let Some(v) = n.vigias.get_mut(&k) { v.uso = agora_ms(); return; }
    if n.vigias.len() >= 6 {
        if let Some(velho) = n.vigias.iter().min_by(|a, b| a.1.uso.partial_cmp(&b.1.uso).unwrap()).map(|x| x.0.clone()) { n.vigias.remove(&velho); }
    }
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let raiz_w = raiz.to_string();
    let w = notify::recommended_watcher(move |ev: notify::Result<notify::Event>| {
        if let Ok(ev) = ev { for p in ev.paths { let _ = tx.send(p.to_string_lossy().to_string()); } }
    });
    let Ok(mut w) = w else { return };
    if w.watch(std::path::Path::new(&raiz_w), notify::RecursiveMode::Recursive).is_err() { return; }
    // Várias gravações seguidas do mesmo arquivo: guarda só a última (120 ms depois). A thread acaba quando o vigia fecha
    std::thread::spawn(move || {
        let mut pendentes: HashMap<String, std::time::Instant> = HashMap::new();
        loop {
            let espera = pendentes.values().min().map(|t| t.saturating_duration_since(std::time::Instant::now())).unwrap_or(std::time::Duration::from_secs(3600));
            match rx.recv_timeout(espera) {
                Ok(abs) => { if !ignora_na_vigia(&abs) { pendentes.insert(abs, std::time::Instant::now() + std::time::Duration::from_millis(120)); } }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => break,
            }
            let agora = std::time::Instant::now();
            let prontos: Vec<String> = pendentes.iter().filter(|(_, t)| **t <= agora).map(|(a, _)| a.clone()).collect();
            for abs in prontos {
                pendentes.remove(&abs);
                if let Some(c) = le_versao(&abs) { anota_versao(&mut NUCLEO.lock(), &abs, agora_ms(), c); }
            }
        }
    });
    n.vigias.insert(k, Vigia { _w: w, uso: agora_ms() });
    // Foto dos arquivos já alterados agora (t = 0: versão de antes de qualquer comando daqui para a frente)
    let raiz = raiz.to_string();
    std::thread::spawn(move || {
        let Some(st) = roda_git(&["-C", &raiz, "status", "--porcelain", "-z", "-uall"]) else { return };
        for abs in arquivos_do_status(&raiz, &String::from_utf8_lossy(&st)) {
            if ignora_na_vigia(&abs) || NUCLEO.lock().historico.contains_key(&abs.to_lowercase()) { continue; }
            if let Some(c) = le_versao(&abs) { anota_versao(&mut NUCLEO.lock(), &abs, 0.0, c); }
        }
    });
}
fn arquivos_do_status(raiz: &str, st: &str) -> Vec<String> {
    let itens: Vec<&str> = st.split('\0').collect();
    let mut r = vec![];
    let mut i = 0;
    while i < itens.len() {
        let item = itens[i];
        let b = item.as_bytes();
        if b.len() >= 4 {
            if b[0] == b'R' || b[0] == b'C' { i += 1; }
            if !(b[0] == b'D' || b[1] == b'D') { r.push(resolve(raiz, &item[3..])); }
        }
        i += 1;
    }
    r
}
// Repositório sem uso há 30 min: para de vigiar (chamado a cada minuto)
pub fn fecha_vigias_paradas(n: &mut Nucleo) { let agora = agora_ms(); n.vigias.retain(|_, v| agora - v.uso <= 1_800_000.0); }
fn versao_antes_de(n: &Nucleo, abs: &str, instante: f64) -> Option<String> {
    let reg = n.historico.get(&abs.to_lowercase())?;
    reg.versoes.iter().rev().find(|v| v.t < instante).map(|v| v.conteudo.clone())
}
pub fn guarda_retrato(n: &mut Nucleo, abs: &str, conteudo: String) {
    let k = abs.to_lowercase();
    if let Some(v) = n.retratos.shift_remove(&k) { n.bytes_retratos -= v.len(); }
    n.bytes_retratos += conteudo.len();
    n.retratos.insert(k, conteudo);
    while n.retratos.len() > 300 || (n.bytes_retratos > LIMITE_BYTES_RETRATOS && n.retratos.len() > 1) {
        if let Some((_, v)) = n.retratos.shift_remove_index(0) { n.bytes_retratos -= v.len(); } else { break; }
    }
}
pub fn roda_git(args: &[&str]) -> Option<Vec<u8>> {
    let o = crate::processo::roda("git", args, 5000)?;
    if o.status.success() { Some(o.stdout) } else { None }
}
// Mesma regra do editor: sem BOM, UTF-8 se for válido, senão Windows-1252; CRLF vira LF
pub fn texto_do_buffer(buf: &[u8]) -> String {
    let b = if buf.starts_with(&[0xEF, 0xBB, 0xBF]) { &buf[3..] } else { buf };
    let t = if crate::editor::utf8_valido(b) { String::from_utf8_lossy(b).to_string() } else { crate::editor::decodifica_1252(b) };
    t.replace("\r\n", "\n")
}
// Diff de linhas (Myers): cada trecho alterado separado, como o git diff
pub fn trechos_diferentes(antes: &str, depois: &str) -> Vec<(String, String)> {
    let a: Vec<&str> = antes.split('\n').collect();
    let b: Vec<&str> = depois.split('\n').collect();
    let mut ini = 0;
    while ini < a.len() && ini < b.len() && a[ini] == b[ini] { ini += 1; }
    let (mut fa, mut fb) = (a.len(), b.len());
    while fa > ini && fb > ini && a[fa - 1] == b[fb - 1] { fa -= 1; fb -= 1; }
    let (aa, bb) = (&a[ini..fa], &b[ini..fb]);
    let (n_, m_) = (aa.len() as i64, bb.len() as i64);
    let max = n_ + m_;
    if max == 0 { return vec![]; }
    if max > 20000 { return vec![(aa.join("\n"), bb.join("\n"))]; }
    let mut v: HashMap<i64, i64> = [(1, 0)].into_iter().collect();
    let mut rastro: Vec<HashMap<i64, i64>> = vec![];
    let mut fim_d: i64 = -1;
    let mut dd = 0;
    while dd <= max && fim_d < 0 {
        rastro.push(v.clone());
        let mut k = -dd;
        while k <= dd {
            let pega = |v: &HashMap<i64, i64>, k: i64, padrao: i64| *v.get(&k).unwrap_or(&padrao);
            let mut x = if k == -dd || (k != dd && pega(&v, k - 1, -1) < pega(&v, k + 1, -1)) { pega(&v, k + 1, 0) } else { pega(&v, k - 1, 0) + 1 };
            let mut y = x - k;
            while x < n_ && y < m_ && aa[x as usize] == bb[y as usize] { x += 1; y += 1; }
            v.insert(k, x);
            if x >= n_ && y >= m_ { fim_d = dd; break; }
            k += 2;
        }
        if dd > 4000 { return vec![(aa.join("\n"), bb.join("\n"))]; }
        dd += 1;
    }
    let mut ops: Vec<char> = vec![];
    let (mut x, mut y) = (n_, m_);
    let mut d = fim_d;
    while d > 0 {
        let vv = &rastro[d as usize];
        let k = x - y;
        let pega = |k: i64, p: i64| *vv.get(&k).unwrap_or(&p);
        let k_ant = if k == -d || (k != d && pega(k - 1, -1) < pega(k + 1, -1)) { k + 1 } else { k - 1 };
        let x_ant = pega(k_ant, 0);
        let y_ant = x_ant - k_ant;
        while x > x_ant && y > y_ant { ops.push('='); x -= 1; y -= 1; }
        ops.push(if x == x_ant { '+' } else { '-' });
        if x == x_ant { y -= 1; } else { x -= 1; }
        d -= 1;
    }
    while x > 0 && y > 0 { ops.push('='); x -= 1; y -= 1; }
    ops.reverse();
    let mut trechos: Vec<(Vec<&str>, Vec<&str>)> = vec![];
    let (mut ia, mut ib) = (0usize, 0usize);
    let mut atual: Option<(Vec<&str>, Vec<&str>)> = None;
    let mut iguais = 0usize;
    for op in ops {
        if op == '=' {
            if let Some(at) = atual.as_mut() {
                iguais += 1; at.0.push(aa[ia]); at.1.push(bb[ib]);
                if iguais > 2 { let la = at.0.len() - iguais; at.0.truncate(la); let lb = at.1.len() - iguais; at.1.truncate(lb); trechos.push(atual.take().unwrap()); }
            }
            ia += 1; ib += 1;
            continue;
        }
        if atual.is_none() { atual = Some((vec![], vec![])); }
        iguais = 0;
        let at = atual.as_mut().unwrap();
        if op == '-' { at.0.push(aa[ia]); ia += 1; } else { at.1.push(bb[ib]); ib += 1; }
    }
    if let Some(mut at) = atual { if iguais > 0 { let la = at.0.len() - iguais; at.0.truncate(la); let lb = at.1.len() - iguais; at.1.truncate(lb); } trechos.push(at); }
    trechos.into_iter().map(|(a, b)| (a.join("\n"), b.join("\n"))).collect()
}
pub fn raiz_git(dir: &str) -> Option<String> { roda_git(&["-C", dir, "rev-parse", "--show-toplevel"]).map(|s| resolve(".", String::from_utf8_lossy(&s).trim())) }
fn versao_do_commit(abs: &str) -> String {
    let Some(r) = raiz_git(&crate::perfis::dirname(abs)) else { return String::new() };
    let rel = crate::editor::relativo(&r, abs).replace('\\', "/");
    roda_git(&["-C", &r, "show", &format!("HEAD:{}", rel)]).map(|b| texto_do_buffer(&b)).unwrap_or_default()
}

fn outras_conversas_ativas(n: &mut Nucleo, sessao: &str) -> Vec<V> {
    if agora_ms() - n.outras_ativas.0 > 20000.0 {
        let limite = agora_ms() - 30.0 * 60e3;
        let lista: Vec<V> = lista_sessoes(n, false, false).into_iter().filter(|s| n_o(s.get("atualizado")) >= limite).collect();
        n.outras_ativas = (agora_ms(), lista);
    }
    n.outras_ativas.1.iter().filter(|x| s(&x["id"]) != sessao).cloned().collect()
}
fn texto_do_comando(e: &V) -> String { let t = gs(e, &["codigo", "entrada", "texto"]); if t.is_empty() { gs(e, &["texto"]) } else { t } }
fn cita_arquivo(texto: &str, abs: &str) -> bool { let nome = basename(abs).to_lowercase(); nome.chars().count() > 2 && texto.to_lowercase().contains(&nome) }
fn de_outra_conversa(n: &mut Nucleo, sessao: &str, abs: &str, t: f64, meu: Option<&V>) -> bool {
    if let Some(m) = meu { if cita_arquivo(&texto_do_comando(m), abs) { return false; } }
    let alvo = abs.to_lowercase();
    for o in outras_conversas_ativas(n, sessao) {
        let Some(d) = detalhe_sessao(n, &s(&o["projeto"]), &s(&o["id"])) else { continue };
        for e in d["eventos"].as_array().cloned().unwrap_or_default() {
            let ini = data_ms_v(&e["hora"]);
            let fim = if gt(&e, &["fim"]) { data_ms_v(&e["fim"]) + 5000.0 } else { agora_ms() };
            if !(t >= ini - 5000.0 && t <= fim) { continue; }
            let tipo = gs(&e, &["tipo"]);
            if tipo == "edicao" && gs(&e, &["texto"]).to_lowercase() == alvo { return true; }
            if tipo == "comando" && cita_arquivo(&texto_do_comando(&e), abs) { return true; }
        }
    }
    false
}
fn diff_json(antes: &str, depois: &str) -> Option<V> {
    let trechos: Vec<(String, String)> = trechos_diferentes(antes, depois).into_iter().filter(|(a, b)| a != b).collect();
    let trechos = &trechos[trechos.len().saturating_sub(8)..];
    if trechos.is_empty() { return None; }
    Some(json!({ "tipo": "diff", "trocas": trechos.iter().map(|(a, b)| json!({ "antes": tr::trecho_codigo(a, 40), "depois": tr::trecho_codigo(b, 40) })).collect::<Vec<_>>() }))
}
// Ao vivo: o que mudou nos arquivos da conversa desde o começo do comando, versão a versão
pub fn alteracoes_ao_vivo(n: &mut Nucleo, projeto: &str, sessao: &str, id: &str, visto: &V) -> V {
    let Some(d) = detalhe_sessao(n, projeto, sessao) else { return V::Null };
    let Some(e) = d["eventos"].as_array().and_then(|a| a.iter().find(|x| gs(x, &["id"]) == id && gs(x, &["tipo"]) == "comando")).cloned() else { return json!({ "mudancas": [], "terminou": true }) };
    if gt(&e, &["bloqueado"]) { return json!({ "mudancas": [], "terminou": true }); }
    let ini = data_ms_v(&e["hora"]);
    let raizes: Vec<String> = d["repos"].as_array().map(|a| a.iter().map(|r| s(r).to_lowercase()).collect()).unwrap_or_default();
    let candidatos: Vec<(String, String, f64, String)> = n.historico.iter().filter_map(|(k, reg)| {
        if !raizes.iter().any(|r| k.starts_with(&format!("{}\\", r)) || k.starts_with(&format!("{}/", r))) { return None; }
        let ult = reg.versoes.last()?;
        let v = n_o(visto.get(k));
        if ult.t < ini || (v > 0.0 && ult.t <= v) { return None; }
        Some((k.clone(), reg.abs.clone(), ult.t, ult.conteudo.clone()))
    }).collect();
    let mut mudancas = vec![];
    for (k, abs, t, conteudo) in candidatos {
        if de_outra_conversa(n, sessao, &abs, t, Some(&e)) { continue; }
        let v = n_o(visto.get(&k));
        let mut antes: Option<String> = None;
        if v > 0.0 { antes = n.historico.get(&k).and_then(|r| r.versoes.iter().rev().find(|x| x.t <= v).map(|x| x.conteudo.clone())); }
        if antes.is_none() { antes = versao_antes_de(n, &abs, ini); }
        let antes = antes.unwrap_or_else(|| versao_do_commit(&abs));
        if antes == conteudo { continue; }
        n.arquivos_por_comando.entry(sessao.to_string()).or_default().insert(k.clone());
        if antes.is_empty() { mudancas.push(json!({ "arquivo": abs, "t": num(t), "codigo": { "tipo": "arquivo", "conteudo": tr::trecho_codigo(&conteudo, tr::LIMITE_LINHAS_CODIGO) } })); continue; }
        if let Some(c) = diff_json(&antes, &conteudo) { mudancas.push(json!({ "arquivo": abs, "t": num(t), "codigo": c })); }
    }
    json!({ "mudancas": mudancas, "terminou": gt(&e, &["fim"]) })
}
pub fn alteracoes_do_comando(n: &mut Nucleo, projeto: &str, sessao: &str, id: &str) -> V {
    static CITADO: Lazy<fancy_regex::Regex> = Lazy::new(|| fancy_regex::Regex::new(r#"[A-Za-z]:[\\/][^'"`\s<>|*?]+?\.[A-Za-z0-9]{1,5}(?=['"`\s;,)]|$)"#).unwrap());
    let Some(d) = detalhe_sessao(n, projeto, sessao) else { return V::Null };
    let Some(e) = d["eventos"].as_array().and_then(|a| a.iter().find(|x| gs(x, &["id"]) == id && gs(x, &["tipo"]) == "comando")).cloned() else { return json!([]) };
    if !gt(&e, &["fim"]) || gt(&e, &["bloqueado"]) { return json!([]); }
    let ini = data_ms_v(&e["hora"]);
    let fim = data_ms_v(&e["fim"]) + 5000.0;
    let mut candidatos: IndexMap<String, ()> = IndexMap::new();
    for reg in n.historico.values() { if reg.versoes.iter().any(|v| v.t >= ini && v.t <= fim) { candidatos.insert(reg.abs.clone(), ()); } }
    let mut raizes: Vec<String> = vec![];
    if gt(&d, &["cwd"]) { if let Some(r) = raiz_git(&gs(&d, &["cwd"])) { raizes.push(r); } }
    raizes.extend(d["repos"].as_array().map(|a| a.iter().map(s).collect::<Vec<_>>()).unwrap_or_default());
    let mut vistas = HashSet::new();
    for raiz in raizes.into_iter().map(|r| resolve(".", &r)) {
        if !vistas.insert(raiz.to_lowercase()) { continue; }
        if let Some(st) = roda_git(&["-C", &raiz, "status", "--porcelain", "-z", "-uall"]) { for a in arquivos_do_status(&raiz, &String::from_utf8_lossy(&st)) { candidatos.insert(a, ()); } }
    }
    let texto = gs(&e, &["codigo", "entrada", "texto"]);
    for m in CITADO.find_iter(&texto).flatten() { candidatos.insert(resolve(".", m.as_str()), ()); }
    let bastidor = perfis_bastidor();
    let mut achados: Vec<(String, f64)> = vec![];
    for abs in candidatos.keys() {
        if ARQ_BASTIDOR.is_match(abs) || abs.to_lowercase().starts_with(&bastidor) || !EXT_TEXTO.is_match(abs) { continue; }
        let Ok(m) = std::fs::metadata(abs) else { continue };
        let mt = mtime_ms(&m);
        if !m.is_file() || m.len() > 3 * 1024 * 1024 || mt < ini || mt > fim { continue; }
        if de_outra_conversa(n, sessao, abs, mt, Some(&e)) { continue; }
        achados.push((abs.clone(), mt));
    }
    achados.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap());
    let mut saida = vec![];
    for (abs, mt) in achados[achados.len().saturating_sub(8)..].to_vec() {
        let k = abs.to_lowercase();
        let dev = n.devolvidos.entry(sessao.to_string()).or_default();
        if dev.get(&k) == Some(&mt) { continue; }
        dev.insert(k.clone(), mt);
        let Some(atual) = crate::editor::conteudo(&crate::perfis::dirname(&abs), &basename(&abs)) else { continue };
        let antes = versao_antes_de(n, &abs, ini).or_else(|| n.retratos.get(&k).cloned()).unwrap_or_else(|| versao_do_commit(&abs));
        guarda_retrato(n, &abs, atual.clone());
        if antes == atual { continue; }
        n.arquivos_por_comando.entry(sessao.to_string()).or_default().insert(k);
        if antes.is_empty() { saida.push(json!({ "arquivo": abs, "codigo": { "tipo": "arquivo", "conteudo": tr::trecho_codigo(&atual, tr::LIMITE_LINHAS_CODIGO) } })); continue; }
        if let Some(c) = diff_json(&antes, &atual) { saida.push(json!({ "arquivo": abs, "codigo": c })); }
    }
    V::Array(saida)
}

// ---------- Detalhe de uma conversa (/api/sessao) ----------
pub fn detalhe_sessao(n: &mut Nucleo, projeto: &str, id: &str) -> Option<V> {
    static BLOQ: Lazy<Regex> = Lazy::new(|| Regex::new(r"[\\/]|\.\.").unwrap());
    if BLOQ.is_match(&format!("{}{}", projeto, id)) { return None; }
    let (arquivo, raiz) = arquivo_da_sessao(projeto, id)?;
    let mut estado = tr::le_incremental(&mut n.l, &arquivo)?;
    let pasta_sessao = join(&join(&raiz, projeto), id);
    tr::le_subagentes(&mut n.l, &pasta_sessao, &mut estado);
    tr::grava_estado(&mut n.l, &arquivo, estado.clone());
    let mt = std::fs::metadata(&arquivo).map(|m| mtime_ms(&m)).unwrap_or(0.0);
    let orfa = orfa_parada(n, id, mt);
    let situacao = tr::situacao_sessao(&estado, mt, orfa);
    let primeiro = estado["eventos"].as_array().and_then(|a| a.iter().find(|e| gs(e, &["tipo"]) == "pedido")).cloned();
    let cwd = cwd_da_pasta(&estado, projeto);
    let repos = repos_da_sessao(n, &estado, &s(&cwd));
    for r in &repos { vigia_repo(n, r); }
    let mut agentes: Vec<V> = estado["agentes"].as_object().map(|a| a.values().cloned().collect()).unwrap_or_default();
    agentes.sort_by(|a, b| tr::js_str(&b["inicio"]).cmp(&tr::js_str(&a["inicio"])));
    let ev = estado["eventos"].as_array().cloned().unwrap_or_default();
    let custo_hoje = tr::custo_hoje_sessao(&mut n.l, &pasta_sessao, &estado);
    let titulo = if gt(&estado, &["titulo"]) { estado["titulo"].clone() } else { primeiro.map(|p| V::String(corta(&s(&p["texto"]), 80))).unwrap_or(V::Null) };
    Some(json!({
        "titulo": titulo, "modelo": estado["modelo"], "esforco": estado["esforco"], "custo": estado["custo"],
        "custoHoje": tr::num_f(custo_hoje), "porConversa": entrada_da_conversa(projeto, id),
        "inicio": estado["inicio"], "ultimo": estado["ultimo"], "repos": repos,
        "ativa": situacao["ativa"], "esperando": situacao["esperando"], "agentesRodando": situacao["agentesRodando"],
        "fimTurno": estado["fimTurno"], "pergunta": estado["pergunta"], "planoHora": if gt(&estado, &["planoHora"]) { estado["planoHora"].clone() } else { V::Null }, "modo": if gt(&estado, &["modo"]) { estado["modo"].clone() } else { json!("default") },
        "reescritas": estado["reescritas"],
        "projeto": tr::nome_projeto(projeto), "plano": estado["plano"], "tokens": estado["tokens"], "contagem": estado["contagem"],
        "contexto": estado["contexto"], "serieContexto": estado["serieContexto"], "modelos": estado["modelos"],
        "trocas": estado["trocas"], "compactacoes": estado["compactacoes"], "ttlCacheMin": estado["ttlCacheMin"],
        "atualizado": crate::editor::num_f_ms(mt), "cwd": cwd, "arquivo": arquivo,
        "agentes": agentes, "eventos": ev[ev.len().saturating_sub(tr::LIMITE_EVENTOS)..].to_vec(),
    }))
}
pub fn editado_na_sessao(n: &mut Nucleo, projeto: &str, id: &str, abs: &str) -> bool {
    if projeto.is_empty() || id.is_empty() { return false; }
    let alvo = abs.to_lowercase();
    if n.arquivos_por_comando.get(id).map(|s| s.contains(&alvo)).unwrap_or(false) { return true; }
    detalhe_sessao(n, projeto, id).map(|d| d["eventos"].as_array().map(|a| a.iter().any(|e| gs(e, &["tipo"]) == "edicao" && gt(e, &["texto"]) && resolve(".", &gs(e, &["texto"])).to_lowercase() == alvo)).unwrap_or(false)).unwrap_or(false)
}

// ---------- Ícones de arquivo (Catppuccin Perfect Icons do VS Code) ----------
fn tema_icones(n: &mut Nucleo, tema: &str) -> Option<(String, V)> {
    if agora_ms() - n.icones.0 > 600000.0 {
        n.icones = (agora_ms(), None, HashMap::new());
        let pasta = join(&join(&crate::perfis::home(), ".vscode"), "extensions");
        static RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^thang-nm\.catppuccin-perfect-icons-").unwrap());
        if let Ok(l) = std::fs::read_dir(&pasta) {
            let mut dirs: Vec<String> = l.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|x| RE.is_match(x)).collect();
            dirs.sort_by(|a, b| compara_numerico(a, b));
            if let Some(u) = dirs.last() { n.icones.1 = Some(join(&pasta, u)); }
        }
    }
    let dir = n.icones.1.clone()?;
    let nome_tema = if tema == "claro" { "latte" } else { "mocha" };
    if !n.icones.2.contains_key(nome_tema) {
        let arq = join(&join(&join(&dir, "themes"), nome_tema), "theme.json");
        let j = parse(&std::fs::read_to_string(&arq).ok()?)?;
        n.icones.2.insert(nome_tema.into(), (crate::perfis::dirname(&arq), j));
    }
    n.icones.2.get(nome_tema).cloned()
}
// localeCompare(..., { numeric: true })
pub fn compara_numerico(a: &str, b: &str) -> std::cmp::Ordering {
    static PARTES: Lazy<Regex> = Lazy::new(|| Regex::new(r"\d+|\D+").unwrap());
    let pa: Vec<&str> = PARTES.find_iter(a).map(|m| m.as_str()).collect();
    let pb: Vec<&str> = PARTES.find_iter(b).map(|m| m.as_str()).collect();
    for (x, y) in pa.iter().zip(pb.iter()) {
        let o = match (x.parse::<u128>(), y.parse::<u128>()) { (Ok(i), Ok(j)) => i.cmp(&j), _ => crate::editor::chave_locale(x).cmp(&crate::editor::chave_locale(y)) };
        if o != std::cmp::Ordering::Equal { return o; }
    }
    pa.len().cmp(&pb.len())
}
pub fn icone_do_arquivo(n: &mut Nucleo, nome: &str, tema: &str, pasta: bool, aberta: bool) -> Option<String> {
    let (pasta_tema, j) = tema_icones(n, tema)?;
    let dir = n.icones.1.clone()?;
    let nm = nome.to_lowercase().rsplit(|c| c == '\\' || c == '/').next().unwrap_or("").to_string();
    let linguagem = |e: &str| match e { "html" | "htm" | "tpl" => "html", "js" | "mjs" | "cjs" => "javascript", "ts" => "typescript", "php" => "php", "sql" => "sql", "css" => "css", "json" => "json", "md" => "markdown", "ps1" => "powershell", "py" => "python", "xml" => "xml", "yml" | "yaml" => "yaml", "bat" => "bat", "sh" => "shellscript", _ => "" };
    let mut id;
    if pasta {
        id = s(&j[if aberta { "folderNamesExpanded" } else { "folderNames" }][&nm]);
        if id.is_empty() { id = s(&j[if aberta { "folderExpanded" } else { "folder" }]); }
    } else {
        id = s(&j["fileNames"][&nm]);
        let partes: Vec<&str> = nm.split('.').collect();
        let mut i = 1;
        while id.is_empty() && i < partes.len() { id = s(&j["fileExtensions"][&partes[i..].join(".")]); i += 1; }
        if id.is_empty() && partes.len() > 1 { let l = linguagem(partes[partes.len() - 1]); if !l.is_empty() { id = s(&j["languageIds"][l]); } }
        if id.is_empty() { id = s(&j["file"]); }
    }
    if id.is_empty() { return None; }
    let def = &j["iconDefinitions"][&id];
    if !gt(def, &["iconPath"]) { return None; }
    let arq = resolve(&pasta_tema, &gs(def, &["iconPath"]));
    if !arq.to_lowercase().starts_with(&format!("{}\\", dir.to_lowercase())) || !arq.to_lowercase().ends_with(".svg") { return None; }
    Some(arq)
}

// ---------- Anexos, pastas conhecidas, modelos configurados ----------
pub fn prepara_anexos(anexos: &V) -> (Vec<(String, String)>, String) {
    static TIPO: Lazy<Regex> = Lazy::new(|| Regex::new(r"^image/(png|jpeg|gif|webp)$").unwrap());
    static NOME: Lazy<Regex> = Lazy::new(|| Regex::new(r"[^\w.\- ]+").unwrap());
    let mut imagens = vec![]; let mut salvos = vec![];
    for a in anexos.as_array().map(|a| a.iter().take(10).cloned().collect::<Vec<_>>()).unwrap_or_default() {
        let dados = s(&a["dados"]);
        if dados.is_empty() || dados.len() as f64 > 14e6 { continue; }
        let tipo = s(&a["tipo"]);
        if TIPO.is_match(&tipo) && imagens.len() < 5 { imagens.push((tipo, dados)); continue; }
        let nome = { let x = fatia(&NOME.replace_all(&if gt(&a, &["nome"]) { gs(&a, &["nome"]) } else { "anexo".into() }, "_"), 80); if x.is_empty() { "anexo".to_string() } else { x } };
        let pasta = join(&join(&crate::config::pasta_dados(), "anexos"), &iso_agora()[..10]);
        let _ = std::fs::create_dir_all(&pasta);
        let destino = join(&pasta, &format!("{}-{}", agora_ms() as u64, nome));
        use base64::Engine;
        let _ = std::fs::write(&destino, base64::engine::general_purpose::STANDARD.decode(dados.as_bytes()).unwrap_or_default());
        salvos.push(destino);
    }
    let extra = if salvos.is_empty() { String::new() } else { format!("\n\nArquivos que anexei (leia se precisar):\n{}", salvos.iter().map(|x| format!("- {}", x)).collect::<Vec<_>>().join("\n")) };
    (imagens, extra)
}
pub fn pasta_conhecida(n: &mut Nucleo, cwd: &str) -> bool {
    if cwd.is_empty() || crate::chat::eh_chat(cwd) { return false; }
    let alvo = resolve(".", cwd).to_lowercase();
    if n.repos_vistos.contains(&alvo) { return true; }
    lista_sessoes(n, false, false).iter().any(|x| !gt(x, &["remoto"]) && gt(x, &["cwd"]) && resolve(".", &gs(x, &["cwd"])).to_lowercase() == alvo)
}
pub fn config_modelos(cwd: &str) -> V {
    static FM: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\x{FEFF}?---\s*[\r\n]([\s\S]*?)[\r\n]---").unwrap());
    let mut agentes = Obj::new();
    let pc = crate::perfis::pasta_claude();
    let mut raizes = vec![(pc.clone(), "seu")];
    if !cwd.is_empty() { raizes.push((join(cwd, ".claude"), "projeto")); }
    for (raiz, origem) in raizes {
        let pasta = join(&raiz, "agents");
        let Ok(l) = std::fs::read_dir(&pasta) else { continue };
        let mut nomes: Vec<String> = l.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        nomes.sort();
        for f in nomes {
            if !f.ends_with(".md") { continue; }
            let Ok(t) = std::fs::read_to_string(join(&pasta, &f)) else { continue };
            let t = fatia(&t, 4000);
            let fm = FM.captures(&t).map(|c| c[1].to_string()).unwrap_or_default();
            let campo = |nome: &str| Regex::new(&format!(r#"(?m)^{}:\s*["']?([^\r\n"']*)"#, nome)).unwrap().captures(&fm).map(|c| c[1].trim().to_string()).unwrap_or_default();
            let nome = { let x = campo("name"); if x.is_empty() { f.trim_end_matches(".md").to_string() } else { x } };
            let modelo = { let x = campo("model"); if x.is_empty() { "inherit".to_string() } else { x } };
            agentes.insert(nome, json!({ "modelo": modelo, "esforco": campo("effort"), "origem": origem }));
        }
    }
    let mut configs = vec![join(&pc, "settings.json"), join(&pc, "settings.local.json")];
    if !cwd.is_empty() { configs.push(join(&join(cwd, ".claude"), "settings.json")); configs.push(join(&join(cwd, ".claude"), "settings.local.json")); }
    let hook = configs.iter().any(|c| std::fs::read_to_string(c).ok().and_then(|t| parse(&t)).map(|j| j.get("hooks").cloned().unwrap_or(obj()).to_string().contains("refine-prompt")).unwrap_or(false));
    json!({ "agentes": agentes, "hookHaiku": hook })
}
