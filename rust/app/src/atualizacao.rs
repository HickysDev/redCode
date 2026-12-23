// Atualização pelo exe (desktop/atualizacao.js): confere a última release do GitHub, baixa o zip, extrai e troca o
// próprio exe (renomeia o atual para "Red Code.old.exe", põe o novo no lugar e reabre). Mesmo critério de antes:
// release "latest", tag vX.Y.Z maior, asset *portatil*.zip com "Red Code\Red Code.exe" dentro.
use servidor::js::*;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde_json::{json, Value as V};

const REPO: &str = "HickysDev/redCode";
static ESTADO: Lazy<Mutex<V>> = Lazy::new(|| Mutex::new(json!({ "fase": "nada" })));
static RELEASE: Lazy<Mutex<Option<V>>> = Lazy::new(Default::default);
static DISPENSADA: Lazy<Mutex<String>> = Lazy::new(Default::default);
pub static PRONTA: Lazy<Mutex<Option<String>>> = Lazy::new(Default::default);
pub static AO_MUDAR: once_cell::sync::OnceCell<Box<dyn Fn(&V) + Send + Sync>> = once_cell::sync::OnceCell::new();

pub fn versao() -> &'static str { servidor::config::versao() }
fn registra(t: &str) { servidor::log::linha(&format!("atualização: {}", t)); }
pub fn estado() -> V { ESTADO.lock().clone() }
fn muda(m: V) { let mut e = ESTADO.lock(); for (k, v) in m.as_object().unwrap() { set(&mut e, k, v.clone()); } let c = e.clone(); drop(e); if let Some(f) = AO_MUDAR.get() { f(&c); } }
fn numeros(v: &str) -> Vec<i64> { v.trim_start_matches(['v', 'V']).split(['.', '-']).map(|x| x.parse().unwrap_or(0)).collect() }
pub fn mais_nova(a: &str, b: &str) -> bool { let (x, y) = (numeros(a), numeros(b)); for i in 0..x.len().max(y.len()) { let (p, q) = (*x.get(i).unwrap_or(&0), *y.get(i).unwrap_or(&0)); if p != q { return p > q; } } false }
fn pede_json(url: &str) -> Result<V, String> {
    ureq::get(url).set("User-Agent", "red-code").set("Accept", "application/vnd.github+json").timeout(std::time::Duration::from_secs(10)).call().map_err(|e| e.to_string())?.into_json().map_err(|e| e.to_string())
}
pub fn release_nova() -> Result<Option<V>, String> {
    let r = pede_json(&format!("https://api.github.com/repos/{}/releases/latest", REPO))?;
    let v = gs(&r, &["tag_name"]).trim_start_matches(['v', 'V']).to_string();
    if v.is_empty() || !mais_nova(&v, versao()) { return Ok(None); }
    let zip = r["assets"].as_array().and_then(|a| a.iter().find(|x| { let n_ = gs(x, &["name"]).to_lowercase(); n_.contains("portatil") && n_.ends_with(".zip") })).cloned();
    let Some(z) = zip else { registra(&format!("a release {} não tem o zip portátil", v)); return Ok(None) };
    Ok(Some(json!({ "versao": v, "url": z["browser_download_url"], "tamanho": z["size"], "notas": fatia(&gs(&r, &["body"]), 1500), "pagina": r["html_url"] })))
}
// Devolve o que achou: nova, ultima, ocupado ou erro (o botão de buscar mostra)
pub fn verifica() -> V {
    let fase = gs(&ESTADO.lock(), &["fase"]);
    if fase == "baixando" || fase == "pronta" { return json!({ "resultado": "ocupado" }); }
    match release_nova() {
        Err(e) => { registra(&format!("não deu para conferir as releases: {}", e)); json!({ "resultado": "erro", "erro": e }) }
        Ok(None) => { registra(&format!("já está na última versão ({})", versao())); json!({ "resultado": "ultima" }) }
        Ok(Some(info)) => {
            if *DISPENSADA.lock() == gs(&info, &["versao"]) { return json!({ "resultado": "nova" }); }
            registra(&format!("versão {} disponível", gs(&info, &["versao"])));
            muda(json!({ "fase": "disponivel", "modo": "exe", "versao": info["versao"], "atual": versao(), "tamanho": info["tamanho"], "notas": info["notas"] }));
            *RELEASE.lock() = Some(info);
            json!({ "resultado": "nova" })
        }
    }
}
fn pasta() -> String { join(&servidor::config::pasta_local(), "atualizacao") }
pub fn baixa() {
    let Some(info) = RELEASE.lock().clone() else { return };
    if gs(&ESTADO.lock(), &["fase"]) == "baixando" { return; }
    muda(json!({ "fase": "baixando", "progresso": 0 }));
    std::thread::spawn(move || {
        let r = (|| -> Result<String, String> {
            let _ = std::fs::remove_dir_all(pasta());
            std::fs::create_dir_all(pasta()).map_err(|e| e.to_string())?;
            let zip = join(&pasta(), &format!("RedCode-{}.zip", gs(&info, &["versao"])));
            registra(&format!("baixando a versão {}", gs(&info, &["versao"])));
            let resp = ureq::get(&gs(&info, &["url"])).set("User-Agent", "red-code").timeout(std::time::Duration::from_secs(1800)).call().map_err(|e| e.to_string())?;
            let total = n(&info["tamanho"]).max(1.0);
            let mut leitor = resp.into_reader();
            let mut f = std::fs::File::create(&zip).map_err(|e| e.to_string())?;
            let (mut lidos, mut ultimo) = (0f64, 0f64);
            let mut buf = vec![0u8; 1 << 16];
            loop {
                use std::io::{Read, Write};
                let k = leitor.read(&mut buf).map_err(|e| e.to_string())?;
                if k == 0 { break; }
                f.write_all(&buf[..k]).map_err(|e| e.to_string())?;
                lidos += k as f64;
                let p = (lidos / total).min(1.0);
                if p - ultimo >= 0.01 { ultimo = p; muda(json!({ "progresso": crate::num_f(p) })); }
            }
            drop(f);
            let novo = join(&pasta(), "novo");
            std::fs::create_dir_all(&novo).map_err(|e| e.to_string())?;
            let tar = join(&join(&std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()), "System32"), "tar.exe");
            let ok_ = servidor::processo::roda(&tar, &["-xf", &zip, "-C", &novo], 600000).map(|o| o.status.success()).unwrap_or(false);
            let dentro = join(&novo, "Red Code");
            if !ok_ || !std::path::Path::new(&join(&dentro, "Red Code.exe")).exists() { return Err("o zip baixado não tem o Red Code.exe".into()); }
            let _ = std::fs::remove_file(&zip);
            Ok(dentro)
        })();
        match r {
            Ok(d) => { registra(&format!("versão {} pronta para instalar", gs(&info, &["versao"]))); *PRONTA.lock() = Some(d); muda(json!({ "fase": "pronta" })); }
            Err(e) => { registra(&format!("falhou: {}", e)); muda(json!({ "fase": "erro", "erro": e })); }
        }
    });
}
pub fn dispensa() { *DISPENSADA.lock() = gs(&ESTADO.lock(), &["versao"]); muda(json!({ "fase": "nada" })); }
pub fn versoes() -> V {
    let (github, erro) = match pede_json(&format!("https://raw.githubusercontent.com/{}/main/package.json?t={}", REPO, agora_ms() as u64)) { Ok(r) => (gs(&r, &["version"]), String::new()), Err(e) => (String::new(), e) };
    json!({ "atual": versao(), "github": github, "erro": erro, "maisNova": !github.is_empty() && mais_nova(&github, versao()) })
}
// Troca o exe e o resto da pasta do programa pela versão nova. O exe em uso pode ser renomeado (não apagado), então:
// atual -> "Red Code.old.exe", novo no lugar; os outros arquivos da pasta nova são copiados por cima
pub fn aplica() -> bool {
    let Some(novo) = PRONTA.lock().take() else { return false };
    let Ok(exe) = std::env::current_exe() else { return false };
    let pasta_app = exe.parent().unwrap().to_path_buf();
    let velho = pasta_app.join("Red Code.old.exe");
    let _ = std::fs::remove_file(&velho);
    // Falhou: a versão baixada continua pronta e o cartão mostra o erro (sem fingir que instalou)
    let falha = |motivo: &str| { registra(motivo); *PRONTA.lock() = Some(novo.clone()); muda(json!({ "fase": "erro", "erro": "Não deu para instalar a versão nova (o programa está em uso ou sem permissão na pasta). Tente de novo." })); false };
    if std::fs::rename(&exe, &velho).is_err() { return falha("não deu para renomear o exe atual"); }
    fn copia(de: &std::path::Path, para: &std::path::Path) -> std::io::Result<()> {
        std::fs::create_dir_all(para)?;
        for e in std::fs::read_dir(de)? { let e = e?; let alvo = para.join(e.file_name()); if e.file_type()?.is_dir() { copia(&e.path(), &alvo)?; } else { std::fs::copy(e.path(), &alvo)?; } }
        Ok(())
    }
    if let Err(e) = copia(std::path::Path::new(&novo), &pasta_app) {
        let _ = std::fs::remove_file(&exe);
        let _ = std::fs::rename(&velho, &exe);
        return falha(&format!("cópia da versão nova falhou: {}; voltei o exe antigo", e));
    }
    let _ = std::fs::remove_dir_all(pasta());
    registra("versão nova instalada");
    true
}
// Na abertura: o exe antigo da troca já não está em uso
pub fn limpa_exe_antigo() {
    if let Ok(exe) = std::env::current_exe() { let _ = std::fs::remove_file(exe.parent().unwrap().join("Red Code.old.exe")); }
}
pub fn inicia_vigia() {
    std::thread::spawn(|| { std::thread::sleep(std::time::Duration::from_secs(8)); loop { verifica(); std::thread::sleep(std::time::Duration::from_secs(6 * 3600)); } });
}
