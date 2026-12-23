// Extensões do VS Code (.vsix) no Red Code (extensoes.js): cada uma roda num processo Node próprio (extensoes-host.js,
// com o "vscode" de mentira do extensoes-vscode.js), falando JSON por linha no stdin/stdout (REDCODE_IPC_STDIO=1).
// É a única parte que precisa de JS: usa o node.exe do sistema ou baixa o Node portátil oficial (sha256 conferido).
use crate::http::*;
use crate::js::*;
use once_cell::sync::Lazy;
use parking_lot::{Condvar, Mutex};
use regex::Regex;
use serde_json::{json, Value as V};
use std::collections::HashMap;
use std::io::{BufRead, Read, Write};
use std::sync::mpsc::{channel, Sender};

static ID_VALIDO: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[a-z0-9][a-z0-9-]*\.[a-z0-9][a-z0-9-]*$").unwrap());
const MARCA: &str = "\u{1}RC\u{1}";

struct Host {
    stdin: Option<std::process::ChildStdin>, pid: u32, status: String, erro: String, html: indexmap::IndexMap<String, (String, u64)>,
    badges: Obj, logs: Vec<V>, pedidos: HashMap<u64, Sender<Result<V, String>>>, intencional: bool, geracao: u64,
}
struct Pendente { ext_id: String, tipo: String, dados: V, id_pedido: u64 }
struct Estado { hosts: HashMap<String, Host>, pendentes: indexmap::IndexMap<String, Pendente>, instalacoes: HashMap<String, (Vec<u8>, V, f64)>, proximo: u64, versao: u64, eventos: Vec<V> }
static ESTADO: Lazy<(Mutex<Estado>, Condvar)> = Lazy::new(|| (Mutex::new(Estado { hosts: HashMap::new(), pendentes: indexmap::IndexMap::new(), instalacoes: HashMap::new(), proximo: 1, versao: 0, eventos: vec![] }), Condvar::new()));

fn emite_em(e: &mut Estado, mut ev: V) { e.versao += 1; set(&mut ev, "n", V::from(e.versao)); let mut o = json!({ "n": e.versao }); for (k, v) in ev.as_object().unwrap() { if k != "n" { set(&mut o, k, v.clone()); } } e.eventos.push(o); if e.eventos.len() > 400 { e.eventos.remove(0); } ESTADO.1.notify_all(); }
fn emite(ev: V) { emite_em(&mut ESTADO.0.lock(), ev); }
pub fn espera(desde: &str, prazo: u64) -> V {
    let desde: u64 = desde.parse().unwrap_or(0);
    let mut e = ESTADO.0.lock();
    if e.versao == desde { ESTADO.1.wait_for(&mut e, std::time::Duration::from_millis(prazo)); }
    if desde > e.versao || (!e.eventos.is_empty() && (desde as i64) < n(&e.eventos[0]["n"]) as i64 - 1) { return json!({ "versao": e.versao, "recarregar": true, "eventos": [] }); }
    json!({ "versao": e.versao, "eventos": e.eventos.iter().filter(|x| n(&x["n"]) as u64 > desde).cloned().collect::<Vec<_>>() })
}

fn pasta_extensoes() -> String { join(&crate::config::pasta_dados(), "extensoes") }
fn confere(id: &str) -> Result<String, String> { if ID_VALIDO.is_match(id) { Ok(id.into()) } else { Err("Extensão inválida.".into()) } }
fn pasta_de(id: &str) -> String { join(&pasta_extensoes(), id) }
fn pasta_dados_de(id: &str) -> String { join(&join(&crate::config::pasta_dados(), "extensoes-dados"), id) }
fn le_registro() -> Vec<V> { std::fs::read_to_string(join(&pasta_extensoes(), "extensoes.json")).ok().and_then(|t| parse(&t)).and_then(|v| v.as_array().cloned()).unwrap_or_default() }
fn grava_registro(l: &[V]) { let _ = std::fs::create_dir_all(pasta_extensoes()); let a = join(&pasta_extensoes(), "extensoes.json"); let _ = std::fs::write(format!("{}.novo", a), serde_json::to_string_pretty(l).unwrap()); let _ = std::fs::rename(format!("{}.novo", a), a); }
fn pkg_de(id: &str) -> Option<V> { if !ID_VALIDO.is_match(id) { return None; } parse(&std::fs::read_to_string(join(&pasta_de(id), "package.json")).ok()?) }

