// Servidores remotos (SSH) — remoto.js. Tudo pelo ssh.exe do Windows. O "preparar" (que no JS usava o ssh2 com senha)
// agora: ssh-keyscan lê a chave do servidor (a pessoa confirma o fingerprint), ela vai para o known_hosts próprio e a
// senha entra uma única vez pelo SSH_ASKPASS (o próprio Red Code.exe com --askpass, lendo de uma variável do filho).
use crate::js::*;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use regex::Regex;
use serde_json::{json, Value as V};
use std::collections::HashMap;
use std::io::Write;
use std::process::{Command, Stdio};

pub const VERSAO_CLAUDE: &str = "2.1.296";
pub static RE_ID: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[a-z0-9-]{1,32}$").unwrap());
static RE_HOST: Lazy<fancy_regex::Regex> = Lazy::new(|| fancy_regex::Regex::new(r"^(?!-)[A-Za-z0-9.-]{1,253}$").unwrap());
static RE_USUARIO: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[a-z_][a-z0-9_-]{0,31}$").unwrap());
pub fn pasta_remota_valida(p: &str) -> bool {
    static A: Lazy<Regex> = Lazy::new(|| Regex::new(r"^/[A-Za-z0-9._/-]*$").unwrap());
    static B: Lazy<Regex> = Lazy::new(|| Regex::new(r"(^|/)\.\.(/|$)").unwrap());
    A.is_match(p) && !B.is_match(p) && p.chars().count() <= 300
}

static PASTA: Lazy<Mutex<String>> = Lazy::new(|| Mutex::new(String::new()));
pub fn configura(pasta_dados: &str) {
    *PASTA.lock() = pasta_dados.to_string();
    if std::path::Path::new(&arq_chave()).exists() { protege_chave(); }
}
fn pasta() -> String { PASTA.lock().clone() }
fn protege_chave() {
    let usuario = match (std::env::var("USERDOMAIN"), std::env::var("USERNAME")) { (Ok(d), Ok(u)) => format!("{}\\{}", d, u), (_, Ok(u)) => u, _ => return };
    let _ = crate::processo::sem_janela(Command::new("icacls").args([&arq_chave(), "/inheritance:r", "/grant:r", &format!("{}:F", usuario)])).output();
}
fn pasta_ssh() -> String { join(&pasta(), "ssh") }
fn arq_chave() -> String { join(&pasta_ssh(), "redcode_ed25519") }
fn arq_known_hosts() -> String { join(&pasta_ssh(), "known_hosts") }
pub fn dir_espelho(id: &str) -> String { join(&join(&join(&pasta(), "remotos"), id), "projects") }

pub fn valida(sv: &V) -> Result<V, String> {
    static ESP: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s+").unwrap());
    let porta = if tru(&sv["porta"]) { n(&sv["porta"]) } else { 22.0 };
    let pasta_padrao = { let p = gs(sv, &["pastaPadrao"]).trim().to_string(); if p.is_empty() { "/root".to_string() } else { p } };
    let r = json!({
        "id": gs(sv, &["id"]), "nome": fatia(ESP.replace_all(&gs(sv, &["nome"]), " ").trim(), 40),
        "host": gs(sv, &["host"]).trim(), "usuario": gs(sv, &["usuario"]).trim(), "porta": num(porta), "pastaPadrao": pasta_padrao,
    });
    if !RE_ID.is_match(&s(&r["id"])) { return Err("Id do servidor inválido.".into()); }
    if s(&r["nome"]).is_empty() { return Err("Dê um nome ao servidor.".into()); }
    if !RE_HOST.is_match(&s(&r["host"])).unwrap_or(false) { return Err("Endereço do servidor inválido (só letras, números, ponto e hífen; não começa com hífen).".into()); }
    if !RE_USUARIO.is_match(&s(&r["usuario"])) { return Err("Usuário inválido.".into()); }
    if porta.fract() != 0.0 || porta < 1.0 || porta > 65535.0 { return Err("Porta inválida.".into()); }
    if !pasta_remota_valida(&s(&r["pastaPadrao"])) { return Err("Pasta padrão inválida (caminho absoluto, sem espaços).".into()); }
    Ok(r)
}
pub fn lista(dados: &V) -> Vec<V> { dados["servidores"].as_array().map(|a| a.iter().filter_map(|x| valida(x).ok()).collect()).unwrap_or_default() }

