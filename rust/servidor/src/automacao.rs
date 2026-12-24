// Tarefas agendadas e fila de pedidos (automacao.js). Nunca aprova nada sozinho: cartões de permissão esperam o usuário
use crate::js::*;
use crate::nucleo;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use regex::Regex;
use serde_json::{json, Value as V};

const MODOS_OK: &[&str] = &["default", "acceptEdits", "plan"];
// Qualquer versão de Opus, Sonnet ou Haiku (as novas entram sozinhas); o Fable continua fora das automáticas
static MODELO_OK: Lazy<Regex> = Lazy::new(|| Regex::new(r"^claude-(opus|sonnet|haiku)-\d+(-\d+)*$").unwrap());
const ESFORCOS_OK: &[&str] = &["low", "medium", "high"];
const PRAZO_PERMISSAO_MS: f64 = 3.0 * 60.0 * 60.0 * 1000.0;

fn pasta_conhecida(cwd: &str) -> bool { nucleo::pasta_conhecida(&mut nucleo::NUCLEO.lock(), cwd) }
pub fn do_perfil(x: &V) -> bool { (if gt(x, &["perfil"]) { gs(x, &["perfil"]) } else { "padrao".into() }) == crate::perfis::perfil_em_uso() }

pub fn valida_pedido(p: &V) -> Result<V, String> {
    let texto = gs(p, &["texto"]).trim().to_string();
    if texto.is_empty() || texto.chars().count() > 8000 { return Err("O texto do pedido precisa ter de 1 a 8000 caracteres.".into()); }
    if !pasta_conhecida(&gs(p, &["cwd"])) { return Err(format!("Pasta de projeto desconhecida: {}", crate::transcript::js_str(&p["cwd"]))); }
    let modo = if gt(p, &["modo"]) { gs(p, &["modo"]) } else { "default".into() };
    if !MODOS_OK.contains(&modo.as_str()) { return Err("Modo não permitido em tarefa automática (use Perguntar, Aceitar edições ou Planejar).".into()); }
    let modelo = if gt(p, &["modelo"]) { gs(p, &["modelo"]) } else { crate::rotas::modelo_mais_novo("opus").unwrap_or_else(|| "claude-opus-5-5".into()) };
    if !MODELO_OK.is_match(&modelo) { return Err("Modelo inválido.".into()); }
    let esforco = if ESFORCOS_OK.contains(&gs(p, &["esforco"]).as_str()) { gs(p, &["esforco"]) } else { "medium".into() };
    Ok(json!({ "cwd": gs(p, &["cwd"]), "texto": texto, "modo": modo, "modelo": modelo, "esforco": esforco }))
}
pub fn valida_agendamentos(lista: &V, anteriores: &[V]) -> Result<Vec<V>, String> {
    static HORA: Lazy<Regex> = Lazy::new(|| Regex::new(r"^([01]\d|2[0-3]):[0-5]\d$").unwrap());
    static ID: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[a-f0-9]{12}$").unwrap());
    let Some(l) = lista.as_array().filter(|l| l.len() <= 20) else { return Err("Até 20 tarefas agendadas.".into()) };
    l.iter().map(|a| {
        let base = valida_pedido(a)?;
        let nome = { let x = fatia(gs(a, &["nome"]).trim(), 80); if x.is_empty() { "Tarefa".to_string() } else { x } };
        let q = a.get("quando").cloned().unwrap_or(obj());
        let quando = if gs(&q, &["tipo"]) == "intervalo" {
            let minutos = n(&q["minutos"]).round();
            if !(30.0..=7.0 * 24.0 * 60.0).contains(&minutos) { return Err(format!("\"{}\": o intervalo precisa ser de pelo menos 30 minutos.", nome)); }
            json!({ "tipo": "intervalo", "minutos": num(minutos) })
        } else {
            if !HORA.is_match(&gs(&q, &["hora"])) { return Err(format!("\"{}\": hora inválida (use HH:MM).", nome)); }
            let mut dias: Vec<i64> = vec![];
            for d in q["dias"].as_array().cloned().unwrap_or_default() { let x = n(&d); if x.fract() == 0.0 && (0.0..=6.0).contains(&x) && !dias.contains(&(x as i64)) { dias.push(x as i64); } }
            if dias.is_empty() { return Err(format!("\"{}\": escolha pelo menos um dia.", nome)); }
            json!({ "tipo": "dias", "hora": q["hora"], "dias": dias })
        };
        let id = if ID.is_match(&s(&a["id"])) { s(&a["id"]) } else { hex_aleatorio(6) };
        let antes = anteriores.iter().find(|x| s(&x["id"]) == id);
        let mut r = json!({ "id": id, "nome": nome });
        for (k, v) in base.as_object().unwrap() { set(&mut r, k, v.clone()); }
        set(&mut r, "quando", quando);
        set(&mut r, "ativo", V::Bool(a["ativo"] != V::Bool(false)));
        set(&mut r, "ultima", antes.map(|x| x["ultima"].clone()).unwrap_or(V::Null));
        set(&mut r, "criado", antes.map(|x| x["criado"].clone()).unwrap_or_else(|| json!(iso_agora())));
        set(&mut r, "perfil", json!(crate::perfis::perfil_em_uso()));
        Ok(r)
    }).collect()
}

