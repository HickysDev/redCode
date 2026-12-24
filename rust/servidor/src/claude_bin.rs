// claude.exe: uma cópia só, fora do zip do app, em %LOCALAPPDATA%\Red Code\claude\<versão do pacote>\.
// A versão embutida (VERSAO_PACOTE) é a de partida: vem da instalação Electron antiga (mesma versão, copiada) ou do
// npm (sha512 conferido). Depois o próprio app sobe para a última do npm (verifica_atualizacao), que é o que traz
// os modelos novos da Anthropic. Qual versão usar fica em atual.json = { versao, anterior, recusada }.
use crate::js::*;
use base64::Engine;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use serde_json::{json, Value as V};
use sha2::Digest;

pub const VERSAO_PACOTE: &str = "0.3.296";
const TARBALL: &str = "https://registry.npmjs.org/@anthropic-ai/claude-agent-sdk-win32-x64/-/claude-agent-sdk-win32-x64-0.3.296.tgz";
const INTEGRIDADE: &str = "T71Y/hp0v7VtRzTOoxAsIkPa68JpB1d/VvCKTTE9GzTkbjQZHjs3S1DM06LDxSpwjITF7OCVJq14+XjN8M9t/g==";
const REGISTRO: &str = "https://registry.npmjs.org/@anthropic-ai/claude-agent-sdk-win32-x64/latest";
// Um download ou troca de versão por vez (migração, conversa e atualização podem pedir juntas)
static TRAVA: Lazy<Mutex<()>> = Lazy::new(Default::default);

// Instância de teste (PAINEL_DADOS) só lê a raiz real; com REDCODE_CLAUDE_ATUALIZA=1 usa uma raiz própria e se atualiza
fn em_teste() -> bool { std::env::var("PAINEL_DADOS").is_ok() }
fn atualiza_no_teste() -> bool { em_teste() && std::env::var("REDCODE_CLAUDE_ATUALIZA").ok().as_deref() == Some("1") }
fn raiz_real() -> String { join(&crate::config::pasta_local(), "claude") }
fn raiz() -> String { if atualiza_no_teste() { join(&crate::config::pasta_dados(), "claude") } else { raiz_real() } }
fn pasta_de(v: &str) -> String { join(&raiz(), v) }
fn exe_de(v: &str) -> String { join(&pasta_de(v), "claude.exe") }
// Versão do CLI que o exe daquela pasta tem de dizer no --version (gravada na instalação; a embutida é a do remoto.rs)
fn cli_de(v: &str) -> String {
    match std::fs::read_to_string(join(&pasta_de(v), "cli.txt")) { Ok(t) if !t.trim().is_empty() => t.trim().to_string(), _ => if v == VERSAO_PACOTE { crate::remoto::VERSAO_CLAUDE.to_string() } else { String::new() } }
}
fn responde(v: &str) -> bool {
    let cli = cli_de(v);
    !cli.is_empty() && std::path::Path::new(&exe_de(v)).is_file()
        && crate::processo::roda(&exe_de(v), &["--version"], 30000).map(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).starts_with(&cli)).unwrap_or(false)
}

fn arq_atual() -> String { join(&raiz(), "atual.json") }
fn le_atual() -> V { std::fs::read_to_string(arq_atual()).ok().and_then(|t| parse(&t)).filter(|v| v.is_object()).unwrap_or_else(|| json!({})) }
fn grava_atual(v: &V) {
    let _ = std::fs::create_dir_all(raiz());
    let tmp = format!("{}.tmp", arq_atual());
    if std::fs::write(&tmp, v.to_string()).is_ok() { let _ = std::fs::rename(&tmp, arq_atual()); }
}
// Qual versão usar: a atual; se o exe dela sumiu, a anterior; senão a embutida (corrige o atual.json e não volta para a
// que sumiu: ela vira "recusada", senão o próximo ciclo a baixaria de novo)
pub fn versao_atual() -> String {
    let a = le_atual();
    let candidatas: Vec<String> = [gs(&a, &["versao"]), gs(&a, &["anterior"]), VERSAO_PACOTE.to_string()].into_iter().filter(|x| !x.is_empty()).collect();
    for (i, c) in candidatas.iter().enumerate() {
        if !std::path::Path::new(&exe_de(c)).is_file() { continue; }
        if i > 0 && !gs(&a, &["versao"]).is_empty() {
            let mut b = a.clone();
            set(&mut b, "recusada", json!(gs(&a, &["versao"])));
            set(&mut b, "versao", json!(c));
            if gs(&a, &["anterior"]) == *c { set(&mut b, "anterior", json!("")); }
            grava_atual(&b);
            crate::log::linha(&format!("Claude Code: o exe da {} sumiu; usando a {}", gs(&a, &["versao"]), c));
        }
        return c.clone();
    }
    VERSAO_PACOTE.to_string()
}
pub fn pasta() -> String { pasta_de(&versao_atual()) }
pub fn fixado() -> String { exe_de(&versao_atual()) }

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
pub fn fixado_responde() -> bool { responde(&versao_atual()) }