static EXE_SSH: Lazy<Mutex<Option<String>>> = Lazy::new(|| Mutex::new(None));
pub fn ssh_exe() -> Result<String, String> {
    if let Some(e) = EXE_SSH.lock().clone() { return Ok(e); }
    let mut candidatos = vec![join(&join(&join(&std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()), "System32"), "OpenSSH"), "ssh.exe")];
    if let Ok(o) = crate::processo::sem_janela(Command::new("where.exe").arg("ssh")).output() {
        candidatos.extend(String::from_utf8_lossy(&o.stdout).lines().map(|x| x.trim().to_string()).filter(|x| !x.is_empty()));
    }
    let achado = candidatos.into_iter().find(|c| std::path::Path::new(c).is_file());
    match achado {
        Some(e) => { *EXE_SSH.lock() = Some(e.clone()); Ok(e) }
        None => Err("Não achei o ssh.exe. Instale o \"Cliente OpenSSH\" do Windows (Configurações › Aplicativos › Recursos opcionais) ou o Git for Windows.".into()),
    }
}
fn garante_chave() -> Result<String, String> {
    let publica = arq_chave() + ".pub";
    if std::path::Path::new(&arq_chave()).exists() && std::path::Path::new(&publica).exists() { return Ok(std::fs::read_to_string(&publica).unwrap_or_default().trim().to_string()); }
    let _ = std::fs::create_dir_all(pasta_ssh());
    let keygen = join(&crate::perfis::dirname(&ssh_exe()?), "ssh-keygen.exe");
    let exe = if std::path::Path::new(&keygen).exists() { keygen } else { "ssh-keygen".into() };
    let ok = crate::processo::sem_janela(Command::new(exe).args(["-q", "-t", "ed25519", "-N", "", "-C", "red-code", "-f", &arq_chave()])).status().map(|s| s.success()).unwrap_or(false);
    if !ok || !std::path::Path::new(&publica).exists() { return Err("Não deu para criar a chave SSH do Red Code.".into()); }
    protege_chave();
    Ok(std::fs::read_to_string(&publica).unwrap_or_default().trim().to_string())
}
fn arq_config_ssh() -> String {
    let p = join(&pasta_ssh(), "config");
    if !std::path::Path::new(&p).exists() { let _ = std::fs::create_dir_all(pasta_ssh()); let _ = std::fs::write(&p, ""); }
    p
}
pub fn args_ssh(sv: &V, extra: &[&str]) -> Vec<String> {
    let com_aspas = |p: &str| format!("\"{}\"", p.replace('\\', "/"));
    let mut a: Vec<String> = ["-F", &arq_config_ssh(), "-i", &arq_chave(), "-p", &s(&sv["porta"]), "-o", "BatchMode=yes", "-o", "IdentitiesOnly=yes", "-o", "StrictHostKeyChecking=yes",
        "-o", "ForwardAgent=no", "-o", "ForwardX11=no", "-o", "ClearAllForwardings=yes", "-o", "PermitLocalCommand=no",
        "-o", &format!("UserKnownHostsFile={}", com_aspas(&arq_known_hosts())), "-o", "ServerAliveInterval=30", "-o", "ConnectTimeout=15"].iter().map(|x| x.to_string()).collect();
    a.extend(extra.iter().map(|x| x.to_string()));
    a.push("--".into());
    a.push(format!("{}@{}", s(&sv["usuario"]), s(&sv["host"])));
    a
}
pub fn aspas_sh(x: &str) -> String { format!("'{}'", x.replace('\'', "'\\''")) }