// ---------- .vsix (zip) lido aqui: nada é gravado antes de conferir todos os nomes ----------
struct Entrada { nome: String, metodo: u16, comprimido: usize, tamanho: usize, unix: u32, local: usize }
fn u16le(b: &[u8], i: usize) -> usize { u16::from_le_bytes([b[i], b[i + 1]]) as usize }
fn u32le(b: &[u8], i: usize) -> usize { u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize }
fn entradas_zip(b: &[u8]) -> Result<Vec<Entrada>, String> {
    if b.len() < 22 { return Err("O arquivo não é um .vsix (zip) válido.".into()); }
    let limite = b.len().saturating_sub(65557);
    let mut i = b.len() - 22;
    loop { if u32le(b, i) == 0x06054b50 { break; } if i == 0 || i <= limite { return Err("O arquivo não é um .vsix (zip) válido.".into()); } i -= 1; }
    let total = u16le(b, i + 10); let mut p = u32le(b, i + 16);
    let mut l = vec![];
    for _ in 0..total {
        if p + 46 > b.len() || u32le(b, p) != 0x02014b50 { return Err("O .vsix está corrompido.".into()); }
        let (nl, el, cl) = (u16le(b, p + 28), u16le(b, p + 30), u16le(b, p + 32));
        if p + 46 + nl > b.len() { return Err("O .vsix está corrompido.".into()); }
        l.push(Entrada { nome: String::from_utf8_lossy(&b[p + 46..p + 46 + nl]).to_string(), metodo: u16le(b, p + 10) as u16, comprimido: u32le(b, p + 20), tamanho: u32le(b, p + 24), unix: (u32le(b, p + 38) >> 16) as u32, local: u32le(b, p + 42) });
        p += 46 + nl + el + cl;
    }
    Ok(l)
}
fn conteudo_zip(b: &[u8], e: &Entrada) -> Result<Vec<u8>, String> {
    let p = e.local;
    if p + 30 > b.len() || u32le(b, p) != 0x04034b50 { return Err("O .vsix está corrompido.".into()); }
    let ini = p + 30 + u16le(b, p + 26) + u16le(b, p + 28);
    let bruto = b.get(ini..ini + e.comprimido).ok_or("O .vsix está corrompido.")?;
    match e.metodo {
        0 => Ok(bruto.to_vec()),
        8 => { let mut s_ = vec![]; flate2::read::DeflateDecoder::new(bruto).take(e.tamanho as u64 + 1).read_to_end(&mut s_).map_err(|_| "O .vsix está corrompido.".to_string())?; Ok(s_) }
        _ => Err("Compressão do .vsix não suportada.".into()),
    }
}
fn arquivos_da_extensao(b: &[u8]) -> Result<Vec<(String, Entrada)>, String> {
    let mut l = vec![]; let mut soma = 0usize;
    for e in entradas_zip(b)? {
        let n_ = e.nome.clone();
        if n_.contains('\\') || n_.starts_with('/') || n_.contains(':') || n_.contains('\0') || n_.split('/').any(|x| x == ".." || x == ".") { return Err(format!("Nome perigoso dentro do .vsix: {}", n_)); }
        if (e.unix & 0o170000) == 0o120000 { return Err(format!("Link dentro do .vsix: {}", n_)); }
        if !n_.starts_with("extension/") || n_.ends_with('/') { continue; }
        soma += e.tamanho;
        if soma > 200 * 1024 * 1024 || l.len() > 8000 { return Err("O .vsix é grande demais (mais de 200 MB descompactado).".into()); }
        l.push((n_["extension/".len()..].to_string(), e));
    }
    if l.is_empty() { return Err("O .vsix não tem a pasta extension/.".into()); }
    Ok(l)
}
fn analisa(b: &[u8]) -> Result<(Vec<(String, Entrada)>, V), String> {
    let arqs = arquivos_da_extensao(b)?;
    let pj = arqs.iter().find(|(r, _)| r == "package.json").ok_or("O .vsix não tem extension/package.json.")?;
    let pkg: V = serde_json::from_slice(&conteudo_zip(b, &pj.1)?).map_err(|_| "O package.json da extensão não é válido.".to_string())?;
    let id = format!("{}.{}", gs(&pkg, &["publisher"]).to_lowercase(), gs(&pkg, &["name"]).to_lowercase());
    if !ID_VALIDO.is_match(&id) { return Err("Nome ou publisher da extensão inválido.".into()); }
    if !gt(&pkg, &["engines", "vscode"]) { return Err("Isto não é uma extensão do VS Code (falta engines.vscode).".into()); }
    let main = gs(&pkg, &["main"]).trim_start_matches("./").to_string();
    if main.is_empty() { return Err("A extensão não tem código (main): só temas e linguagens, que o Red Code não usa.".into()); }
    if !arqs.iter().any(|(r, _)| *r == main || *r == format!("{}.js", main)) { return Err(format!("O arquivo principal {} não está no .vsix.", main)); }
    let info = json!({ "id": id, "nome": if gt(&pkg, &["displayName"]) { gs(&pkg, &["displayName"]) } else { gs(&pkg, &["name"]) }, "versao": gs(&pkg, &["version"]), "publisher": gs(&pkg, &["publisher"]), "descricao": gs(&pkg, &["description"]), "arquivos": arqs.len() });
    Ok((arqs, info))
}
pub fn prepara_instalacao(b: Vec<u8>) -> Result<V, String> {
    let (_, info) = analisa(&b)?;
    let token = hex_aleatorio(16);
    let mut e = ESTADO.0.lock();
    e.instalacoes.retain(|_, v| agora_ms() - v.2 <= 10.0 * 60e3);
    e.instalacoes.insert(token.clone(), (b, info.clone(), agora_ms()));
    let ja = le_registro().into_iter().find(|x| x["id"] == info["id"]).map(|x| x["versao"].clone()).unwrap_or(V::Null);
    let mut r = json!({ "token": token }); for (k, v) in info.as_object().unwrap() { set(&mut r, k, v.clone()); } set(&mut r, "instalada", ja);
    Ok(r)
}
fn confirma_instalacao(token: &str) -> Result<V, String> {
    let (b, _, _) = ESTADO.0.lock().instalacoes.remove(token).ok_or("A instalação expirou: escolha o .vsix de novo.")?;
    let (arqs, info) = analisa(&b)?;
    let id = s(&info["id"]);
    let destino = pasta_de(&id); let novo = format!("{}.novo-{}", destino, agora_ms() as u64);
    let r = (|| -> Result<(), String> {
        std::fs::create_dir_all(&novo).map_err(|e| e.to_string())?;
        let base = format!("{}\\", resolve(".", &novo));
        for (rel, e) in &arqs {
            let alvo = resolve(&novo, &rel.replace('/', "\\"));
            if !alvo.starts_with(&base) { return Err(format!("Nome perigoso dentro do .vsix: {}", rel)); }
            let _ = std::fs::create_dir_all(crate::perfis::dirname(&alvo));
            std::fs::write(&alvo, conteudo_zip(&b, e)?).map_err(|e| e.to_string())?;
        }
        Ok(())
    })();
    if let Err(e) = r { let _ = std::fs::remove_dir_all(&novo); return Err(e); }
    let anterior = le_registro().into_iter().find(|x| s(&x["id"]) == id);
    para(&id);
    ESTADO.0.lock().hosts.remove(&id);
    let _ = std::fs::remove_dir_all(&destino);
    std::fs::rename(&novo, &destino).map_err(|e| e.to_string())?;
    let mut l: Vec<V> = le_registro().into_iter().filter(|x| s(&x["id"]) != id).collect();
    l.push(json!({ "id": id, "versao": info["versao"], "ligada": anterior.map(|a| tru(&a["ligada"])).unwrap_or(true), "instaladaEm": iso_agora() }));
    grava_registro(&l);
    sobe(&id);
    emite(json!({ "tipo": "lista" }));
    Ok(info)
}

