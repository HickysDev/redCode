// Vídeo no canto (video-navegador.js + video-nativo.js + ytm-desktop.js): três fontes avisam qual vídeo do YouTube toca
// e em que segundo, e a página toca uma cópia muda dele (player do YouTube ou o endereço direto, pelo yt-dlp)
use crate::js::*;
use crate::ps_vivo::Leitor;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use regex::Regex;
use serde_json::{json, Value as V};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

static ID_VIDEO: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[\w-]{11}$").unwrap());
const EXTENSAO_MANDA_MS: f64 = 15000.0;
struct Abas { abas: indexmap::IndexMap<String, V>, sumidas: HashMap<String, V>, ultimo_aviso_extensao: f64 }
static ABAS: Lazy<Mutex<Abas>> = Lazy::new(|| Mutex::new(Abas { abas: indexmap::IndexMap::new(), sumidas: HashMap::new(), ultimo_aviso_extensao: 0.0 }));

pub fn recebe(c: V) {
    let num_aba = n(&c["aba"]);
    if !c["aba"].is_number() && !c["aba"].is_string() { return; }
    let fonte = { let f = gs(&c, &["fonte"]); if ["extensao", "nativo", "ytm"].contains(&f.as_str()) { f } else if num_aba == -9863.0 { "ytm".into() } else { "nativo".into() } };
    let mut a = ABAS.lock();
    if fonte == "extensao" { a.ultimo_aviso_extensao = agora_ms(); }
    let aba = format!("{}:{}", fonte, num_str(num_aba));
    if gt(&c, &["fim"]) { if let Some(x) = a.abas.shift_remove(&aba) { let mut y = x; set(&mut y, "sumiuEm", num(agora_ms())); a.sumidas.insert(aba, y); } return; }
    let id = gs(&c, &["id"]);
    if !id.is_empty() && !ID_VIDEO.is_match(&id) { return; }
    let sumida = a.sumidas.remove(&aba);
    let antes = a.abas.get(&aba).cloned().or_else(|| sumida.filter(|x| agora_ms() - n(&x["sumiuEm"]) < 30000.0));
    let tem_ytdlp = caminho_ytdlp().is_some();
    if !id.is_empty() && antes.as_ref().map(|x| gs(x, &["id"]) != id).unwrap_or(true) && tem_ytdlp { let i = id.clone(); std::thread::spawn(move || { let _ = url_do_video(&i); }); }
    if tem_ytdlp { if let Some(p) = c["proximos"].as_array() { for x in p.iter().take(4) { let x = s(x); if ID_VIDEO.is_match(&x) { busca_antes(&x); } } } }
    let num_ = |v: &V, max: f64| { let x = n(v); if v.is_number() && (0.0..=max).contains(&x) { x } else if v.is_string() && (0.0..=max).contains(&x) { x } else { 0.0 } };
    let agora = agora_ms();
    let recebido = if n(&c["quando"]) > 0.0 && (agora - n(&c["quando"])).abs() < 5000.0 { agora.min(n(&c["quando"])) } else { agora };
    let tempo = num_(&c["tempo"], 1e7);
    let pausado = tru(&c["pausado"]);
    let esperado = antes.as_ref().map(|x| n(&x["tempo"]) + if tru(&x["pausado"]) { 0.0 } else { (recebido - n(&x["recebidoEm"])) / 1000.0 * n(&x["taxa"]) }).unwrap_or(0.0);
    let mudou = antes.as_ref().map(|x| gs(x, &["id"]) != id || tru(&x["pausado"]) != pausado || (tempo - esperado).abs() > 3.0).unwrap_or(true);
    let taxa = { let t = num_(&c["taxa"], 16.0); if t == 0.0 { 1.0 } else { t } };
    let novo = json!({
        "aba": num(num_aba), "fonte": fonte, "id": id, "tempo": tr_num(tempo), "duracao": tr_num(num_(&c["duracao"], 1e7)), "pausado": pausado, "taxa": tr_num(taxa),
        "titulo": fatia(&gs(&c, &["titulo"]), 300), "site": fatia(&gs(&c, &["site"]), 60), "modo": fatia(&gs(&c, &["modo"]), 40),
        "anuncio": tru(&c["anuncio"]), "esperando": tru(&c["esperando"]), "folga": tr_num(num_(&c["folga"], 2.0)),
        "proximos": c["proximos"].as_array().map(|p| p.iter().take(4).map(|x| json!(s(x))).collect::<Vec<_>>()).unwrap_or_default(),
        "recebidoEm": num(recebido), "mudouEm": if mudou { num(recebido) } else { antes.map(|x| x["mudouEm"].clone()).unwrap_or(V::Null) },
    });
    a.abas.insert(aba, novo);
}
fn tr_num(f: f64) -> V { crate::transcript::num_f(f) }
// O vídeo a mostrar: o que começou a tocar por último; sem nenhum tocando, o que mudou de estado por último
pub fn atual() -> V {
    let agora = agora_ms();
    let mut a = ABAS.lock();
    a.abas.retain(|_, e| agora - n(&e["recebidoEm"]) <= 6.0 * 3600e3);
    a.sumidas.retain(|_, e| agora - n(&e["sumiuEm"]) <= 30000.0);
    let manda = agora - a.ultimo_aviso_extensao < EXTENSAO_MANDA_MS;
    let lista: Vec<V> = a.abas.values().filter(|e| gt(e, &["id"]) && !(manda && gs(e, &["fonte"]) == "nativo")).cloned().collect();
    let mut tocando: Vec<V> = lista.iter().filter(|e| !tru(&e["pausado"]) && agora - n(&e["recebidoEm"]) < 15000.0).cloned().collect();
    let ord = |v: &mut Vec<V>| v.sort_by(|x, y| n(&y["mudouEm"]).partial_cmp(&n(&x["mudouEm"])).unwrap());
    ord(&mut tocando);
    let mut l2 = lista.clone(); ord(&mut l2);
    let escolhido = tocando.into_iter().next().or_else(|| l2.into_iter().next());
    let ext = a.ultimo_aviso_extensao > 0.0 && agora - a.ultimo_aviso_extensao < 24.0 * 3600e3;
    drop(a);
    let video = escolhido.map(|mut e| { let pronta = CACHE_URLS.lock().get(&gs(&e, &["id"])).map(|c| agora - c.1 < 3.0 * 3600e3).unwrap_or(false); set(&mut e, "urlPronta", V::Bool(pronta)); e }).unwrap_or(V::Null);
    json!({ "agora": num(agora), "video": video, "extensao": ext })
}
pub fn extensao_ativa() -> bool { agora_ms() - ABAS.lock().ultimo_aviso_extensao < 30000.0 }
pub fn estado_para_pagina() -> V {
    if !extensao_ativa() { nativo_usado(); }
    let mut v = atual();
    set(&mut v, "ytdlp", V::Bool(caminho_ytdlp().is_some()));
    set(&mut v, "avisosPlayers", crate::players_externos::avisos());
    set(&mut v, "pastaExtensao", pasta_extensao().map(V::String).unwrap_or(V::Null));
    set(&mut v, "navegadores", navegadores());
    v
}