// ---------- Preparar ----------
fn host_known(sv: &V) -> String { if n(&sv["porta"]) == 22.0 { s(&sv["host"]) } else { format!("[{}]:{}", s(&sv["host"]), s(&sv["porta"])) } }
fn fingerprint_de(blob_b64: &str) -> String {
    use base64::Engine; use sha2::Digest;
    let blob = base64::engine::general_purpose::STANDARD.decode(blob_b64).unwrap_or_default();
    format!("SHA256:{}", base64::engine::general_purpose::STANDARD.encode(sha2::Sha256::digest(&blob)).trim_end_matches('='))
}
// Chave ed25519 do servidor pelo ssh-keyscan: (tipo, blob em base64)
fn chave_do_servidor(sv: &V) -> Result<(String, String), String> {
    let keyscan = join(&crate::perfis::dirname(&ssh_exe()?), "ssh-keyscan.exe");
    let exe = if std::path::Path::new(&keyscan).exists() { keyscan } else { "ssh-keyscan".into() };
    let o = crate::processo::sem_janela(Command::new(exe).args(["-T", "15", "-t", "ed25519,ecdsa,rsa", "-p", &s(&sv["porta"]), &s(&sv["host"])])).output().map_err(|e| format!("Não deu para conectar: {}", e))?;
    let texto = String::from_utf8_lossy(&o.stdout).to_string();
    let mut chaves: Vec<(String, String)> = texto.lines().filter(|l| !l.starts_with('#')).filter_map(|l| { let p: Vec<&str> = l.split_whitespace().collect(); if p.len() >= 3 { Some((p[1].to_string(), p[2].to_string())) } else { None } }).collect();
    // A mesma preferência do ssh2 (ed25519 primeiro)
    chaves.sort_by_key(|(t, _)| if t == "ssh-ed25519" { 0 } else if t.starts_with("ecdsa") { 1 } else { 2 });
    chaves.into_iter().next().ok_or_else(|| "Não deu para conectar: o servidor não respondeu na porta SSH.".to_string())
}
fn grava_known_host(sv: &V, tipo: &str, blob: &str) {
    let _ = std::fs::create_dir_all(pasta_ssh());
    let nome = host_known(sv);
    let mut linhas: Vec<String> = std::fs::read_to_string(arq_known_hosts()).unwrap_or_default().lines().filter(|l| !l.is_empty() && l.split(' ').next() != Some(nome.as_str())).map(|l| l.to_string()).collect();
    linhas.push(format!("{} {} {}", nome, tipo, blob));
    let _ = std::fs::write(arq_known_hosts(), linhas.join("\n") + "\n");
}
// Roda um comando no servidor; com senha, ela vai pelo SSH_ASKPASS (só para o filho, nunca gravada)
fn roda_remoto(sv: &V, senha: Option<&str>, comando: &str, prazo_ms: u64) -> Result<(i32, String), String> {
    let mut args = args_ssh(sv, &["-T"]);
    if senha.is_some() {
        // Com senha: sem BatchMode e sem chave
        args = args.into_iter().map(|a| if a == "BatchMode=yes" { "BatchMode=no".into() } else if a == "IdentitiesOnly=yes" { "PubkeyAuthentication=no".into() } else { a }).collect();
        args.insert(0, "-o".into()); args.insert(1, "NumberOfPasswordPrompts=1".into());
    }
    args.push(comando.to_string());
    let mut cmd = Command::new(ssh_exe()?);
    cmd.args(&args).current_dir(std::env::temp_dir()).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(sn) = senha {
        cmd.env("SSH_ASKPASS", std::env::current_exe().map(|p| p.to_string_lossy().to_string()).unwrap_or_default())
            .env("SSH_ASKPASS_REQUIRE", "force").env("REDCODE_ASKPASS", "1").env("REDCODE_SENHA_SSH", sn).env("DISPLAY", "redcode");
    }
    let filho = crate::processo::sem_janela(&mut cmd).spawn().map_err(|e| e.to_string())?;
    let saida = crate::processo::espera_com_prazo(filho, prazo_ms).ok_or_else(|| "O servidor demorou demais para responder.".to_string())?;
    let texto = format!("{}{}", String::from_utf8_lossy(&saida.stdout), String::from_utf8_lossy(&saida.stderr)).trim().to_string();
    Ok((saida.status.code().unwrap_or(-1), texto))
}
pub fn preparar(cru: &V, senha: &str, fingerprint_confirmado: &str, avisa: &dyn Fn(&str)) -> Result<V, String> {
    let sv = valida(cru)?;
    let publica = garante_chave()?;
    let (tipo, blob) = chave_do_servidor(&sv)?;
    let fp = fingerprint_de(&blob);
    if fp != fingerprint_confirmado { return Ok(json!({ "confirmar": fp, "tipo": tipo })); }
    grava_known_host(&sv, &tipo, &blob);
    avisa("Instalando a chave do Red Code no servidor");
    let pk = aspas_sh(&publica);
    let (_, chave) = roda_remoto(&sv, Some(senha), &format!("mkdir -p ~/.ssh && chmod 700 ~/.ssh && touch ~/.ssh/authorized_keys && chmod 600 ~/.ssh/authorized_keys && (grep -qF {pk} ~/.ssh/authorized_keys || printf '\\n%s\\n' {pk} >> ~/.ssh/authorized_keys) && echo ok"), 60000)?;
    if !chave.ends_with("ok") {
        if chave.to_lowercase().contains("permission denied") { return Err("Usuário ou senha recusados pelo servidor.".into()); }
        return Err("Não deu para instalar a chave no servidor.".into());
    }
    let versao_cmd = "\"$HOME/.local/bin/claude\" --version 2>/dev/null | head -1";
    let mut versao = roda_remoto(&sv, None, versao_cmd, 60000)?.1;
    if !versao.starts_with(&format!("{} ", VERSAO_CLAUDE)) {
        avisa(&format!("Instalando o Claude Code {} no servidor (pode levar alguns minutos)", VERSAO_CLAUDE));
        let (codigo, inst) = roda_remoto(&sv, None, &format!("command -v curl >/dev/null || {{ echo \"sem curl\"; exit 9; }}; curl -fsSL https://claude.ai/install.sh | DISABLE_AUTOUPDATER=1 bash -s {} 2>&1 | tail -5", aspas_sh(VERSAO_CLAUDE)), 10 * 60 * 1000)?;
        if codigo == 9 { return Err("O servidor não tem curl para instalar o Claude Code.".into()); }
        versao = roda_remoto(&sv, None, versao_cmd, 60000)?.1;
        if !versao.starts_with(&format!("{} ", VERSAO_CLAUDE)) { let c: Vec<char> = inst.chars().collect(); return Err(format!("A instalação do Claude Code não terminou: {}", c[c.len().saturating_sub(300)..].iter().collect::<String>())); }
    }
    let login = roda_remoto(&sv, None, "test -f ~/.claude/.credentials.json && echo sim || echo nao", 60000)?.1 == "sim";
    Ok(json!({ "ok": true, "versao": versao, "login": login, "fingerprint": fp }))
}