// ---------- Senhas da extensão: DPAPI do usuário do Windows ----------
fn dpapi(protege: bool, dados: &[u8]) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB};
    let entrada = CRYPT_INTEGER_BLOB { cbData: dados.len() as u32, pbData: dados.as_ptr() as *mut u8 };
    let mut saida = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    let ok_ = unsafe { if protege { CryptProtectData(&entrada, std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(), 0, &mut saida) } else { CryptUnprotectData(&entrada, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), 0, &mut saida) } };
    if ok_ == 0 { return Err("O cofre do Windows não respondeu.".into()); }
    let v = unsafe { std::slice::from_raw_parts(saida.pbData, saida.cbData as usize).to_vec() };
    unsafe { windows_sys::Win32::Foundation::LocalFree(saida.pbData as _); }
    Ok(v)
}
static SEGREDOS: Lazy<Mutex<HashMap<String, HashMap<String, String>>>> = Lazy::new(Default::default);
fn segredo(id: &str, acao: &str, chave: &str, valor: &V) -> Result<V, String> {
    use base64::Engine;
    let b64 = &base64::engine::general_purpose::STANDARD;
    let mut cache = SEGREDOS.lock();
    let c = cache.entry(id.into()).or_default();
    let arq = join(&pasta_dados_de(id), "segredos.json");
    let mut cifrados: Obj = std::fs::read_to_string(&arq).ok().and_then(|t| parse(&t)).and_then(|v| v.as_object().cloned()).unwrap_or_default();
    if acao == "get" {
        if let Some(v) = c.get(chave) { return Ok(json!(v)); }
        let Some(x) = cifrados.get(chave).map(s) else { return Ok(V::Null) };
        let claro = String::from_utf8_lossy(&dpapi(false, &b64.decode(x).map_err(|e| e.to_string())?)?).to_string();
        c.insert(chave.into(), claro.clone());
        return Ok(json!(claro));
    }
    if acao == "store" { let t = s(valor); cifrados.insert(chave.into(), json!(b64.encode(dpapi(true, t.as_bytes())?))); c.insert(chave.into(), t); }
    else { cifrados.shift_remove(chave); c.remove(chave); }
    let _ = std::fs::create_dir_all(pasta_dados_de(id));
    std::fs::write(&arq, V::Object(cifrados).to_string()).map_err(|e| e.to_string())?;
    Ok(V::Null)
}

// ---------- Configuração ----------
fn propriedades(pkg: &V) -> Obj {
    let mut p = Obj::new();
    let c = &pkg["contributes"]["configuration"];
    let lista = if c.is_array() { c.as_array().cloned().unwrap() } else if c.is_object() { vec![c.clone()] } else { vec![] };
    for x in lista { if let Some(o) = x["properties"].as_object() { for (k, v) in o { p.insert(k.clone(), v.clone()); } } }
    p
}
fn arquivo_config(id: &str) -> String { join(&pasta_dados_de(id), "config.json") }
fn le_config(id: &str) -> Obj { std::fs::read_to_string(arquivo_config(id)).ok().and_then(|t| parse(&t)).and_then(|v| v.as_object().cloned()).unwrap_or_default() }
fn tipo_de(p: &V) -> String { if p["type"].is_array() { s(&p["type"][0]) } else { gs(p, &["type"]) } }
fn valida_valor(p: &V, valor: V) -> Result<V, String> {
    if valor.is_null() { return Ok(V::Null); }
    let t = tipo_de(p);
    if t == "boolean" && !valor.is_boolean() { return Err("Esperava sim ou não.".into()); }
    if (t == "number" || t == "integer") && !valor.is_number() { return Err("Esperava um número.".into()); }
    if t == "integer" && n(&valor).fract() != 0.0 { return Err("Esperava um número inteiro.".into()); }
    if valor.is_number() && p.get("minimum").is_some() && n(&valor) < n(&p["minimum"]) { return Err(format!("O mínimo é {}.", s(&p["minimum"]))); }
    if valor.is_number() && p.get("maximum").is_some() && n(&valor) > n(&p["maximum"]) { return Err(format!("O máximo é {}.", s(&p["maximum"]))); }
    if t == "string" && !valor.is_string() { return Err("Esperava um texto.".into()); }
    if valor.is_string() && gt(p, &["pattern"]) { if let Ok(re) = fancy_regex::Regex::new(&gs(p, &["pattern"])) { if !re.is_match(&s(&valor)).unwrap_or(true) { return Err(if gt(p, &["patternErrorMessage"]) { gs(p, &["patternErrorMessage"]) } else { "Formato inválido.".into() }); } } }
    if let Some(e) = p["enum"].as_array() { if !e.contains(&valor) { return Err("Valor fora da lista.".into()); } }
    if t == "array" && !valor.is_array() { return Err("Esperava uma lista.".into()); }
    Ok(valor)
}
fn muda_config(id: &str, chave: &str, valor: V, da_extensao: bool) -> Result<(), String> {
    let pkg = pkg_de(id).ok_or("Extensão não instalada.")?;
    let props = propriedades(&pkg);
    if !da_extensao && !props.contains_key(chave) { return Err("Configuração desconhecida.".into()); }
    let valor = match props.get(chave) { Some(p) => valida_valor(p, valor)?, None => valor };
    let mut config = le_config(id);
    if valor.is_null() { config.shift_remove(chave); } else { config.insert(chave.into(), valor); }
    let _ = std::fs::create_dir_all(pasta_dados_de(id));
    std::fs::write(arquivo_config(id), serde_json::to_string_pretty(&V::Object(config.clone())).unwrap()).map_err(|e| e.to_string())?;
    if ESTADO.0.lock().hosts.get(id).map(|h| h.stdin.is_some()).unwrap_or(false) { let id2 = id.to_string(); let ch = chave.to_string(); std::thread::spawn(move || { let _ = pede_host(&id2, "config.mudou", json!({ "config": V::Object(config), "chaves": [ch] }), 20000); }); }
    emite(json!({ "tipo": "config", "extId": id }));
    Ok(())
}