static SUBIDA: Lazy<f64> = Lazy::new(agora_ms);
// Venceu? (não roda atrasado: só na janela atual)
fn venceu(a: &V) -> bool {
    use chrono::{Datelike, Timelike};
    if !gt(a, &["ativo"]) { return false; }
    let agora = agora_ms();
    let ultima = if gt(a, &["ultima", "hora"]) { Some(data_ms(&gs(a, &["ultima", "hora"]))) } else { None };
    if gs(a, &["quando", "tipo"]) == "intervalo" {
        let criado = if gt(a, &["criado"]) { data_ms(&gs(a, &["criado"])) } else { agora };
        let base = ultima.unwrap_or(0.0).max(criado).max(*SUBIDA);
        return agora - base >= n(&a["quando"]["minutos"]) * 60000.0;
    }
    let local = chrono::Local::now();
    let dia = local.weekday().num_days_from_sunday() as i64;
    if !a["quando"]["dias"].as_array().map(|d| d.iter().any(|x| n(x) as i64 == dia)).unwrap_or(false) { return false; }
    let hm = gs(a, &["quando", "hora"]);
    let (h, m) = hm.split_once(':').map(|(h, m)| (h.parse::<u32>().unwrap_or(0), m.parse::<u32>().unwrap_or(0))).unwrap_or((0, 0));
    let alvo = local.with_hour(h).and_then(|x| x.with_minute(m)).and_then(|x| x.with_second(0)).and_then(|x| x.with_nanosecond(0)).map(|x| x.timestamp_millis() as f64).unwrap_or(0.0);
    if agora < alvo || agora - alvo > 10.0 * 60000.0 { return false; }
    !matches!(ultima, Some(u) if u >= alvo)
}

// Avisos para a página (a página pergunta "desde quando")
static EVENTOS: Lazy<Mutex<Vec<V>>> = Lazy::new(Default::default);
fn avisa(mut ev: V) { set(&mut ev, "em", num(agora_ms())); let mut e = EVENTOS.lock(); e.push(ev); if e.len() > 50 { e.remove(0); } }
pub fn eventos_desde(desde: f64) -> Vec<V> { EVENTOS.lock().iter().filter(|e| n(&e["em"]) > desde).cloned().collect() }

struct Rodando { id: String, chave: Option<String> }
static RODANDO_AGENDADA: Lazy<Mutex<Option<Rodando>>> = Lazy::new(Default::default);
static PENDENTE_DESDE: Lazy<Mutex<std::collections::HashMap<String, f64>>> = Lazy::new(Default::default);
static EM_CICLO: Lazy<Mutex<()>> = Lazy::new(Default::default);

