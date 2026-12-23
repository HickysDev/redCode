// Reinício seguro e troca de perfil (server.js agendaReinicio): espera conversas e terminais fecharem e então o app se
// reabre (o que no Electron era sair com o código 75 para o lançador subir de novo). O prazo só avisa: nunca mata nada.
use crate::js::*;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde_json::{json, Value as V};

struct Estado { agendado: Option<String>, perfil_pendente: Option<String>, por_perfil: bool, encerrar: bool, geracao: u64 }
static ESTADO: Lazy<Mutex<Estado>> = Lazy::new(|| Mutex::new(Estado { agendado: None, perfil_pendente: None, por_perfil: false, encerrar: false, geracao: 0 }));
static INICIO: Lazy<f64> = Lazy::new(agora_ms);
// O app (casca) diz o que fazer na hora: true = só encerrar (outro Red Code assume), false = reabrir
pub static AO_REINICIAR: once_cell::sync::OnceCell<Box<dyn Fn(bool) + Send + Sync>> = once_cell::sync::OnceCell::new();

pub fn agendado() -> Option<String> { ESTADO.lock().agendado.clone() }
pub fn perfil_pendente() -> Option<String> { ESTADO.lock().perfil_pendente.clone() }
pub fn pedido_de_codigo() { ESTADO.lock().por_perfil = false; }
pub fn troca_perfil(id: &str) {
    let mut e = ESTADO.lock();
    e.perfil_pendente = Some(id.into());
    let ja = e.agendado.is_some();
    if !ja { e.por_perfil = true; }
    drop(e);
    if !ja { agenda(false); }
}
// Cancela a troca de perfil; o reinício só é cancelado se foi a troca que o pediu
pub fn cancela_troca_perfil() {
    let mut e = ESTADO.lock();
    e.perfil_pendente = None;
    if e.por_perfil && !e.encerrar { e.agendado = None; e.geracao += 1; }
    e.por_perfil = false;
}
pub fn agenda(encerrar: bool) {
    let geracao = {
        let mut e = ESTADO.lock();
        if encerrar { e.encerrar = true; }
        if e.agendado.is_some() { return; }
        e.agendado = Some(iso_agora());
        e.geracao += 1;
        e.geracao
    };
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(1));
        let inicio = agora_ms();
        let mut avisou = false;
        loop {
            if ESTADO.lock().geracao != geracao || ESTADO.lock().agendado.is_none() { return; }
            crate::chat_processo::fecha_ociosas(0.0);
            let vivas = crate::chat::estado().iter().filter(|c| gt(c, &["vivo"]) || ["rodando", "parando"].contains(&gs(c, &["status"]).as_str())).count();
            if vivas == 0 && crate::terminal::quantos() == 0 { break; }
            if !avisou && agora_ms() - inicio > 30.0 * 60.0 * 1000.0 { avisou = true; crate::log::linha("reinício esperando há 30 min: há conversa ou terminal aberto (nada é fechado à força)"); }
            std::thread::sleep(std::time::Duration::from_secs(5));
        }
        let (pendente, encerrar) = { let e = ESTADO.lock(); (e.perfil_pendente.clone(), e.encerrar) };
        match pendente {
            Some(p) => { crate::log::linha(&format!("Trocando para o perfil {}", p)); if !crate::perfis_acoes::grava_ativo(&p) { crate::log::linha("Perfil pendente sumiu; continua o atual"); } }
            None => crate::log::linha("Reiniciando para carregar o código novo"),
        }
        match AO_REINICIAR.get() { Some(f) => f(encerrar), None => std::process::exit(if encerrar { 0 } else { 75 }) }
    });
}
pub fn versao_servidor() -> V {
    let e = ESTADO.lock();
    json!({
        "versaoApp": crate::config::versao(), "vigiados": [], "perfil": crate::perfis_acoes::perfil_info(None),
        "perfilPendente": e.perfil_pendente.as_deref().map(|p| crate::perfis_acoes::perfil_info(Some(p))).unwrap_or(V::Null),
        "encerrar": e.encerrar, "terminais": crate::terminal::quantos(), "comLancador": true, "pastaDados": crate::config::pasta_dados(),
        "desatualizado": false, "iniciado": iso(*INICIO), "alterado": iso(*INICIO), "reinicioAgendado": e.agendado,
    })
}
pub fn marca_inicio() { Lazy::force(&INICIO); }