// ---------- Rodar com a chave ----------
const VARIAVEIS_REMOTO: &[&str] = &["CLAUDE_CODE_ENTRYPOINT", "CLAUDE_AGENT_SDK_VERSION", "CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING", "CLAUDE_CODE_SDK_READS_SESSION_STATE"];
pub fn comando_claude(cwd: &str, args: &[String], env: &HashMap<String, String>) -> Result<String, String> {
    static OK: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z0-9._-]{0,60}$").unwrap());
    if !pasta_remota_valida(cwd) { return Err("Pasta remota inválida.".into()); }
    let vars: Vec<String> = VARIAVEIS_REMOTO.iter().filter_map(|k| env.get(*k).filter(|v| OK.is_match(v)).map(|v| format!("{}={}", k, aspas_sh(v)))).collect();
    Ok(format!("cd {} && exec env DISABLE_AUTOUPDATER=1 {} \"$HOME/.local/bin/claude\" {}", aspas_sh(cwd), vars.join(" "), args.iter().map(|a| aspas_sh(a)).collect::<Vec<_>>().join(" ")))
}
// Processo do Claude Code no servidor: o local é o ssh
pub fn comando_spawn_claude(cru: &V, cwd: &str, args: &[String], env: &HashMap<String, String>) -> Result<Command, String> {
    let sv = valida(cru)?;
    let mut a = args_ssh(&sv, &["-T"]);
    a.push(comando_claude(cwd, args, env)?);
    let mut c = Command::new(ssh_exe()?);
    c.args(a).current_dir(std::env::temp_dir());
    Ok(c)
}
pub fn args_terminal(cru: &V, pasta_r: &str, login: bool) -> Result<(String, Vec<String>), String> {
    let sv = valida(cru)?;
    if !pasta_remota_valida(pasta_r) { return Err("Pasta remota inválida.".into()); }
    let comando = if login { "exec \"$HOME/.local/bin/claude\" /login".to_string() } else { format!("cd {} 2>/dev/null; exec bash -l", aspas_sh(pasta_r)) };
    let mut a = args_ssh(&sv, &["-t"]);
    a.push(comando);
    Ok((ssh_exe()?, a))
}