fn conversa_terminou(chave: &str) -> bool {
    let est = crate::chat::estado();
    let Some(c) = est.iter().find(|x| gs(x, &["chave"]) == chave) else { return true };
    if !gt(c, &["vivo"]) { return true; }
    let st = gs(c, &["status"]);
    st != "rodando" && st != "parando" && c["pendentes"].as_array().map(|p| p.is_empty()).unwrap_or(true) && !crate::chat_processo::agentes_rodando_na(chave)
}
// Cartão de permissão esquecido: depois do prazo, nega com explicação e libera a vez
fn venceu_prazo(chave: &str) -> bool {
    let est = crate::chat::estado();
    let pend: Vec<V> = est.iter().find(|x| gs(x, &["chave"]) == chave).and_then(|c| c["pendentes"].as_array().cloned()).unwrap_or_default();
    let mut m = PENDENTE_DESDE.lock();
    if pend.is_empty() { m.remove(chave); return false; }
    let desde = *m.entry(chave.into()).or_insert_with(agora_ms);
    if agora_ms() - desde < PRAZO_PERMISSAO_MS { return false; }
    m.remove(chave);
    drop(m);
    for p in pend { crate::chat_processo::responder(&gs(&p, &["id"]), &json!({ "decisao": "negar", "mensagem": "Execução automática: ninguém respondeu o pedido de permissão em 3 horas. Pare aqui e resuma o que ficou pendente." })); }
    true
}
// Uso do plano: precisa estar disponível e abaixo de 90% no limite de 5 h para disparar
fn uso_permite() -> bool {
    static SESS: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)sess").unwrap());
    let u = crate::rotas::garante_uso();
    gt(&u, &["disponivel"]) && u["limites"].is_array() && !u["limites"].as_array().unwrap().iter().any(|l| (gs(l, &["grupo"]) == "session" || SESS.is_match(&gs(l, &["nome"]))) && n(&l["percentual"]) >= 90.0)
}
fn dispara(pedido: &V, prefixo: &str, ao_nascer: Box<dyn FnOnce(String) + Send>) -> Result<String, String> {
    let r = crate::chat_processo::enviar(crate::chat_processo::Envio {
        cwd: gs(pedido, &["cwd"]), sessao: None, texto: format!("{}{}", prefixo, gs(pedido, &["texto"])), modelo: gs(pedido, &["modelo"]), esforco: gs(pedido, &["esforco"]), modo: gs(pedido, &["modo"]),
        imagens: vec![], env: None, assinatura: String::new(), remoto: None, ao_criar: Some(Box::new(move |p, sid| ao_nascer(format!("{}/{}", p, sid)))),
    })?;
    Ok(gs(&r, &["chave"]))
}
pub fn roda_agendada(id: &str) -> Result<V, String> {
    if RODANDO_AGENDADA.lock().is_some() { return Err("Outra tarefa agendada está rodando. Tente quando ela terminar.".into()); }
    if crate::reinicio::agendado().is_some() { return Err("O painel vai reiniciar assim que estiver livre: tarefas novas esperam o reinício.".into()); }
    let mut d = nucleo::le_dados();
    let ags = arr_em(&mut d, "agendamentos");
    let Some(a) = ags.iter_mut().find(|x| s(&x["id"]) == id) else { return Err("Tarefa não encontrada.".into()) };
    if !do_perfil(a) { return Err("Esta tarefa é de outro perfil: troque para ele para rodar.".into()); }
    let pedido = valida_pedido(a)?;
    let nome = gs(a, &["nome"]);
    *RODANDO_AGENDADA.lock() = Some(Rodando { id: id.into(), chave: None });
    set(a, "ultima", json!({ "hora": iso_agora(), "sessao": null, "status": "rodando" }));
    nucleo::grava_dados(&d);
    let id2 = id.to_string();
    match dispara(&pedido, &format!("[Tarefa agendada: {}] ", nome), Box::new(move |sessao| {
        let mut d2 = nucleo::le_dados();
        if let Some(x) = arr_em(&mut d2, "agendamentos").iter_mut().find(|y| s(&y["id"]) == id2) { if x["ultima"].is_object() { set(x.get_mut("ultima").unwrap(), "sessao", json!(sessao)); nucleo::grava_dados(&d2); } }
    })) {
        Ok(chave) => { *RODANDO_AGENDADA.lock() = Some(Rodando { id: id.into(), chave: Some(chave) }); }
        Err(e) => {
            *RODANDO_AGENDADA.lock() = None;
            let mut d3 = nucleo::le_dados();
            if let Some(x) = arr_em(&mut d3, "agendamentos").iter_mut().find(|y| s(&y["id"]) == id) { if x["ultima"].is_object() { set(x.get_mut("ultima").unwrap(), "status", json!(format!("erro: {}", e))); nucleo::grava_dados(&d3); } }
            return Err(e);
        }
    }
    avisa(json!({ "tipo": "agendada-comecou", "nome": nome }));
    Ok(json!({ "ok": true }))
}
fn um_ciclo() {
    let dados = nucleo::le_dados();
    // 1) Agendadas: uma por vez
    let atual = RODANDO_AGENDADA.lock().as_ref().map(|r| (r.id.clone(), r.chave.clone()));
    if let Some((id, Some(chave))) = atual {
        let estourou = venceu_prazo(&chave);
        if estourou || conversa_terminou(&chave) {
            let mut d = nucleo::le_dados();
            if let Some(a) = arr_em(&mut d, "agendamentos").iter_mut().find(|x| s(&x["id"]) == id) {
                if a["ultima"].is_object() {
                    set(a.get_mut("ultima").unwrap(), "status", json!(if estourou { "erro: parou esperando permissão" } else { "terminou" }));
                    let ev = json!({ "tipo": "agendada-terminou", "nome": a["nome"], "sessao": a["ultima"]["sessao"] });
                    nucleo::grava_dados(&d); avisa(ev);
                }
            }
            *RODANDO_AGENDADA.lock() = None;
        }
    }
    let pode = crate::reinicio::agendado().is_none() && uso_permite();
    if RODANDO_AGENDADA.lock().is_none() && pode {
        if let Some(a) = dados["agendamentos"].as_array().and_then(|l| l.iter().find(|x| do_perfil(x) && venceu(x) && pasta_conhecida(&gs(x, &["cwd"])))).cloned() {
            let _ = roda_agendada(&s(&a["id"]));
        }
    }
    // 2) Fila: um item por vez
    let fila = dados["fila"].as_array().cloned().unwrap_or_default();
    if let Some(rod) = fila.iter().find(|i| gs(i, &["status"]) == "rodando") {
        let chave = gs(rod, &["chave"]);
        if !chave.is_empty() {
            let estourou = venceu_prazo(&chave);
            if estourou || conversa_terminou(&chave) {
                let mut d = nucleo::le_dados();
                if let Some(it) = arr_em(&mut d, "fila").iter_mut().find(|i| i["id"] == rod["id"]) {
                    set(it, "status", json!(if estourou { "erro" } else { "feito" }));
                    if estourou { set(it, "erro", json!("Parou esperando permissão por 3 h.")); }
                    set(it, "fim", json!(iso_agora()));
                    let ev = json!({ "tipo": "fila-feito", "nome": fatia(&gs(it, &["texto"]), 60), "sessao": it["sessao"] });
                    nucleo::grava_dados(&d); avisa(ev);
                }
            }
        }
        return;
    }
    if tru(&dados["filaPausada"]) || !pode { return; }
    let Some(prox) = fila.iter().find(|i| gs(i, &["status"]) == "esperando" && do_perfil(i)).cloned() else { return };
    let r: Result<(), String> = (|| {
        let pedido = valida_pedido(&prox)?;
        let mut d = nucleo::le_dados();
        if let Some(it) = arr_em(&mut d, "fila").iter_mut().find(|i| i["id"] == prox["id"]) { set(it, "status", json!("rodando")); set(it, "inicio", json!(iso_agora())); }
        nucleo::grava_dados(&d);
        let id = prox["id"].clone();
        let id2 = id.clone();
        let chave = dispara(&pedido, "[Fila do painel] ", Box::new(move |sessao| { let mut d2 = nucleo::le_dados(); if let Some(x) = arr_em(&mut d2, "fila").iter_mut().find(|i| i["id"] == id2) { set(x, "sessao", json!(sessao)); nucleo::grava_dados(&d2); } }))?;
        let mut d3 = nucleo::le_dados();
        if let Some(x) = arr_em(&mut d3, "fila").iter_mut().find(|i| i["id"] == id) { set(x, "chave", json!(chave)); nucleo::grava_dados(&d3); }
        Ok(())
    })();
    if let Err(e) = r {
        let mut d = nucleo::le_dados();
        if let Some(it) = arr_em(&mut d, "fila").iter_mut().find(|i| i["id"] == prox["id"]) { set(it, "status", json!("erro")); set(it, "erro", json!(e)); nucleo::grava_dados(&d); }
    }
}
// Um ciclo por vez (o anterior pode demorar: leitura do uso do plano, início de conversa)
pub fn ciclo() { let Some(_g) = EM_CICLO.try_lock() else { return }; um_ciclo(); }
pub fn inicia() {
    // Ao subir: o que estava "rodando" antes do reinício não está mais (senão a fila trava)
    let mut d = nucleo::le_dados();
    let mut mudou = false;
    for i in arr_em(&mut d, "fila").iter_mut() { if gs(i, &["status"]) == "rodando" { set(i, "status", json!("erro")); set(i, "erro", json!("Interrompido: o painel reiniciou durante a execução.")); mudou = true; } }
    for a in arr_em(&mut d, "agendamentos").iter_mut() { if gs(a, &["ultima", "status"]) == "rodando" { set(a.get_mut("ultima").unwrap(), "status", json!("interrompida (o painel reiniciou)")); mudou = true; } }
    if mudou { nucleo::grava_dados(&d); }
    Lazy::force(&SUBIDA);
    std::thread::spawn(|| loop { std::thread::sleep(std::time::Duration::from_secs(30)); ciclo(); });
}