// ---------- yt-dlp ----------
fn pasta_bin() -> String { join(&crate::config::pasta_dados(), "bin") }
pub fn caminho_ytdlp() -> Option<String> { let c = join(&pasta_bin(), "yt-dlp.exe"); if std::path::Path::new(&c).exists() { Some(c) } else { None } }
static CACHE_URLS: Lazy<Mutex<indexmap::IndexMap<String, (String, f64)>>> = Lazy::new(Default::default);
static EM_CURSO: Lazy<Mutex<HashSet<String>>> = Lazy::new(Default::default);
static FILA_ANTES: Lazy<Mutex<(Vec<String>, HashSet<String>)>> = Lazy::new(Default::default);
fn busca_antes(id: &str) {
    let mut f = FILA_ANTES.lock();
    if CACHE_URLS.lock().get(id).map(|c| agora_ms() - c.1 < 3.0 * 3600e3).unwrap_or(false) || f.1.contains(id) || f.0.iter().any(|x| x == id) { return; }
    f.0.push(id.into());
    if f.0.len() > 8 { f.0.remove(0); }
    if f.1.len() < 2 { drop(f); proxima_busca(); }
}
fn proxima_busca() {
    let id = { let mut f = FILA_ANTES.lock(); if f.0.is_empty() { return; } let id = f.0.remove(0); f.1.insert(id.clone()); id };
    std::thread::spawn(move || { let _ = url_do_video(&id); FILA_ANTES.lock().1.remove(&id); proxima_busca(); });
}
pub fn url_do_video(id: &str) -> Result<String, (String, String)> {
    if !ID_VIDEO.is_match(id) { return Err(("falhou".into(), "Vídeo inválido.".into())); }
    if let Some(c) = CACHE_URLS.lock().get(id) { if agora_ms() - c.1 < 3.0 * 3600e3 { return Ok(c.0.clone()); } }
    let exe = caminho_ytdlp().ok_or(("sem-ytdlp".to_string(), "O yt-dlp não está instalado.".to_string()))?;
    // Quem pede o mesmo id espera a mesma busca
    loop { if EM_CURSO.lock().insert(id.into()) { break; } std::thread::sleep(std::time::Duration::from_millis(200)); if let Some(c) = CACHE_URLS.lock().get(id) { return Ok(c.0.clone()); } }
    let r = (|| {
        let o = crate::processo::roda(&exe, &["-g", "--no-playlist", "--no-warnings", "-f", "bv*[height<=720]/b[height<=720]/bv*/b", &format!("https://www.youtube.com/watch?v={}", id)], 45000);
        let saida = o.as_ref().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
        match saida.lines().find(|l| l.starts_with("http://") || l.starts_with("https://")) {
            Some(u) => { let mut c = CACHE_URLS.lock(); c.insert(id.into(), (u.to_string(), agora_ms())); if c.len() > 50 { c.shift_remove_index(0); } Ok(u.to_string()) }
            None => { let e = o.map(|o| String::from_utf8_lossy(&o.stderr).trim().lines().last().unwrap_or("").to_string()).unwrap_or_default(); Err(("falhou".into(), format!("O yt-dlp não conseguiu o vídeo: {}", fatia(&e, 200)))) }
        }
    })();
    EM_CURSO.lock().remove(id);
    r
}
// Baixa o yt-dlp oficial (GitHub do projeto). Só quando a pessoa clica em instalar
pub fn instala_ytdlp() -> Result<String, String> {
    let _ = std::fs::create_dir_all(pasta_bin());
    let r = ureq::get("https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe").timeout(std::time::Duration::from_secs(180)).call().map_err(|e| format!("Não deu para baixar o yt-dlp ({}).", e))?;
    let mut b = vec![];
    std::io::Read::read_to_end(&mut r.into_reader(), &mut b).map_err(|e| e.to_string())?;
    let destino = join(&pasta_bin(), "yt-dlp.exe");
    std::fs::write(format!("{}.novo", destino), &b).map_err(|e| e.to_string())?;
    std::fs::rename(format!("{}.novo", destino), &destino).map_err(|e| e.to_string())?;
    Ok(destino)
}

