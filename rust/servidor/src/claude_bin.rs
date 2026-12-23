// claude.exe: uma cópia só, da versão fixada, em %LOCALAPPDATA%\Red Code\claude\<versão>\ (fora do zip do app).
// Ordem: a já baixada → a da instalação Electron antiga (mesma versão, copiada) → baixa do npm (sha512 conferido) → PATH
use crate::js::*;
use base64::Engine;
use sha2::Digest;

pub const VERSAO_PACOTE: &str = "0.3.296";
const TARBALL: &str = "https://registry.npmjs.org/@anthropic-ai/claude-agent-sdk-win32-x64/-/claude-agent-sdk-win32-x64-0.3.296.tgz";
const INTEGRIDADE: &str = "T71Y/hp0v7VtRzTOoxAsIkPa68JpB1d/VvCKTTE9GzTkbjQZHjs3S1DM06LDxSpwjITF7OCVJq14+XjN8M9t/g==";

pub fn pasta() -> String { join(&join(&crate::config::pasta_local(), "claude"), VERSAO_PACOTE) }
pub fn fixado() -> String { join(&pasta(), "claude.exe") }

// Onde está o claude.exe agora (sem baixar nada)
pub fn caminho() -> Option<String> {
    if std::path::Path::new(&fixado()).is_file() { return Some(fixado()); }
    // Rodando pelo clone: o do node_modules
    if let Some(f) = crate::config::pasta_fonte() {
        let p = join(&f, r"node_modules\@anthropic-ai\claude-agent-sdk-win32-x64\claude.exe");
        if std::path::Path::new(&p).is_file() { return Some(p); }
    }
    for p in std::env::var("PATH").unwrap_or_default().split(';') {
        if p.is_empty() { continue; }
        let c = join(p, "claude.exe");
        if std::path::Path::new(&c).is_file() { return Some(c); }
    }
    None
}
pub fn fixado_responde() -> bool {
    std::path::Path::new(&fixado()).is_file()
        && crate::processo::roda(&fixado(), &["--version"], 30000).map(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).starts_with(crate::remoto::VERSAO_CLAUDE)).unwrap_or(false)
}
// Copia o da instalação Electron (pasta do programa antiga) se for da mesma versão
pub fn de_instalacao_antiga(pasta_programa: &str) -> bool {
    let base = join(pasta_programa, r"resources\app\node_modules\@anthropic-ai\claude-agent-sdk-win32-x64");
    let versao = std::fs::read_to_string(join(&base, "package.json")).ok().and_then(|t| parse(&t)).map(|j| s(&j["version"])).unwrap_or_default();
    let exe = join(&base, "claude.exe");
    if versao != VERSAO_PACOTE || !std::path::Path::new(&exe).is_file() { return false; }
    if std::fs::create_dir_all(pasta()).is_err() { return false; }
    let tmp = fixado() + ".parcial";
    if std::fs::copy(&exe, &tmp).is_err() { return false; }
    if std::fs::rename(&tmp, fixado()).is_err() { let _ = std::fs::remove_file(&tmp); return false; }
    if fixado_responde() { true } else { let _ = std::fs::remove_file(fixado()); false }
}
// Baixa o pacote do npm, confere o sha512 e extrai só o claude.exe (tar.exe do Windows)
pub fn baixa(avisa: &dyn Fn(&str)) -> Result<(), String> {
    // Um download por vez (migração e conversa podem pedir juntas): quem chega depois espera e aproveita o resultado
    static TRAVA: once_cell::sync::Lazy<parking_lot::Mutex<()>> = once_cell::sync::Lazy::new(Default::default);
    let _vez = TRAVA.lock();
    if fixado_responde() { return Ok(()); }
    avisa("Baixando o Claude Code (uma vez só, ~90 MB)");
    // REDCODE_CLAUDE_URL: só para testar o cenário "npm bloqueado"
    let url = std::env::var("REDCODE_CLAUDE_URL").unwrap_or_else(|_| TARBALL.to_string());
    let r = ureq::get(&url).timeout(std::time::Duration::from_secs(900)).call().map_err(|e| format!("Sem acesso ao npm: {}", e))?;
    let mut bytes = vec![];
    std::io::Read::read_to_end(&mut r.into_reader(), &mut bytes).map_err(|e| e.to_string())?;
    let hash = base64::engine::general_purpose::STANDARD.encode(sha2::Sha512::digest(&bytes));
    if hash != INTEGRIDADE { return Err("O arquivo baixado do Claude Code não confere (sha512). Nada foi trocado.".into()); }
    let tmp = join(&crate::config::pasta_local(), "claude-baixando");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let tgz = join(&tmp, "pacote.tgz");
    std::fs::write(&tgz, &bytes).map_err(|e| e.to_string())?;
    avisa("Extraindo o Claude Code");
    let tar = join(&join(&std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()), "System32"), "tar.exe");
    let ok = crate::processo::roda(&tar, &["-xzf", &tgz, "-C", &tmp, "package/claude.exe"], 300000).map(|o| o.status.success()).unwrap_or(false);
    let extraido = join(&tmp, r"package\claude.exe");
    if !ok || !std::path::Path::new(&extraido).is_file() { let _ = std::fs::remove_dir_all(&tmp); return Err("Não deu para extrair o Claude Code.".into()); }
    std::fs::create_dir_all(pasta()).map_err(|e| e.to_string())?;
    std::fs::rename(&extraido, fixado()).or_else(|_| std::fs::copy(&extraido, fixado()).map(|_| ())).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(&tmp);
    if !fixado_responde() { let _ = std::fs::remove_file(fixado()); return Err("O Claude Code baixado não abriu.".into()); }
    Ok(())
}
// Sem claude.exe na hora de abrir uma conversa: baixa em segundo plano (um download por vez) e devolve a explicação
static BAIXANDO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static ULTIMO_ERRO: once_cell::sync::Lazy<parking_lot::Mutex<String>> = once_cell::sync::Lazy::new(Default::default);
pub fn explica_ausente() -> String {
    use std::sync::atomic::Ordering;
    if !BAIXANDO.swap(true, Ordering::SeqCst) {
        std::thread::spawn(|| {
            let r = baixa(&|t| crate::log::linha(t));
            *ULTIMO_ERRO.lock() = r.err().unwrap_or_default();
            BAIXANDO.store(false, Ordering::SeqCst);
        });
    }
    let erro = ULTIMO_ERRO.lock().clone();
    if erro.is_empty() { "O Claude Code (claude.exe) ainda não está neste computador. O Red Code está baixando agora (uma vez só, ~90 MB): tente de novo em alguns minutos.".into() }
    else { format!("O Claude Code (claude.exe) não está neste computador e o download falhou ({}). O Red Code tenta de novo a cada conversa; se a rede bloqueia registry.npmjs.org, peça a liberação ao TI.", erro) }
}
// Apaga versões antigas e as cópias .old que o auto-update do Claude deixa (só com a fixada funcionando)
pub fn limpa_antigos() -> u64 {
    if !fixado_responde() { return 0; }
    let base = join(&crate::config::pasta_local(), "claude");
    let mut liberado = 0;
    if let Ok(l) = std::fs::read_dir(&base) {
        for e in l.flatten() {
            let nome = e.file_name().to_string_lossy().to_string();
            let p = e.path().to_string_lossy().to_string();
            if nome != VERSAO_PACOTE && e.file_type().map(|t| t.is_dir()).unwrap_or(false) { liberado += crate::disco::tamanho(&p); let _ = std::fs::remove_dir_all(&p); }
        }
    }
    if let Ok(l) = std::fs::read_dir(pasta()) {
        for e in l.flatten() {
            if e.file_name().to_string_lossy().starts_with("claude.exe.old") { liberado += e.metadata().map(|m| m.len()).unwrap_or(0); let _ = std::fs::remove_file(e.path()); }
        }
    }
    liberado
}