// ---------- Espelho dos transcripts ----------
static RE_CAMINHO: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z0-9._-]+(/[A-Za-z0-9._-]+){1,3}$").unwrap());
fn caminho_seguro(rel: &str) -> bool { RE_CAMINHO.is_match(rel) && (rel.ends_with(".jsonl") || rel.ends_with(".meta.json")) && !rel.split('/').any(|p| p == "." || p == "..") }
const POR_ARQUIVO: usize = 8 * 1024 * 1024;
const POR_CICLO: usize = 32 * 1024 * 1024;
static SINCRONIZANDO: Lazy<Mutex<std::collections::HashSet<String>>> = Lazy::new(Default::default);
pub static ESTADO_SERVIDOR: Lazy<Mutex<HashMap<String, V>>> = Lazy::new(Default::default);
fn locais(id: &str) -> Vec<String> {
    let base = dir_espelho(id);
    let mut r = vec![];
    fn anda(dir: &str, rel: &str, nivel: u32, r: &mut Vec<String>) {
        let Ok(itens) = std::fs::read_dir(dir) else { return };
        for it in itens.flatten() {
            let nome = it.file_name().to_string_lossy().to_string();
            let relativo = if rel.is_empty() { nome.clone() } else { format!("{}/{}", rel, nome) };
            let Ok(meta) = it.metadata() else { continue };
            if meta.is_dir() { if nivel < 3 { anda(&join(dir, &nome), &relativo, nivel + 1, r); } }
            else if caminho_seguro(&relativo) { r.push(format!("{} {} {}", meta.len(), (mtime_ms(&meta) / 1000.0).floor() as i64, relativo)); }
        }
    }
    anda(&base, "", 0, &mut r);
    r
}
fn script_espelho(id: &str) -> String {
    let conhecidos = locais(id).join("\n");
    [
        "cd \"$HOME/.claude/projects\" 2>/dev/null || exit 0".to_string(),
        format!("CONHECIDOS='{}'", conhecidos),
        "tot=0".into(),
        "find . -type f \\( -name '*.jsonl' -o -name '*.meta.json' \\) -mtime -7 -printf '%s %T@ %P\\n' | while read -r tam mt cam; do".into(),
        "  case \"$cam\" in *[!A-Za-z0-9._/-]*|*..*) continue;; esac".into(),
        format!("  [ \"$tot\" -ge {} ] && break", POR_CICLO),
        "  mt=${mt%.*}".into(),
        "  linha=$(printf '%s\\n' \"$CONHECIDOS\" | awk -v c=\"$cam\" '$3==c {print $1\" \"$2; exit}')".into(),
        "  off=${linha% *}; mtl=${linha#* }; [ -z \"$linha\" ] && off=0 && mtl=0".into(),
        "  echo \"F $tam $mt $cam\"".into(),
        "  case \"$cam\" in *.meta.json) [ \"$mt\" != \"$mtl\" ] && off=-1;; esac".into(),
        format!("  if [ \"$tam\" -lt \"$off\" ] || [ \"$off\" = \"-1\" ]; then n=$tam; [ \"$n\" -gt {0} ] && n={0}; echo \"D $n 1 $cam\"; head -c \"$n\" \"./$cam\"; printf '\\nE %s\\n' \"$cam\"; tot=$((tot+n));", POR_ARQUIVO),
        format!("  elif [ \"$tam\" -gt \"$off\" ]; then n=$((tam-off)); [ \"$n\" -gt {0} ] && n={0}; echo \"D $n 0 $cam\"; tail -c +$((off+1)) \"./$cam\" | head -c \"$n\"; printf '\\nE %s\\n' \"$cam\"; tot=$((tot+n)); fi", POR_ARQUIVO),
        "done".into(),
    ].join("\n")
}
fn aplica_saida(id: &str, buf: &[u8], completo: bool) {
    static F: Lazy<Regex> = Lazy::new(|| Regex::new(r"^F (\d+) (\d+) (.+)$").unwrap());
    static D: Lazy<Regex> = Lazy::new(|| Regex::new(r"^D (\d+) ([01]) (.+)$").unwrap());
    let base = resolve(".", &dir_espelho(id));
    let dentro = |rel: &str| { let p = resolve(&base, &rel.replace('/', "\\")); if p.starts_with(&(base.clone() + "\\")) { Some(p) } else { None } };
    let mut i = 0usize; let mut ultimo_f: Option<String> = None; let mut quebrou = false;
    let mut mtimes: Vec<(String, i64)> = vec![];
    loop {
        let Some(f) = buf[i..].iter().position(|&b| b == b'\n').map(|x| x + i) else { break };
        let l = String::from_utf8_lossy(&buf[i..f]).to_string(); i = f + 1;
        if let Some(c) = F.captures(&l) {
            if caminho_seguro(&c[3]) { mtimes.retain(|(r, _)| r != &c[3]); mtimes.push((c[3].to_string(), c[2].parse().unwrap_or(0))); ultimo_f = Some(c[3].to_string()); }
            continue;
        }
        let d = D.captures(&l);
        let destino = d.as_ref().filter(|d| caminho_seguro(&d[3])).and_then(|d| dentro(&d[3]));
        let (Some(d), Some(destino)) = (d, destino) else { quebrou = true; break };
        let tam: usize = d[1].parse().unwrap_or(0);
        let fim = format!("\nE {}\n", &d[3]);
        if i + tam + fim.len() > buf.len() || &buf[i + tam..i + tam + fim.len()] != fim.as_bytes() { mtimes.retain(|(r, _)| r != &d[3]); quebrou = true; break; }
        let dados = &buf[i..i + tam];
        i += tam + fim.len();
        let _ = std::fs::create_dir_all(crate::perfis::dirname(&destino));
        if &d[2] == "1" { let _ = std::fs::write(&destino, dados); } else if let Ok(mut a) = std::fs::OpenOptions::new().create(true).append(true).open(&destino) { let _ = a.write_all(dados); }
        if tam == POR_ARQUIVO { mtimes.retain(|(r, _)| r != &d[3]); }
        if ultimo_f.as_deref() == Some(&d[3]) { ultimo_f = None; }
    }
    if quebrou || !completo { if let Some(u) = ultimo_f { mtimes.retain(|(r, _)| *r != u); } }
    for (rel, mt) in mtimes {
        if let Some(p) = dentro(&rel) {
            if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&p) {
                let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(mt.max(0) as u64);
                let _ = f.set_times(std::fs::FileTimes::new().set_modified(t).set_accessed(t));
            }
        }
    }
}
// Um ciclo do espelho (roda numa thread; dois pedidos juntos para o mesmo servidor viram um só)
pub fn sincroniza(cru: &V) -> bool {
    let Ok(sv) = valida(cru) else { return false };
    let id = s(&sv["id"]);
    if !SINCRONIZANDO.lock().insert(id.clone()) { return false; }
    let r = (|| {
        if !std::path::Path::new(&arq_chave()).exists() { return false; }
        let mut a = args_ssh(&sv, &["-T"]); a.push("sh -s".into());
        let exe = match ssh_exe() { Ok(e) => e, Err(e) => { ESTADO_SERVIDOR.lock().insert(id.clone(), json!({ "ok": false, "erro": e, "em": num(agora_ms()) })); return false; } };
        let mut cmd = Command::new(exe);
        cmd.args(&a).current_dir(std::env::temp_dir()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let Ok(mut filho) = crate::processo::sem_janela(&mut cmd).spawn() else { return false };
        if let Some(mut e) = filho.stdin.take() { let _ = e.write_all((script_espelho(&id) + "\n").as_bytes()); }
        let (saida, cortado) = match crate::processo::espera_com_prazo_parcial(filho, 60000) { Some(x) => x, None => return false };
        let codigo = saida.status.code().unwrap_or(-1);
        let mut erro = String::from_utf8_lossy(&saida.stderr).chars().take(2000).collect::<String>();
        if codigo == 0 || cortado { aplica_saida(&id, &saida.stdout, codigo == 0); }
        if cortado && erro.is_empty() { erro = "leitura cortada pelo prazo; continua no próximo ciclo".into(); }
        let ultima = erro.trim().lines().last().unwrap_or("sem conexão").to_string();
        ESTADO_SERVIDOR.lock().insert(id.clone(), json!({ "ok": codigo == 0, "erro": if codigo == 0 { String::new() } else { ultima }, "em": num(agora_ms()) }));
        codigo == 0
    })();
    SINCRONIZANDO.lock().remove(&id);
    r
}
pub fn tem_chave() -> bool { !pasta().is_empty() && std::path::Path::new(&arq_chave()).exists() }
