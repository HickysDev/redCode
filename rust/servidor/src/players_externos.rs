// Players externos (players-externos.js + ytm-desktop.js): hoje o YouTube Music Desktop pelo Companion Server
// (http://127.0.0.1:9863), entregue ao vídeo no canto como mais uma aba (aba = -9863)
use crate::js::*;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde_json::{json, Value as V};

const BASE: &str = "http://127.0.0.1:9863";
const ABA: i64 = -9863;
struct Ytm { token: String, ultimo_id: String, pareando_ate: f64, ultimo_erro: String, aviso: String, respondeu_em: f64, ligado: bool, rodada: u64 }
static YTM: Lazy<Mutex<Ytm>> = Lazy::new(|| Mutex::new(Ytm { token: String::new(), ultimo_id: String::new(), pareando_ate: 0.0, ultimo_erro: String::new(), aviso: String::new(), respondeu_em: 0.0, ligado: false, rodada: 0 }));
static LIGADOS: Lazy<Mutex<Obj>> = Lazy::new(Default::default);
fn arquivo() -> String { join(&crate::config::pasta_dados(), "players-externos.json") }
fn arquivo_token() -> String { join(&crate::config::pasta_dados(), "ytm-desktop.json") }
fn salva() { let _ = std::fs::write(arquivo(), serde_json::to_string_pretty(&json!({ "ligados": V::Object(LIGADOS.lock().clone()) })).unwrap()); }