// ---------- Processo de cada extensão ----------
fn manda(h: &mut Host, m: &V) -> bool { match h.stdin.as_mut() { Some(e) => e.write_all(format!("{}\n", m).as_bytes()).and_then(|_| e.flush()).is_ok(), None => false } }
fn pede_host(id: &str, tipo: &str, dados: V, prazo: u64) -> Result<V, String> {
    let (tx, rx) = channel();
    let k = {
        let mut e = ESTADO.0.lock();
        let k = e.proximo; e.proximo += 1;
        let h = e.hosts.get_mut(id).filter(|h| h.stdin.is_some()).ok_or("A extensão não está rodando.")?;
        h.pedidos.insert(k, tx);
        if !manda(h, &json!({ "t": "pede", "id": k, "tipo": tipo, "dados": dados })) { h.pedidos.remove(&k); return Err("A extensão não está rodando.".into()); }
        k
    };
    let r = rx.recv_timeout(std::time::Duration::from_millis(prazo));
    if let Some(h) = ESTADO.0.lock().hosts.get_mut(id) { h.pedidos.remove(&k); }
    r.unwrap_or_else(|_| Err("A extensão não respondeu.".into()))
}
fn registra_log(e: &mut Estado, id: &str, canal: &str, nivel: &str, texto: &str) {
    let Some(h) = e.hosts.get_mut(id) else { return };
    let linha = json!({ "hora": num(agora_ms()), "canal": canal, "nivel": if nivel.is_empty() { "info" } else { nivel }, "texto": fatia(texto, 4000) });
    h.logs.push(linha.clone()); if h.logs.len() > 500 { h.logs.remove(0); }
    let pasta = pasta_dados_de(id); let _ = std::fs::create_dir_all(&pasta);
    let arq = join(&pasta, "log.txt");
    if std::fs::metadata(&arq).map(|m| m.len() > 5 * 1024 * 1024).unwrap_or(false) { let _ = std::fs::rename(&arq, join(&pasta, "log.anterior.txt")); }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&arq) { let _ = writeln!(f, "[{}] {}{}", crate::projetos::data_pt_br(agora_ms()), if canal.is_empty() { String::new() } else { format!("{} ", canal) }, fatia(texto, 4000)); }
    emite_em(e, json!({ "tipo": "log", "extId": id, "linha": linha }));
}
fn tira_pendentes(e: &mut Estado, id: &str) {
    let ids: Vec<String> = e.pendentes.iter().filter(|(_, p)| p.ext_id == id).map(|(k, _)| k.clone()).collect();
    for k in ids { e.pendentes.shift_remove(&k); emite_em(e, json!({ "tipo": "pendente-fim", "id": k })); }
}
// Node para o host: o do sistema ou o portátil oficial baixado (só quando há extensão ligada)
fn node() -> Result<String, String> {
    if let Some(x) = crate::editor::node_exe() { return Ok(x); }
    baixa_node()
}
static BAIXANDO_NODE: Lazy<Mutex<()>> = Lazy::new(Default::default);
fn baixa_node() -> Result<String, String> {
    let _g = BAIXANDO_NODE.lock();
    let pasta = join(&crate::config::pasta_local(), "node");
    let exe = join(&pasta, "node.exe");
    if std::path::Path::new(&exe).exists() { return Ok(exe); }
    let indice: V = ureq::get("https://nodejs.org/dist/index.json").timeout(std::time::Duration::from_secs(30)).call().map_err(|e| e.to_string())?.into_json().map_err(|e| e.to_string())?;
    let v = indice.as_array().and_then(|l| l.iter().find(|x| tru(&x["lts"]) && x["files"].as_array().map(|f| f.iter().any(|y| s(y) == "win-x64-zip")).unwrap_or(false))).map(|x| s(&x["version"])).ok_or("Sem versão do Node para baixar.")?;
    let nome = format!("node-{}-win-x64.zip", v);
    let somas = ureq::get(&format!("https://nodejs.org/dist/{}/SHASUMS256.txt", v)).call().map_err(|e| e.to_string())?.into_string().map_err(|e| e.to_string())?;
    let esperado = somas.lines().find(|l| l.ends_with(&nome)).and_then(|l| l.split_whitespace().next()).ok_or("Soma do Node não encontrada.")?.to_string();
    let mut b = vec![];
    ureq::get(&format!("https://nodejs.org/dist/{}/{}", v, nome)).timeout(std::time::Duration::from_secs(600)).call().map_err(|e| e.to_string())?.into_reader().read_to_end(&mut b).map_err(|e| e.to_string())?;
    use sha2::Digest;
    if hex::encode(sha2::Sha256::digest(&b)) != esperado { return Err("O Node baixado não confere (sha256).".into()); }
    let tmp = format!("{}-baixando", pasta);
    let _ = std::fs::remove_dir_all(&tmp); std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let zip = join(&tmp, &nome);
    std::fs::write(&zip, &b).map_err(|e| e.to_string())?;
    let tar = join(&join(&std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()), "System32"), "tar.exe");
    let dentro = format!("{}/node.exe", nome.trim_end_matches(".zip"));
    let ok_ = crate::processo::roda(&tar, &["-xf", &zip, "-C", &tmp, &dentro], 300000).map(|o| o.status.success()).unwrap_or(false);
    let extraido = join(&tmp, &dentro.replace('/', "\\"));
    if !ok_ || !std::path::Path::new(&extraido).exists() { let _ = std::fs::remove_dir_all(&tmp); return Err("Não deu para extrair o Node.".into()); }
    std::fs::create_dir_all(&pasta).map_err(|e| e.to_string())?;
    std::fs::rename(&extraido, &exe).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(&tmp);
    Ok(exe)
}
fn sobe(id: &str) {
    let reg = le_registro().into_iter().find(|x| s(&x["id"]) == id);
    let Some(pkg) = pkg_de(id) else { return };
    if !reg.map(|r| tru(&r["ligada"])).unwrap_or(false) { return; }
    let geracao = {
        let mut e = ESTADO.0.lock();
        if e.hosts.get(id).map(|h| h.stdin.is_some()).unwrap_or(false) { return; }
        let logs = e.hosts.get(id).map(|h| h.logs.clone()).unwrap_or_default();
        let g = e.proximo; e.proximo += 1;
        e.hosts.insert(id.into(), Host { stdin: None, pid: 0, status: "iniciando".into(), erro: String::new(), html: indexmap::IndexMap::new(), badges: Obj::new(), logs, pedidos: HashMap::new(), intencional: false, geracao: g });
        emite_em(&mut e, json!({ "tipo": "lista" }));
        g
    };
    let id = id.to_string();
    std::thread::spawn(move || {
        let falha = |m: String| { let mut e = ESTADO.0.lock(); if let Some(h) = e.hosts.get_mut(&id) { h.status = "falhou".into(); h.erro = m.clone(); } registra_log(&mut e, &id, "", "error", &m); emite_em(&mut e, json!({ "tipo": "lista" })); };
        let node = match node() { Ok(n_) => n_, Err(e) => return falha(format!("Não deu para abrir o processo da extensão: sem Node ({})", e)) };
        let Some(host) = crate::estaticos::caminho("extensoes-host.js") else { return falha("Não achei o extensoes-host.js.".into()) };
        let mut c = std::process::Command::new(node);
        c.arg(&host).arg(&id).current_dir(pasta_de(&id)).env("REDCODE_IPC_STDIO", "1").stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
        let mut filho = match crate::processo::sem_janela(&mut c).spawn() { Ok(f) => f, Err(e) => return falha(format!("Não deu para abrir o processo da extensão: {}", e)) };
        let (out, err) = (filho.stdout.take().unwrap(), filho.stderr.take().unwrap());
        {
            let mut e = ESTADO.0.lock();
            let Some(h) = e.hosts.get_mut(&id).filter(|h| h.geracao == geracao) else { let _ = filho.kill(); return };
            h.stdin = filho.stdin.take(); h.pid = filho.id();
            let ext = json!({ "id": id, "pasta": pasta_de(&id), "pkg": pkg, "pastaDados": pasta_dados_de(&id), "porta": crate::config::porta(), "config": V::Object(le_config(&id)) });
            manda(h, &json!({ "t": "inicia", "ext": ext }));
        }
        let id2 = id.clone();
        std::thread::spawn(move || { for l in std::io::BufReader::new(err).lines().map_while(Result::ok) { if !l.is_empty() { registra_log(&mut ESTADO.0.lock(), &id2, "", "error", &l); } } });
        for l in std::io::BufReader::new(out).lines().map_while(Result::ok) {
            if let Some(j) = l.strip_prefix(MARCA) { if let Some(m) = parse(j) { trata_host(&id, geracao, m); } }
            else if !l.is_empty() { registra_log(&mut ESTADO.0.lock(), &id, "", "info", &l); }
        }
        let codigo = filho.wait().ok().and_then(|s| s.code()).unwrap_or(-1);
        let mut e = ESTADO.0.lock();
        let Some(h) = e.hosts.get_mut(&id).filter(|h| h.geracao == geracao) else { return };
        h.stdin = None;
        for (_, tx) in h.pedidos.drain() { let _ = tx.send(Err("A extensão parou.".into())); }
        let intencional = h.intencional;
        if !intencional { h.status = "falhou".into(); if h.erro.is_empty() { h.erro = format!("O processo da extensão saiu (código {}).", codigo); } } else { h.status = "parada".into(); }
        let erro = h.erro.clone();
        tira_pendentes(&mut e, &id);
        if !intencional { registra_log(&mut e, &id, "", "error", &erro); }
        emite_em(&mut e, json!({ "tipo": "lista" }));
    });
}
fn trata_host(id: &str, geracao: u64, m: V) {
    let d = m.get("dados").cloned().unwrap_or(obj());
    let mut e = ESTADO.0.lock();
    if e.hosts.get(id).map(|h| h.geracao != geracao).unwrap_or(true) { return; }
    match gs(&m, &["t"]).as_str() {
        "resposta" => { let k = n(&m["id"]) as u64; if let Some(tx) = e.hosts.get_mut(id).unwrap().pedidos.remove(&k) { let _ = tx.send(if gt(&m, &["erro"]) { Err(gs(&m, &["erro"])) } else { Ok(m.get("valor").cloned().unwrap_or(V::Null)) }); } }
        "avisa" => {
            let ev = |e: &mut Estado, v: V| emite_em(e, v);
            match gs(&m, &["tipo"]).as_str() {
                "ativou" => { let h = e.hosts.get_mut(id).unwrap(); h.status = "ativa".into(); h.erro.clear(); ev(&mut e, json!({ "tipo": "lista" })); }
                "falhou" => { let h = e.hosts.get_mut(id).unwrap(); h.status = "falhou".into(); h.erro = gs(&d, &["erro"]).lines().next().unwrap_or("").to_string(); registra_log(&mut e, id, "", "error", &gs(&d, &["erro"])); ev(&mut e, json!({ "tipo": "lista" })); }
                "webview.html" => { let h = e.hosts.get_mut(id).unwrap(); let vid = s(&d["viewId"]); let v = h.html.get(&vid).map(|x| x.1).unwrap_or(0) + 1; h.html.insert(vid, (gs(&d, &["html"]), v)); ev(&mut e, json!({ "tipo": "webview", "extId": id, "viewId": d["viewId"], "versao": v })); }
                "webview.mensagem" => ev(&mut e, json!({ "tipo": "mensagem", "extId": id, "viewId": d["viewId"], "msg": d["msg"] })),
                "arvore.mudou" => ev(&mut e, json!({ "tipo": "arvore", "extId": id, "viewId": d["viewId"] })),
                "badge" => { let h = e.hosts.get_mut(id).unwrap(); if tru(&d["badge"]) { h.badges.insert(s(&d["viewId"]), d["badge"].clone()); } else { h.badges.shift_remove(&s(&d["viewId"])); } ev(&mut e, json!({ "tipo": "badge", "extId": id, "viewId": d["viewId"], "badge": d["badge"] })); }
                "log" => registra_log(&mut e, id, &gs(&d, &["canal"]), &gs(&d, &["nivel"]), &gs(&d, &["texto"])),
                "log.limpa" => { let c = gs(&d, &["canal"]); e.hosts.get_mut(id).unwrap().logs.retain(|l| gs(l, &["canal"]) != c); ev(&mut e, json!({ "tipo": "log-limpo", "extId": id })); }
                "log.mostrar" => ev(&mut e, json!({ "tipo": "log-mostrar", "extId": id, "canal": d["canal"] })),
                "status" => ev(&mut e, json!({ "tipo": "status", "extId": id, "texto": fatia(&gs(&d, &["texto"]), 300) })),
                "abrir" => { let u = gs(&d, &["url"]); if u.to_lowercase().starts_with("http://") || u.to_lowercase().starts_with("https://") { ev(&mut e, json!({ "tipo": "abrir", "extId": id, "url": u })); } }
                "copiar" => ev(&mut e, json!({ "tipo": "copiar", "extId": id, "texto": gs(&d, &["texto"]) })),
                "focar" => ev(&mut e, json!({ "tipo": "focar", "extId": id, "viewId": d["viewId"] })),
                _ => {}
            }
        }
        "pede" => {
            let k = n(&m["id"]) as u64;
            let tipo = gs(&m, &["tipo"]);
            if tipo == "aviso" || tipo == "entrada" {
                let pid = format!("p{}", e.proximo); e.proximo += 1;
                let dados = if tipo == "aviso" { json!({ "nivel": d["nivel"], "texto": fatia(&crate::transcript::js_str(&d["texto"]), 2000), "detalhe": fatia(&gs(&d, &["detalhe"]), 2000), "botoes": d["botoes"].as_array().map(|b| b.iter().take(6).map(|x| json!(s(x))).collect::<Vec<_>>()).unwrap_or_default(), "modal": tru(&d["modal"]) }) }
                    else { json!({ "titulo": gs(&d, &["titulo"]), "prompt": gs(&d, &["prompt"]), "valor": gs(&d, &["valor"]), "placeholder": gs(&d, &["placeholder"]), "senha": tru(&d["senha"]) }) };
                e.pendentes.insert(pid.clone(), Pendente { ext_id: id.into(), tipo: tipo.clone(), dados: dados.clone(), id_pedido: k });
                emite_em(&mut e, json!({ "tipo": "pendente", "id": pid, "extId": id, "pedido": tipo, "dados": dados }));
                return;
            }
            drop(e);
            let id2 = id.to_string();
            std::thread::spawn(move || {
                let r: Result<V, String> = match tipo.as_str() {
                    "config.update" => muda_config(&id2, &s(&d["chave"]), d.get("valor").cloned().unwrap_or(V::Null), true).map(|_| V::Null),
                    "segredo.get" => segredo(&id2, "get", &s(&d["chave"]), &V::Null),
                    "segredo.store" => segredo(&id2, "store", &s(&d["chave"]), &d["valor"]),
                    "segredo.delete" => segredo(&id2, "delete", &s(&d["chave"]), &V::Null),
                    outro => Err(format!("pedido desconhecido: {}", outro)),
                };
                let resposta = match r { Ok(v) => json!({ "t": "resposta", "id": k, "valor": v }), Err(er) => json!({ "t": "resposta", "id": k, "erro": er }) };
                if let Some(h) = ESTADO.0.lock().hosts.get_mut(&id2) { manda(h, &resposta); }
            });
        }
        _ => {}
    }
}
// Para o processo e os filhos dele (ex.: o claude -p que a extensão abriu)
fn para(id: &str) {
    let pid = { let mut e = ESTADO.0.lock(); let Some(h) = e.hosts.get_mut(id) else { return }; if h.stdin.is_none() { return; } h.intencional = true; h.stdin = None; h.pid };
    std::thread::sleep(std::time::Duration::from_secs(2));
    crate::processo::mata_arvore(pid);
    std::thread::sleep(std::time::Duration::from_millis(500));
}
pub fn encerra_todas() { let pids: Vec<u32> = ESTADO.0.lock().hosts.values_mut().filter(|h| h.stdin.is_some()).map(|h| { h.intencional = true; h.pid }).collect(); for p in pids { crate::processo::mata_arvore(p); } }