// Copia o da instalação Electron (pasta do programa antiga) se for da versão embutida
pub fn de_instalacao_antiga(pasta_programa: &str) -> bool {
    let base = join(pasta_programa, r"resources\app\node_modules\@anthropic-ai\claude-agent-sdk-win32-x64");
    let versao = std::fs::read_to_string(join(&base, "package.json")).ok().and_then(|t| parse(&t)).map(|j| s(&j["version"])).unwrap_or_default();
    let exe = join(&base, "claude.exe");
    if versao != VERSAO_PACOTE || !std::path::Path::new(&exe).is_file() { return false; }
    copia_exe(&exe)
}
fn copia_exe(exe: &str) -> bool {
    let destino = exe_de(VERSAO_PACOTE);
    if std::fs::create_dir_all(pasta_de(VERSAO_PACOTE)).is_err() { return false; }
    let tmp = destino.clone() + ".parcial";
    if std::fs::copy(exe, &tmp).is_err() { return false; }
    if std::fs::rename(&tmp, &destino).is_err() { let _ = std::fs::remove_file(&tmp); return false; }
    if responde(VERSAO_PACOTE) { true } else { let _ = std::fs::remove_file(&destino); false }
}
// Baixa um pacote do npm, confere o sha512 e extrai só o claude.exe (tar.exe do Windows) para a pasta da versão
fn baixa_pacote(url: &str, integridade: &str, versao: &str, avisa: &dyn Fn(&str)) -> Result<(), String> {
    let r = ureq::get(url).timeout(std::time::Duration::from_secs(900)).call().map_err(|e| format!("Sem acesso ao npm: {}", e))?;
    let mut bytes = vec![];
    std::io::Read::read_to_end(&mut r.into_reader(), &mut bytes).map_err(|e| e.to_string())?;
    let hash = base64::engine::general_purpose::STANDARD.encode(sha2::Sha512::digest(&bytes));
    if hash != integridade { return Err("O arquivo baixado do Claude Code não confere (sha512). Nada foi trocado.".into()); }
    // Pasta temporária por processo (outro Red Code baixando ao mesmo tempo não apaga esta)
    let tmp = join(&raiz(), &format!(".baixando-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let tgz = join(&tmp, "pacote.tgz");
    std::fs::write(&tgz, &bytes).map_err(|e| e.to_string())?;
    avisa("Extraindo o Claude Code");
    let tar = join(&join(&std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()), "System32"), "tar.exe");
    let ok = crate::processo::roda(&tar, &["-xzf", &tgz, "-C", &tmp, "package/claude.exe"], 300000).map(|o| o.status.success()).unwrap_or(false);
    let extraido = join(&tmp, r"package\claude.exe");
    if !ok || !std::path::Path::new(&extraido).is_file() { let _ = std::fs::remove_dir_all(&tmp); return Err("Não deu para extrair o Claude Code.".into()); }
    let r = (|| {
        std::fs::create_dir_all(pasta_de(versao)).map_err(|e| e.to_string())?;
        std::fs::rename(&extraido, exe_de(versao)).or_else(|_| std::fs::copy(&extraido, exe_de(versao)).map(|_| ())).map_err(|e| e.to_string())
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    r
}
// A versão embutida (primeira abertura sem a instalação antiga, ou quando todas sumiram)
pub fn baixa(avisa: &dyn Fn(&str)) -> Result<(), String> {
    // Quem chega depois espera e aproveita o resultado
    let _vez = TRAVA.lock();
    if fixado_responde() { return Ok(()); }
    // Teste com raiz própria: copia a embutida da raiz real em vez de baixar de novo
    if atualiza_no_teste() {
        let real = join(&join(&raiz_real(), VERSAO_PACOTE), "claude.exe");
        if std::path::Path::new(&real).is_file() && copia_exe(&real) { return Ok(()); }
    }
    avisa("Baixando o Claude Code (uma vez só, ~90 MB)");
    // REDCODE_CLAUDE_URL: só para testar o cenário "npm bloqueado"
    let url = std::env::var("REDCODE_CLAUDE_URL").unwrap_or_else(|_| TARBALL.to_string());
    baixa_pacote(&url, INTEGRIDADE, VERSAO_PACOTE, avisa)?;
    if !responde(VERSAO_PACOTE) { let _ = std::fs::remove_file(exe_de(VERSAO_PACOTE)); return Err("O Claude Code baixado não abriu.".into()); }
    Ok(())
}
// Sem claude.exe na hora de abrir uma conversa: baixa em segundo plano (um download por vez) e devolve a explicação
static BAIXANDO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static ULTIMO_ERRO: Lazy<Mutex<String>> = Lazy::new(Default::default);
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

// ---------- Atualização para a última do npm (traz os modelos novos) ----------
fn mais_nova(a: &str, b: &str) -> bool {
    let p = |v: &str| v.split('.').map(|x| x.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    p(a) > p(b)
}
pub fn verifica_atualizacao() {
    if std::env::var("REDCODE_CLAUDE_FIXO").ok().as_deref() == Some("1") || (em_teste() && !atualiza_no_teste()) { return; }
    let _vez = TRAVA.lock();
    let atual = versao_atual();
    // Exe da atual que deixou de responder: volta para a anterior (ou embutida) e não tenta mais esta versão
    if std::path::Path::new(&exe_de(&atual)).is_file() && !responde(&atual) && atual != VERSAO_PACOTE {
        let a = le_atual();
        let volta = [gs(&a, &["anterior"]), VERSAO_PACOTE.to_string()].into_iter().find(|v| !v.is_empty() && responde(v));
        if let Some(v) = volta {
            grava_atual(&json!({ "versao": v, "anterior": "", "recusada": atual }));
            crate::rotas::limpa_cache_modelos();
            crate::log::linha(&format!("Claude Code {} não respondeu; voltei para a {}", atual, v));
        }
        return;
    }
    // REDCODE_CLAUDE_REGISTRO: só para testar o cenário "npm bloqueado"
    let registro = std::env::var("REDCODE_CLAUDE_REGISTRO").unwrap_or_else(|_| REGISTRO.to_string());
    let reg = match ureq::get(&registro).timeout(std::time::Duration::from_secs(30)).call().map_err(|e| e.to_string()).and_then(|r| r.into_json::<V>().map_err(|e| e.to_string())) {
        Ok(r) => r,
        Err(e) => { crate::log::linha(&format!("Claude Code: não deu para conferir a versão no npm ({})", e)); return; }
    };
    let nova = gs(&reg, &["version"]);
    let url = gs(&reg, &["dist", "tarball"]);
    let integridade = gs(&reg, &["dist", "integrity"]).strip_prefix("sha512-").unwrap_or("").to_string();
    let a = le_atual();
    if nova.is_empty() || !mais_nova(&nova, &atual) || nova == gs(&a, &["recusada"]) { return; }
    if !url.starts_with("https://registry.npmjs.org/") || integridade.is_empty() { crate::log::linha("Claude Code: o registro do npm veio sem tarball/sha512 válidos"); return; }
    crate::log::linha(&format!("Claude Code: baixando a {} (estava na {})", nova, atual));
    let recusa = |motivo: String| {
        let _ = std::fs::remove_dir_all(pasta_de(&nova));
        let mut b = le_atual(); if !b.is_object() { b = json!({}); }
        if gs(&b, &["versao"]).is_empty() { set(&mut b, "versao", json!(atual)); }
        set(&mut b, "recusada", json!(nova));
        grava_atual(&b);
        crate::log::linha(&format!("Claude Code {} recusada: {}", nova, motivo));
    };
    if let Err(e) = baixa_pacote(&url, &integridade, &nova, &|t| crate::log::linha(t)) {
        // Rede caiu no meio: tenta de novo no próximo ciclo (não recusa a versão)
        let _ = std::fs::remove_dir_all(pasta_de(&nova));
        crate::log::linha(&format!("Claude Code: download da {} falhou ({})", nova, e));
        return;
    }
    // O CLI diz a própria versão (primeira palavra do --version): vira o cli.txt
    let cli = crate::processo::roda(&exe_de(&nova), &["--version"], 30000).filter(|o| o.status.success()).and_then(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().next().map(|x| x.to_string()));
    let Some(cli) = cli else { return recusa("o exe não respondeu ao --version".into()) };
    let _ = std::fs::write(join(&pasta_de(&nova), "cli.txt"), &cli);
    // Teste do protocolo sem gastar token: o mesmo handshake das sondas, com o exe novo, tem de listar os modelos
    match crate::chat_processo::testa_protocolo(&exe_de(&nova), &nova) {
        Ok(n) if n > 0 => {}
        Ok(_) => return recusa("o handshake não trouxe modelos".into()),
        Err(e) => return recusa(format!("o handshake falhou ({})", e)),
    }
    grava_atual(&json!({ "versao": nova, "anterior": atual, "recusada": gs(&a, &["recusada"]) }));
    crate::rotas::limpa_cache_modelos();
    crate::log::linha(&format!("Claude Code atualizado para a {} ({})", nova, cli));
    drop(_vez);
    let liberado = limpa_antigos();
    if liberado > 0 { crate::log::linha(&format!("Claude Code: versões antigas apagadas ({} MB)", liberado / 1048576)); }
}
// 2 min depois de abrir e a cada 6 h
pub fn inicia_vigia() {
    std::thread::spawn(|| { std::thread::sleep(std::time::Duration::from_secs(120)); loop { verifica_atualizacao(); std::thread::sleep(std::time::Duration::from_secs(6 * 3600)); } });
}

// Mantém só a atual e a anterior; apaga as cópias .old que o auto-update do Claude deixa (só com a atual funcionando).
// Pasta em uso (conversa aberta com aquele exe) não sai: o rename falha e ela fica para a próxima vez
pub fn limpa_antigos() -> u64 {
    if !fixado_responde() { return 0; }
    let _vez = TRAVA.lock();
    let atual = versao_atual();
    let anterior = gs(&le_atual(), &["anterior"]);
    let mut liberado = 0;
    if let Ok(l) = std::fs::read_dir(raiz()) {
        for e in l.flatten() {
            let nome = e.file_name().to_string_lossy().to_string();
            if nome.starts_with('.') || nome == atual || nome == anterior || !e.file_type().map(|t| t.is_dir()).unwrap_or(false) { continue; }
            let p = e.path().to_string_lossy().to_string();
            let fora = join(&raiz(), &format!(".apagar-{}", nome));
            let t = crate::disco::tamanho(&p);
            if std::fs::rename(&p, &fora).is_ok() && std::fs::remove_dir_all(&fora).is_ok() { liberado += t; }
        }
        // Sobras de apagar/baixar interrompidos
        for e in std::fs::read_dir(raiz()).into_iter().flatten().flatten() {
            let nome = e.file_name().to_string_lossy().to_string();
            if nome.starts_with(".apagar-") || (nome.starts_with(".baixando-") && nome != format!(".baixando-{}", std::process::id())) { let _ = std::fs::remove_dir_all(e.path()); }
        }
    }
    if let Ok(l) = std::fs::read_dir(pasta()) {
        for e in l.flatten() {
            if e.file_name().to_string_lossy().starts_with("claude.exe.old") { liberado += e.metadata().map(|m| m.len()).unwrap_or(0); let _ = std::fs::remove_file(e.path()); }
        }
    }
    liberado
}