pub fn configura() {
    YTM.lock().token = std::fs::read_to_string(arquivo_token()).ok().and_then(|t| parse(&t)).map(|j| gs(&j, &["token"])).unwrap_or_default();
    match std::fs::read_to_string(arquivo()).ok().and_then(|t| parse(&t)) {
        Some(j) => *LIGADOS.lock() = j["ligados"].as_object().cloned().unwrap_or_default(),
        None => { let par = !YTM.lock().token.is_empty(); LIGADOS.lock().insert("ytm-desktop".into(), V::Bool(par)); salva(); }
    }
    if LIGADOS.lock().get("ytm-desktop").map(tru).unwrap_or(false) { liga(); }
}
fn estado_ytm() -> V { let y = YTM.lock(); json!({ "ligado": y.ligado, "aberto": y.ligado && agora_ms() - y.respondeu_em < 15000.0, "pareado": !y.token.is_empty(), "aviso": y.aviso }) }
fn descreve() -> V {
    let mut v = json!({ "id": "ytm-desktop", "nome": "YouTube Music Desktop", "descricao": "Música e vídeo no canto vindos do app de desktop do YouTube Music.", "site": "https://ytmdesktop.app",
        "passos": ["Abra o YouTube Music Desktop e vá em Settings › Integrations.", "Ligue \"Companion server\".", "Ligue \"Enable companion authorization\" (só para parear; o app desliga sozinho depois).", "Clique em Ativar aqui e aprove o pedido do Red Code que aparece no app."] });
    for (k, x) in estado_ytm().as_object().unwrap() { set(&mut v, k, x.clone()); }
    set(&mut v, "ligado", V::Bool(LIGADOS.lock().get("ytm-desktop").map(tru).unwrap_or(false)));
    v
}
pub fn lista() -> V { json!([descreve()]) }
pub fn avisos() -> V { let e = estado_ytm(); if LIGADOS.lock().get("ytm-desktop").map(tru).unwrap_or(false) && gt(&e, &["aviso"]) { json!([format!("YouTube Music Desktop: {}", gs(&e, &["aviso"]))]) } else { json!([]) } }
pub fn executa(id: &str, acao: &str) -> Result<V, String> {
    if id != "ytm-desktop" { return Err("Integração não encontrada.".into()); }
    match acao { "ligar" => { LIGADOS.lock().insert(id.into(), V::Bool(true)); liga(); } "desligar" => { LIGADOS.lock().insert(id.into(), V::Bool(false)); desliga(); } _ => return Err("Ação inválida.".into()) }
    salva();
    Ok(descreve())
}
fn loga(m: &str) { let mut y = YTM.lock(); if y.ultimo_erro != m { y.ultimo_erro = m.into(); drop(y); crate::log::linha(&format!("ytm desktop: {}", m)); } }
fn liga() {
    let rodada = { let mut y = YTM.lock(); if y.ligado { return; } y.ligado = true; y.pareando_ate = 0.0; y.rodada += 1; y.rodada };
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(500));
        loop {
            if !vale(rodada) { return; }
            let espera = match passo(rodada) { Ok(ms) => ms, Err(_) => { some(); YTM.lock().aviso.clear(); loga("sem resposta na porta 9863: YTM Desktop fechado ou Companion server desligado"); 5000 } };
            std::thread::sleep(std::time::Duration::from_millis(espera));
        }
    });
}
fn desliga() { let mut y = YTM.lock(); y.ligado = false; y.rodada += 1; y.aviso.clear(); drop(y); some(); }
fn vale(r: u64) -> bool { let y = YTM.lock(); y.ligado && y.rodada == r }
fn some() { let id = std::mem::take(&mut YTM.lock().ultimo_id); if !id.is_empty() { crate::video::recebe(json!({ "aba": ABA, "fim": true })); } }
fn pede(metodo: &str, rota: &str, corpo: Option<V>, prazo: u64) -> Result<(u16, V), String> {
    let token = YTM.lock().token.clone();
    let mut r = ureq::request(metodo, &format!("{}{}", BASE, rota)).timeout(std::time::Duration::from_millis(prazo)).set("Content-Type", "application/json");
    if !token.is_empty() { r = r.set("Authorization", &token); }
    let resp = match corpo { Some(c) => r.send_string(&c.to_string()), None => r.call() };
    let (st, txt) = match resp { Ok(x) => (x.status(), x.into_string().unwrap_or_default()), Err(ureq::Error::Status(c, x)) => (c, x.into_string().unwrap_or_default()), Err(e) => return Err(e.to_string()) };
    YTM.lock().respondeu_em = agora_ms();
    Ok((st, parse(&txt).unwrap_or(V::Null)))
}
fn pareia(rodada: u64) -> Result<u64, String> {
    if agora_ms() < YTM.lock().pareando_ate { return Ok(15000); }
    let (st, d) = pede("POST", "/api/v1/auth/requestcode", Some(json!({ "appId": "redcode_painel", "appName": "Red Code", "appVersion": "1.0.0" })), 3000)?;
    if !vale(rodada) { return Ok(15000); }
    let aviso = |t: &str| { YTM.lock().aviso = t.into(); loga(t); };
    if st == 403 { aviso("ligue \"Enable companion authorization\" no app (Settings › Integrations) para parear"); return Ok(15000); }
    if st != 200 || !gt(&d, &["code"]) { aviso(&format!("o app recusou o pareamento ({})", st)); return Ok(30000); }
    aviso(&format!("aprove o Red Code no YouTube Music Desktop (código {})", s(&d["code"])));
    let t = pede("POST", "/api/v1/auth/request", Some(json!({ "appId": "redcode_painel", "code": d["code"] })), 60000).unwrap_or((0, V::Null));
    if !vale(rodada) { return Ok(15000); }
    if t.0 != 200 || !gt(&t.1, &["token"]) { YTM.lock().pareando_ate = agora_ms() + 10.0 * 60e3; aviso("pareamento não aprovado; tento de novo em 10 min"); return Ok(15000); }
    let tok = s(&t.1["token"]);
    YTM.lock().token = tok.clone();
    let _ = std::fs::write(arquivo_token(), json!({ "token": tok }).to_string());
    YTM.lock().aviso.clear();
    loga("pareado");
    Ok(500)
}
fn entrega(st: &V) {
    let v = &st["video"]; let p = &st["player"];
    if !crate::transcript::js_str(&v["id"]).is_empty() && regex::Regex::new(r"^[\w-]{11}$").unwrap().is_match(&s(&v["id"])) {
        let fila = p["queue"]["items"].as_array().cloned().unwrap_or_default();
        let i = if tru(&p["queue"]) { n(&p["queue"]["selectedItemIndex"]) as i64 } else { -1 };
        let proximos: Vec<String> = if i >= 0 { fila.iter().skip(i as usize + 1).take(4).map(|x| s(&x["videoId"])).filter(|x| x.len() == 11).collect() } else { vec![] };
        YTM.lock().ultimo_id = s(&v["id"]);
        let titulo: Vec<String> = [s(&v["title"]), s(&v["author"])].into_iter().filter(|x| !x.is_empty()).collect();
        crate::video::recebe(json!({
            "aba": ABA, "id": v["id"], "tempo": n(&p["videoProgress"]), "duracao": n(&v["durationSeconds"]), "pausado": n(&p["trackState"]) != 1.0, "esperando": n(&p["trackState"]) == 2.0,
            "anuncio": tru(&p["adPlaying"]), "taxa": 1, "titulo": titulo.join(" - "), "site": "YouTube Music Desktop",
            "modo": if n(&v["videoType"]) == 0.0 && v["videoType"].is_number() { "ATV_PREFERRED" } else { "OMV_PREFERRED" }, "proximos": proximos, "quando": num(agora_ms()),
        }));
    } else { some(); }
}
fn passo(rodada: u64) -> Result<u64, String> {
    if YTM.lock().token.is_empty() { return pareia(rodada); }
    let (st, d) = pede("GET", "/api/v1/state", None, 3000)?;
    if !vale(rodada) { return Ok(5000); }
    if st == 401 || st == 403 { YTM.lock().token.clear(); let _ = std::fs::remove_file(arquivo_token()); loga("token recusado, pareando de novo"); some(); return Ok(2000); }
    if st == 429 { return Ok(2000); }
    if st != 200 { loga(&format!("estado respondeu {}", st)); return Ok(5000); }
    { let mut y = YTM.lock(); y.ultimo_erro.clear(); y.aviso.clear(); }
    entrega(&d);
    Ok(1000)
}
