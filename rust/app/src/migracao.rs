// Migração da instalação Electron (2.0.x) para o Red Code em Rust, na primeira abertura depois da atualização:
// 1) claude.exe: copia o da instalação antiga (mesma versão) ou baixa do npm; só depois apaga as cópias velhas
// 2) preferências da página (localStorage do Electron, chaves painelPref_*): regravadas no WebView2 no 1º carregamento
// 3) só com a janela aberta e o claude.exe funcionando: apaga as sobras do Electron (lista fechada) e os caches do Chromium
use servidor::js::*;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde_json::{json, Value as V};
use tauri::AppHandle;

static PREFS: Lazy<Mutex<Option<Vec<(String, String)>>>> = Lazy::new(Default::default);
static CLAUDE_OK: Lazy<Mutex<bool>> = Lazy::new(Default::default);
fn marca(nome: &str) -> String { join(&servidor::config::pasta_dados(), &format!(".migracao-{}", nome)) }
fn feito(nome: &str) -> bool { std::path::Path::new(&marca(nome)).exists() }
fn conclui(nome: &str) { let _ = std::fs::write(marca(nome), servidor::js::iso_agora()); }
fn pasta_programa() -> String { std::env::current_exe().ok().and_then(|p| p.parent().map(|x| x.to_string_lossy().to_string())).unwrap_or_default() }
fn registra(t: &str) { crate::sistema::registra(&format!("migração: {}", t)); }

pub fn antes_da_janela() {
    // Preferências do Electron lidas antes da janela abrir (a cópia do leveldb evita a trava de outro processo)
    if !feito("preferencias") { *PREFS.lock() = le_preferencias_electron(); }
    std::thread::spawn(|| {
        let ok = garante_claude();
        *CLAUDE_OK.lock() = ok;
        if ok { let liberado = servidor::claude_bin::limpa_antigos(); if liberado > 0 { registra(&format!("cópias velhas do claude.exe apagadas ({} MB)", liberado / 1048576)); } }
    });
}
fn garante_claude() -> bool {
    if servidor::claude_bin::fixado_responde() { return true; }
    if servidor::claude_bin::de_instalacao_antiga(&pasta_programa()) { registra("claude.exe reaproveitado da instalação antiga"); return true; }
    match servidor::claude_bin::baixa(&|t| registra(t)) {
        Ok(_) => { registra("claude.exe baixado do npm"); true }
        Err(e) => { registra(&format!("sem claude.exe da versão fixada: {} (usa o do PATH, se houver)", e)); false }
    }
}