// ---------- Extensão do navegador ----------
// Pasta fixa da extensão (a do programa troca a cada versão): o navegador aponta para esta
static PASTA_EXT: Lazy<Option<String>> = Lazy::new(|| {
    let de = crate::estaticos::caminho("extensao")?;
    let para = join(&crate::config::pasta_dados(), "extensao-navegador");
    if crate::config::pasta_fonte().map(|f| resolve(".", &f).to_lowercase() == resolve(".", &crate::config::pasta_dados()).to_lowercase()).unwrap_or(false) { return Some(de); }
    let _ = std::fs::create_dir_all(&para);
    for e in std::fs::read_dir(&de).ok()?.flatten() {
        let b = join(&para, &e.file_name().to_string_lossy());
        let novo = std::fs::read(e.path()).ok()?;
        if std::fs::read(&b).ok().as_ref() != Some(&novo) { let _ = std::fs::write(&b, &novo); }
    }
    Some(para)
});
pub fn pasta_extensao() -> Option<String> { PASTA_EXT.clone() }
const NAVEGADORES: &[(&str, &str, &str, bool)] = &[("brave", "Brave", r"BraveSoftware\Brave-Browser\Application\brave.exe", true), ("edge", "Microsoft Edge", r"Microsoft\Edge\Application\msedge.exe", true), ("chrome", "Google Chrome", r"Google\Chrome\Application\chrome.exe", false)];
fn acha_exe(rel: &str) -> Option<String> {
    for k in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] { if let Ok(r) = std::env::var(k) { let c = join(&r, rel); if std::path::Path::new(&c).exists() { return Some(c); } } }
    None
}
pub fn navegadores() -> V { V::Array(NAVEGADORES.iter().filter(|n| acha_exe(n.2).is_some()).map(|n| json!({ "id": n.0, "nome": n.1, "suporta": n.3, "instalado": true })).collect()) }
pub fn instala_extensao(id: &str, reiniciar: bool) -> Result<V, String> {
    let n_ = NAVEGADORES.iter().find(|x| x.0 == id && x.3).ok_or("Navegador não encontrado.")?;
    let exe = acha_exe(n_.2).ok_or("Navegador não encontrado.")?;
    let pasta = pasta_extensao().ok_or("Pasta da extensão não encontrada.")?;
    let script = crate::estaticos::caminho("instala-extensao.ps1").ok_or("Instalador não encontrado.")?;
    let backup = join(&crate::config::pasta_dados(), "backup-atalhos-navegador");
    let mut args = vec!["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", &script, "-Exe", &exe, "-Extensao", &pasta, "-Backup", &backup];
    if reiniciar { args.push("-Reiniciar"); }
    let o = crate::processo::roda("powershell.exe", &args, 60000).ok_or("Não deu para instalar.")?;
    let ult = String::from_utf8_lossy(&o.stdout).trim().lines().last().unwrap_or("").to_string();
    let r = parse(&ult).ok_or("Resposta estranha do instalador.")?;
    if gt(&r, &["erro"]) { return Err(gs(&r, &["erro"])); }
    let mut v = json!({ "navegador": n_.1 });
    for (k, x) in r.as_object().unwrap() { set(&mut v, k, x.clone()); }
    Ok(v)
}

