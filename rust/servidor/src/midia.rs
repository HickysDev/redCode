// Player do rodapé (midia.js): o que está tocando no Windows pelos controles de mídia do sistema (midia.ps1)
use crate::js::*;
use crate::ps_vivo::Leitor;
use once_cell::sync::Lazy;
use parking_lot::{Condvar, Mutex};
use serde_json::{json, Value as V};
use std::sync::Arc;

struct Estado { atual: V, versao: u64, capa: Option<Vec<u8>>, versao_capa: u64, ultimo_erro: String }
static ESTADO: Lazy<(Mutex<Estado>, Condvar)> = Lazy::new(|| (Mutex::new(Estado { atual: json!({ "nada": true, "versao": 0 }), versao: 0, capa: None, versao_capa: 0, ultimo_erro: String::new() }), Condvar::new()));
fn muda(mut novo: V) {
    let (m, c) = &*ESTADO;
    let mut e = m.lock();
    e.versao += 1;
    set(&mut novo, "versao", V::from(e.versao));
    e.atual = novo;
    c.notify_all();
}
static LEITOR: Lazy<Arc<Leitor>> = Lazy::new(|| Leitor::novo("midia.ps1", Box::new(|mut o: V| {
    {
        let mut e = ESTADO.0.lock();
        let erro = gs(&o, &["erro"]);
        if !erro.is_empty() && erro != e.ultimo_erro { crate::log::linha(&format!("player: {}", if erro == "servico" { "o serviço de mídia do Windows não respondeu (reiniciar o Windows Explorer costuma resolver)".to_string() } else { erro.clone() })); }
        e.ultimo_erro = erro;
        if let Some(c) = o.get("capa").and_then(|c| c.as_str()) {
            use base64::Engine;
            e.capa = if c.is_empty() { None } else { base64::engine::general_purpose::STANDARD.decode(c).ok() };
            e.versao_capa += 1;
        }
        let vc = if e.capa.is_some() { e.versao_capa } else { 0 };
        o.as_object_mut().map(|x| x.shift_remove("capa"));
        set(&mut o, "capa", V::from(vc));
        set(&mut o, "lidoEm", num(agora_ms()));
    }
    muda(o);
}), Box::new(|| muda(json!({ "nada": true })))));

pub fn le() -> V { LEITOR.usado(); ESTADO.0.lock().atual.clone() }
// Responde quando o estado mudar desde a versão que a tela tem (ou ao fim do prazo, com o mesmo estado)
pub fn espera(versao_tela: &str, prazo_ms: u64) -> V {
    LEITOR.usado();
    let (m, c) = &*ESTADO;
    let mut e = m.lock();
    if versao_tela.parse::<u64>().ok() == Some(e.versao) { c.wait_for(&mut e, std::time::Duration::from_millis(prazo_ms)); }
    e.atual.clone()
}
pub fn comando(acao: &str, segundos: f64) -> Result<(), String> {
    let linha = if acao == "posicao" { if !segundos.is_finite() || segundos < 0.0 { return Err("Posição inválida.".into()); } format!("posicao {:.1}", segundos) }
        else if ["alternar", "proxima", "anterior"].contains(&acao) { acao.to_string() } else { return Err("Comando de mídia inválido.".into()) };
    LEITOR.usado();
    if !LEITOR.ligado() || !LEITOR.escreve(&linha) { return Err("O player do Windows não está disponível agora.".into()); }
    Ok(())
}
pub fn capa_atual() -> Option<Vec<u8>> { ESTADO.0.lock().capa.clone() }