// localStorage do Electron: %APPDATA%\Red Code\Local Storage\leveldb, chaves "_http://127.0.0.1:4317\0\1painelPref_..."
fn le_preferencias_electron() -> Option<Vec<(String, String)>> {
    let origem = join(&servidor::config::pasta_dados(), r"Local Storage\leveldb");
    if !std::path::Path::new(&origem).exists() { return None; }
    let copia = join(&servidor::config::pasta_local(), "leveldb-electron");
    let _ = std::fs::remove_dir_all(&copia);
    std::fs::create_dir_all(&copia).ok()?;
    for e in std::fs::read_dir(&origem).ok()?.flatten() { if e.file_name() != "LOCK" { let _ = std::fs::copy(e.path(), join(&copia, &e.file_name().to_string_lossy())); } }
    let mut op = rusty_leveldb::Options::default();
    op.create_if_missing = false;
    let mut db = rusty_leveldb::DB::open(&copia, op).ok()?;
    let mut it = db.new_iter().ok()?;
    let mut prefs = vec![];
    use rusty_leveldb::LdbIterator;
    while let Some((k, v)) = it.next() {
        // Chave: "_" + origem + "\0" + 1 + nome (latin1); valor: 1 + latin1, ou 0 + UTF-16LE
        let Some(i) = k.iter().position(|&b| b == 0) else { continue };
        let origem_k = String::from_utf8_lossy(&k[1.min(k.len())..i]).to_string();
        if !origem_k.starts_with("http://127.0.0.1:") && !origem_k.starts_with("http://localhost:") { continue; }
        let nome = decodifica(&k[i + 1..]);
        if !nome.starts_with("painelPref_") || v.is_empty() { continue; }
        prefs.push((nome, decodifica(&v)));
    }
    let _ = std::fs::remove_dir_all(&copia);
    registra(&format!("{} preferências da página encontradas no Electron", prefs.len()));
    Some(prefs)
}
fn decodifica(b: &[u8]) -> String {
    match b.first() {
        Some(0) => { let u: Vec<u16> = b[1..].chunks(2).filter(|c| c.len() == 2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect(); String::from_utf16_lossy(&u) }
        Some(1) => b[1..].iter().map(|&x| x as char).collect(),
        _ => String::from_utf8_lossy(b).to_string(),
    }
}

// A página principal carregou: grava as preferências antigas (só as que ainda não existem) e recarrega uma vez; depois,
// com o claude.exe pronto, faz a limpeza das sobras do Electron
pub fn pagina_carregou(app: &AppHandle) {
    if let Some(prefs) = PREFS.lock().take() {
        if !prefs.is_empty() {
            let mapa: serde_json::Map<String, V> = prefs.into_iter().map(|(k, v)| (k, V::String(v))).collect();
            let js = format!("(() => {{ const p = {}; let mudou = false; for (const [k, v] of Object.entries(p)) if (localStorage.getItem(k) === null) {{ localStorage.setItem(k, v); mudou = true; }} if (mudou) location.reload(); }})()", V::Object(mapa));
            if let Some(j) = crate::janelas::principal(app) { let _ = j.eval(&js); }
        }
        conclui("preferencias");
        return;
    }
    if feito("limpeza") { return; }
    // Só na instalação de verdade (Red Code.exe portátil), nunca rodando um build de teste ou pelo código
    let eh_instalado = std::env::current_exe().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string())).as_deref() == Some("Red Code.exe");
    if !eh_instalado || servidor::config::pasta_fonte().is_some() { return; }
    // Uma limpeza só, mesmo se a página carregar de novo enquanto ela roda
    static LIMPANDO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if LIMPANDO.swap(true, std::sync::atomic::Ordering::SeqCst) { return; }
    std::thread::spawn(|| {
        // Espera o claude.exe (o download pode estar em andamento)
        for _ in 0..600 { if *CLAUDE_OK.lock() { break; } std::thread::sleep(std::time::Duration::from_secs(1)); }
        if !*CLAUDE_OK.lock() { registra("limpeza adiada: o claude.exe da versão fixada ainda não está pronto"); return; }
        let liberado = limpa_electron();
        registra(&format!("sobras do Electron apagadas ({} MB)", liberado / 1048576));
        conclui("limpeza");
    });
}
// Lista fechada do que o Electron deixa na pasta do programa e dos caches do Chromium na pasta de dados
const SOBRAS_PROGRAMA: &[&str] = &["resources", "locales", "LICENSE", "LICENSES.chromium.html", "chrome_100_percent.pak", "chrome_200_percent.pak", "resources.pak", "icudtl.dat",
    "d3dcompiler_47.dll", "dxcompiler.dll", "dxil.dll", "ffmpeg.dll", "libEGL.dll", "libGLESv2.dll", "snapshot_blob.bin", "v8_context_snapshot.bin", "version", "vk_swiftshader.dll", "vk_swiftshader_icd.json", "vulkan-1.dll"];
const CACHES_DADOS: &[&str] = &["Cache", "Code Cache", "GPUCache", "DawnGraphiteCache", "DawnWebGPUCache", "Shared Dictionary", "SharedStorage", "SharedStorage-wal", "VideoDecodeStats", "blob_storage", "shared_proto_db", "DIPS", "DIPS-wal", "atualizacao"];
fn limpa_electron() -> u64 {
    let mut liberado = 0;
    let prog = pasta_programa();
    // Só se for mesmo a pasta de uma instalação portátil que veio do Electron (tem o exe e a assinatura do Electron);
    // nunca a pasta do repositório nem uma instalação já Rust (que pode trazer "resources" ou LICENSE próprios)
    let do_electron = [r"resources\app", "v8_context_snapshot.bin", "chrome_100_percent.pak"].iter().any(|x| std::path::Path::new(&join(&prog, x)).exists());
    if do_electron && std::path::Path::new(&join(&prog, "Red Code.exe")).exists() && servidor::config::pasta_fonte().is_none() {
        for n_ in SOBRAS_PROGRAMA { liberado += apaga(&join(&prog, n_)); }
    }
    for n_ in CACHES_DADOS { liberado += apaga(&join(&servidor::config::pasta_dados(), n_)); }
    liberado
}
fn apaga(c: &str) -> u64 {
    let t = servidor::disco::tamanho(c);
    let ok = if std::path::Path::new(c).is_dir() { std::fs::remove_dir_all(c).is_ok() } else { std::fs::remove_file(c).is_ok() };
    if ok { t } else { 0 }
}
pub fn _estado() -> V { json!({ "preferencias": feito("preferencias"), "limpeza": feito("limpeza") }) }