// ---------- Leitura nativa (aba selecionada de cada navegador pela mídia do Windows) ----------
static APP_NAVEGADOR: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)(^|\.)(chrome|msedge|brave|opera|vivaldi|firefox|arc|yandex|chromium|zen|librewolf|waterfox|floorp)(\.|$)|308046B0AF4A39CB|TheBrowserCompany").unwrap());
pub fn eh_navegador(app: &str) -> bool { APP_NAVEGADOR.is_match(app) }
static ABAS_VISTAS: Lazy<Mutex<HashSet<i64>>> = Lazy::new(Default::default);
fn entrega(videos: &[V]) {
    let agora: HashSet<i64> = videos.iter().map(|v| n(&v["aba"]) as i64).collect();
    for v in videos { recebe(v.clone()); }
    let antes = std::mem::replace(&mut *ABAS_VISTAS.lock(), agora.clone());
    for aba in antes { if !agora.contains(&aba) { recebe(json!({ "aba": aba, "fim": true })); } }
}
static NATIVO: Lazy<Arc<Leitor>> = Lazy::new(|| Leitor::novo("video-navegador.ps1", Box::new(|o: V| { if let Some(v) = o["videos"].as_array() { entrega(v); } }), Box::new(|| entrega(&[]))));
pub fn nativo_usado() { NATIVO.usado(); }