// ---------- O que a página vê ----------
fn resumo(e: &Estado, id: &str) -> V {
    let reg = le_registro().into_iter().find(|x| s(&x["id"]) == id).unwrap_or(obj());
    let pkg = pkg_de(id).unwrap_or(obj());
    let c = &pkg["contributes"];
    let h = e.hosts.get(id);
    let escondidos: Vec<String> = c["menus"]["commandPalette"].as_array().map(|a| a.iter().filter(|x| gs(x, &["when"]) == "false").map(|x| gs(x, &["command"])).collect()).unwrap_or_default();
    let enc = |t: &str| percent_encoding::utf8_percent_encode(t, percent_encoding::NON_ALPHANUMERIC).to_string().replace("%2D", "-").replace("%2E", ".").replace("%5F", "_").replace("%7E", "~");
    let containers: Vec<V> = c["viewsContainers"]["activitybar"].as_array().cloned().unwrap_or_default().iter().map(|ct| {
        let icone = if ct["icon"].is_string() { format!("/api/extensoes/arquivo/{}/{}", enc(id), gs(ct, &["icon"]).trim_start_matches("./").split('/').map(enc).collect::<Vec<_>>().join("/")) } else { String::new() };
        let views: Vec<V> = c["views"][gs(ct, &["id"])].as_array().cloned().unwrap_or_default().iter().map(|v| json!({ "id": v["id"], "nome": v["name"], "tipo": if gs(v, &["type"]) == "webview" { "webview" } else { "arvore" }, "boasVindas": c["viewsWelcome"].as_array().and_then(|w| w.iter().find(|x| x["view"] == v["id"])).map(|x| x["contents"].clone()).unwrap_or(json!("")) })).collect();
        json!({ "id": ct["id"], "titulo": ct["title"], "icone": icone, "views": views })
    }).collect();
    let comandos: Vec<V> = c["commands"].as_array().cloned().unwrap_or_default().iter().filter(|x| !escondidos.contains(&gs(x, &["command"]))).map(|x| json!({ "id": x["command"], "titulo": x["title"], "categoria": if gt(x, &["category"]) { x["category"].clone() } else { json!("") } })).collect();
    let ligada = tru(&reg["ligada"]);
    json!({
        "id": id, "nome": ([&pkg["displayName"], &pkg["name"]].into_iter().find(|v| tru(v)).cloned().unwrap_or(json!(id))), "versao": if gt(&pkg, &["version"]) { pkg["version"].clone() } else if gt(&reg, &["versao"]) { reg["versao"].clone() } else { json!("") },
        "publisher": gs(&pkg, &["publisher"]), "descricao": gs(&pkg, &["description"]), "ligada": ligada,
        "status": h.map(|h| h.status.clone()).unwrap_or_else(|| if ligada { "parada".into() } else { "desligada".into() }), "erro": h.map(|h| h.erro.clone()).unwrap_or_default(),
        "containers": containers, "comandos": comandos, "badges": h.map(|h| V::Object(h.badges.clone())).unwrap_or(obj()),
        "html": h.map(|h| V::Object(h.html.iter().map(|(k, v)| (k.clone(), V::from(v.1))).collect())).unwrap_or(obj()), "temConfig": !propriedades(&pkg).is_empty(),
    })
}
fn estado() -> V {
    let e = ESTADO.0.lock();
    json!({ "versao": e.versao, "extensoes": le_registro().iter().map(|r| resumo(&e, &s(&r["id"]))).collect::<Vec<_>>(), "pendentes": e.pendentes.iter().map(|(k, p)| json!({ "id": k, "extId": p.ext_id, "pedido": p.tipo, "dados": p.dados })).collect::<Vec<_>>() })
}
fn responde(pid: &str, valor: V) -> bool {
    let mut e = ESTADO.0.lock();
    let Some(p) = e.pendentes.shift_remove(pid) else { return false };
    if let Some(h) = e.hosts.get_mut(&p.ext_id) { manda(h, &json!({ "t": "resposta", "id": p.id_pedido, "valor": valor })); }
    emite_em(&mut e, json!({ "tipo": "pendente-fim", "id": pid }));
    true
}
fn config_de(id: &str) -> Result<V, String> {
    let pkg = pkg_de(id).ok_or("Extensão não instalada.")?;
    let valores = le_config(id);
    Ok(V::Array(propriedades(&pkg).iter().map(|(k, p)| json!({
        "chave": k, "tipo": ({ let t = tipo_de(p); if t.is_empty() { "string".to_string() } else { t } }), "descricao": if gt(p, &["markdownDescription"]) { p["markdownDescription"].clone() } else if gt(p, &["description"]) { p["description"].clone() } else { json!("") }, "padrao": p.get("default").cloned().unwrap_or(V::Null),
        "valor": valores.get(k).cloned().unwrap_or_else(|| p.get("default").cloned().unwrap_or(V::Null)), "enum": p.get("enum").cloned().unwrap_or(V::Null), "enumDescricoes": p.get("enumDescriptions").cloned().unwrap_or(V::Null),
        "minimo": p.get("minimum").cloned().unwrap_or(V::Null), "maximo": p.get("maximum").cloned().unwrap_or(V::Null), "padraoTexto": p.get("pattern").cloned().unwrap_or(V::Null), "itens": if gt(p, &["items", "type"]) { p["items"]["type"].clone() } else { V::Null },
    })).collect()))
}
fn liga(id: &str, ligada: bool) -> Result<(), String> {
    let mut l = le_registro();
    let r = l.iter_mut().find(|x| s(&x["id"]) == id).ok_or("Extensão não instalada.")?;
    set(r, "ligada", V::Bool(ligada));
    grava_registro(&l);
    if ligada { sobe(id); } else { para(id); tira_pendentes(&mut ESTADO.0.lock(), id); }
    emite(json!({ "tipo": "lista" }));
    Ok(())
}
fn reinicia(id: &str) { para(id); ESTADO.0.lock().hosts.remove(id); sobe(id); emite(json!({ "tipo": "lista" })); }
fn remove(id: &str) {
    para(id);
    { let mut e = ESTADO.0.lock(); tira_pendentes(&mut e, id); e.hosts.remove(id); }
    grava_registro(&le_registro().into_iter().filter(|x| s(&x["id"]) != id).collect::<Vec<_>>());
    if ID_VALIDO.is_match(id) { let _ = std::fs::remove_dir_all(pasta_de(id)); }
    emite(json!({ "tipo": "lista" }));
}
fn apaga_dados(id: &str) -> Result<(), String> {
    confere(id)?;
    if ESTADO.0.lock().hosts.get(id).map(|h| h.stdin.is_some()).unwrap_or(false) { return Err("Desligue a extensão antes de apagar os dados dela.".into()); }
    let _ = std::fs::remove_dir_all(pasta_dados_de(id));
    SEGREDOS.lock().remove(id);
    Ok(())
}

// ---------- Webview em sandbox, com a ponte acquireVsCodeApi ----------
const PONTE_WEBVIEW: &str = include_str!("ponte_webview.frag");
fn libera_fontes(html: &str) -> String {
    static META: Lazy<fancy_regex::Regex> = Lazy::new(|| fancy_regex::Regex::new(r#"(?i)(<meta\b[^>]*http-equiv=["']Content-Security-Policy["'][^>]*content=)(["'])((?:(?!\2)[\s\S])*)\2"#).unwrap());
    static FONT: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)(^|;)\s*font-src\b").unwrap());
    static FONT2: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)(^|;)(\s*font-src\b)").unwrap());
    static FIM: Lazy<Regex> = Lazy::new(|| Regex::new(r";?\s*$").unwrap());
    let Ok(Some(c)) = META.captures(html) else { return html.into() };
    let (ini, aspa, regra) = (c.get(1).unwrap().as_str(), c.get(2).unwrap().as_str(), c.get(3).unwrap().as_str());
    let novo = if FONT.is_match(regra) { FONT2.replace(regra, "$1$2 https://fonts.gstatic.com").to_string() } else { format!("{}; font-src https://fonts.gstatic.com", FIM.replace(regra, "")) };
    let todo = c.get(0).unwrap();
    format!("{}{}{}{}{}{}", &html[..todo.start()], ini, aspa, novo, aspa, &html[todo.end()..])
}
fn html_webview(id: &str, view: &str) -> String {
    let h = ESTADO.0.lock().hosts.get(id).and_then(|h| h.html.get(view).map(|x| x.0.clone()));
    let html = libera_fontes(&h.unwrap_or_else(|| r#"<!DOCTYPE html><html><head></head><body><style>@keyframes g{to{transform:rotate(360deg)}}</style><div role="status" aria-label="Carregando"><svg viewBox="-1.15 -1.15 2.3 2.3" width="22" height="22" style="margin:16px;color:#e8483d;animation:g 4s linear infinite"><g stroke="currentColor" stroke-width="0.24" stroke-linecap="round"><line x1="0" y1="0" x2="0.99" y2="0.14"/><line x1="0" y1="0" x2="0.23" y2="0.91"/><line x1="0" y1="0" x2="-0.6" y2="0.67"/><line x1="0" y1="0" x2="-0.99" y2="-0.14"/><line x1="0" y1="0" x2="-0.23" y2="-0.91"/><line x1="0" y1="0" x2="0.6" y2="-0.67"/></g></svg></div></body></html>"#.into()));
    static HEAD: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)<head[^>]*>").unwrap());
    match HEAD.find(&html) { Some(m) => format!("{}{}{}", &html[..m.end()], PONTE_WEBVIEW, &html[m.end()..]), None => format!("{}{}", PONTE_WEBVIEW, html) }
}
fn arquivo(id: &str, rel: &str) -> Option<(String, &'static str)> {
    if !ID_VALIDO.is_match(id) || !le_registro().iter().any(|x| s(&x["id"]) == id) { return None; }
    let caminho = percent_encoding::percent_decode_str(rel).decode_utf8().ok()?.to_string();
    if caminho.contains('\0') { return None; }
    let base = crate::editor::realpath(&pasta_de(id)).ok()?;
    let real = crate::editor::realpath(&resolve(&base, &caminho)).ok()?;
    if !real.to_lowercase().starts_with(&format!("{}\\", base.to_lowercase())) { return None; }
    let tipo = match crate::editor::extensao(&real).as_str() { ".css" => "text/css; charset=utf-8", ".js" | ".mjs" => "text/javascript; charset=utf-8", ".json" => "application/json; charset=utf-8", ".svg" => "image/svg+xml", ".png" => "image/png", ".jpg" | ".jpeg" => "image/jpeg", ".gif" => "image/gif", ".webp" => "image/webp", ".woff" => "font/woff", ".woff2" => "font/woff2", ".ttf" => "font/ttf", ".html" => "text/html; charset=utf-8", _ => return None };
    if !std::path::Path::new(&real).is_file() { return None; }
    Some((real, tipo))
}
fn dispara(id: &str, tipo: &'static str, dados: V) {
    let id = id.to_string();
    std::thread::spawn(move || { if let Err(e) = pede_host(&id, tipo, dados, 600000) { let mut est = ESTADO.0.lock(); registra_log(&mut est, &id, "", "error", &e); emite_em(&mut est, json!({ "tipo": "status", "extId": id, "texto": e, "erro": true })); } });
}
pub fn inicia() { std::thread::spawn(|| { std::thread::sleep(std::time::Duration::from_secs(3)); for r in le_registro() { if tru(&r["ligada"]) { sobe(&s(&r["id"])); } } }); }

const SANDBOX: &[(&str, &str)] = &[("Content-Security-Policy", "sandbox allow-scripts allow-forms"), ("X-Content-Type-Options", "nosniff"), ("Cache-Control", "no-store")];
pub fn rota(p: &Pedido) -> Resposta {
    static WEB: Lazy<Regex> = Lazy::new(|| Regex::new(r"^/api/extensoes/webview/([^/]+)/([^/]+)$").unwrap());
    static ARQ: Lazy<Regex> = Lazy::new(|| Regex::new(r"^/api/extensoes/arquivo/([^/]+)/(.+)$").unwrap());
    let c = p.caminho.as_str();
    let web = WEB.captures(c); let arq = ARQ.captures(c);
    if web.is_some() || arq.is_some() {
        if !p.get() || !host_local(p) { return Resposta::erro(403, "pedido recusado"); }
        if let Some(w) = web { return Resposta::bytes(200, "text/html; charset=utf-8", html_webview(&decodifica(&w[1]), &decodifica(&w[2])).into_bytes(), SANDBOX); }
        let a = arq.unwrap();
        return match arquivo(&decodifica(&a[1]), &a[2]).and_then(|(c, t)| std::fs::read(c).ok().map(|b| (b, t))) { Some((b, t)) => Resposta::bytes(200, t, b, SANDBOX), None => Resposta::erro(404, "não encontrado") };
    }
    if !confiavel(p) { return recusado(); }
    let r: Result<V, String> = (|| {
        if p.get() {
            if p.tem("id") { confere(&p.qs("id"))?; }
            return match c {
                "/api/extensoes/estado" => Ok(estado()),
                "/api/extensoes/eventos" => Ok(espera(&p.qs("desde"), 20000)),
                "/api/extensoes/arvore" => pede_host(&p.qs("id"), "arvore", json!({ "viewId": p.qs("viewId"), "handle": p.q("handle").filter(|x| !x.is_empty()) }), 20000),
                "/api/extensoes/config" => config_de(&p.qs("id")),
                "/api/extensoes/log" => Ok(ESTADO.0.lock().hosts.get(&p.qs("id")).map(|h| V::Array(h.logs.clone())).unwrap_or(json!([]))),
                _ => Err("404".into()),
            };
        }
        if !p.post() { return Err("405".into()); }
        if c == "/api/extensoes/instalar" { if p.corpo.len() > 50 * 1024 * 1024 { return Err("Arquivo grande demais (máximo 50 MB).".into()); } return prepara_instalacao(p.corpo.clone()); }
        let corpo = p.json(2_000_000)?;
        let id = s(&corpo["id"]);
        if corpo.get("id").is_some() && !corpo["id"].is_null() { confere(&id)?; }
        match c {
            "/api/extensoes/confirmar" => confirma_instalacao(&s(&corpo["token"])),
            "/api/extensoes/acao" => {
                match gs(&corpo, &["acao"]).as_str() { "ligar" => liga(&id, true)?, "desligar" => liga(&id, false)?, "reiniciar" => reinicia(&id), "remover" => remove(&id), "apagar-dados" => apaga_dados(&id)?, _ => return Err("Ação desconhecida.".into()) }
                Ok(estado())
            }
            "/api/extensoes/visibilidade" => pede_host(&id, "visibilidade", json!({ "viewId": s(&corpo["viewId"]), "visivel": tru(&corpo["visivel"]) }), 20000).map(|_| json!({ "ok": true })),
            "/api/extensoes/mensagem" => pede_host(&id, "webview.recebe", json!({ "viewId": s(&corpo["viewId"]), "msg": corpo["msg"] }), 20000).map(|_| json!({ "ok": true })),
            "/api/extensoes/clique" => { dispara(&id, "clique", json!({ "viewId": s(&corpo["viewId"]), "handle": s(&corpo["handle"]) })); Ok(json!({ "ok": true })) }
            "/api/extensoes/comando" => {
                let cmd = s(&corpo["comando"]);
                if !pkg_de(&id).map(|p| p["contributes"]["commands"].as_array().map(|a| a.iter().any(|x| s(&x["command"]) == cmd)).unwrap_or(false)).unwrap_or(false) { return Err("Comando desconhecido.".into()); }
                dispara(&id, "comando", json!({ "comando": cmd })); Ok(json!({ "ok": true }))
            }
            "/api/extensoes/config" => { muda_config(&id, &s(&corpo["chave"]), corpo.get("valor").cloned().unwrap_or(V::Null), false)?; config_de(&id) }
            "/api/extensoes/resposta" => Ok(json!({ "ok": responde(&s(&corpo["pendente"]), corpo.get("valor").cloned().unwrap_or(V::Null)) })),
            _ => Err("404".into()),
        }
    })();
    match r { Ok(v) => ok(v), Err(e) if e == "404" => nao_encontrado(), Err(e) if e == "405" => Resposta::erro(405, "método não permitido"), Err(e) => Resposta::erro(400, &e) }
}
