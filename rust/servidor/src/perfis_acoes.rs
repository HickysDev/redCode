// Perfis: o que mexe (perfis.js acao/lista/credenciais/login por conta) e as rotas /api/perfis do server.js
use crate::http::*;
use crate::js::*;
use crate::perfis::*;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use regex::Regex;
use serde_json::{json, Value as V};
use std::collections::HashMap;
use std::io::Write;

static COR: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^#[0-9a-f]{6}$").unwrap());
static USUARIO_GITHUB: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z0-9-]{1,39}$").unwrap());
static CONTROLE: Lazy<Regex> = Lazy::new(|| Regex::new(r"[\x00-\x1f\x7f]").unwrap());
type R<T> = Result<T, ErroPerfil>;

pub fn ids_do_perfil_em_uso() -> (String, String) {
    let d = le_ou_vazio();
    let em_uso = perfil_em_uso();
    let p = todos_perfis(&d).into_iter().find(|x| s(&x["id"]) == em_uso).unwrap_or_else(perfil_padrao);
    let c = s(&p["claude"]); let g = s(&p["git"]);
    (if c.is_empty() { "padrao".into() } else { c }, if g.is_empty() { "padrao".into() } else { g })
}
fn todas_contas(d: &V) -> Vec<V> { let mut v = vec![json!({ "id": "padrao", "nome": "Conta padrão" })]; v.extend(d["contasClaude"].as_array().cloned().unwrap_or_default()); v }
fn todas_identidades(d: &V) -> Vec<V> { let mut v = vec![json!({ "id": "padrao", "nome": "Git padrão" })]; v.extend(d["identidadesGit"].as_array().cloned().unwrap_or_default()); v }
fn texto(v: &V, max: usize, campo: &str, obrigatorio: bool) -> R<String> {
    let t = s(v).trim().to_string();
    let mai = { let mut c = campo.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() };
    if t.is_empty() && obrigatorio { return Err(erro(&format!("Preencha {}.", campo), 400)); }
    if t.chars().count() > max { return Err(erro(&format!("{} pode ter até {} letras.", mai, max), 400)); }
    if CONTROLE.is_match(&t) { return Err(erro(&format!("{} tem caractere inválido.", mai), 400)); }
    Ok(t)
}
fn id_novo(nome: &str, existentes: &[V]) -> String {
    static SEP: Lazy<Regex> = Lazy::new(|| Regex::new(r"[^a-z0-9]+").unwrap());
    let base = { let b = fatia(SEP.replace_all(&crate::editor::chave_locale(nome), "-").trim_matches('-'), 24); if b.is_empty() { "perfil".to_string() } else { b } };
    let mut id = if base == "padrao" { "padrao-2".to_string() } else { base.clone() };
    let mut k = 2;
    while existentes.iter().any(|x| s(&x["id"]) == id) { id = format!("{}-{}", base, k); k += 1; }
    id
}
fn valida_identidade(c: &V) -> R<V> {
    let email = texto(&c["email"], 120, "o e-mail", true)?;
    if email.chars().any(|x| x.is_whitespace()) || !email.contains('@') { return Err(erro("E-mail inválido.", 400)); }
    let ug = s(&c["usuarioGithub"]).trim().to_string();
    if !ug.is_empty() && !USUARIO_GITHUB.is_match(&ug) { return Err(erro("Usuário do GitHub inválido (letras, números e hífen).", 400)); }
    Ok(json!({ "nome": texto(&c["nome"], 40, "o nome da identidade", true)?, "usuario": texto(&c["usuario"], 80, "o nome do autor dos commits", true)?, "email": email, "usuarioGithub": ug }))
}

// ---------- Git Credential Manager: o único lugar que chama "git credential" ----------
fn roda_git(args: &[&str], env: &HashMap<String, String>, entrada: &str, tempo: u64) -> (bool, String, String) {
    let mut c = std::process::Command::new(crate::git_scm::exe_no_path("git"));
    c.args(args).env_clear().envs(env).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    let Ok(mut f) = crate::processo::sem_janela(&mut c).spawn() else { return (false, String::new(), "git não encontrado".into()) };
    if let Some(mut e) = f.stdin.take() { let _ = e.write_all(entrada.as_bytes()); }
    match crate::processo::espera_com_prazo_parcial(f, tempo) { Some((o, false)) => (o.status.success(), String::from_utf8_lossy(&o.stdout).to_string(), String::from_utf8_lossy(&o.stderr).trim().to_string()), _ => (false, String::new(), "demorou demais".into()) }
}
fn cmdkey() -> String { crate::processo::roda(&join(&join(&std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()), "System32"), "cmdkey.exe"), &["/list"], 10000).map(|o| o.stdout.iter().map(|&b| b as char).collect()).unwrap_or_default() }
fn foto_do_cofre() -> String {
    static ALVO: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)target=(git|gh):").unwrap());
    let linhas: Vec<String> = cmdkey().split('\n').map(|l| l.trim().to_string()).collect();
    let mut out: Vec<String> = linhas.iter().enumerate().filter(|(_, l)| ALVO.is_match(l)).map(|(i, l)| format!("{} | {} | {}", l, linhas.get(i + 2).cloned().unwrap_or_default(), linhas.get(i + 1).cloned().unwrap_or_default())).collect();
    out.sort();
    out.join("\n")
}
static LOGINS_ID: Lazy<Mutex<std::collections::HashSet<String>>> = Lazy::new(Default::default);
static TOKENS_GH: Lazy<Mutex<HashMap<String, (Option<String>, f64)>>> = Lazy::new(Default::default);
pub fn credencial_identidade(id: &str, acao: &str) -> R<V> {
    let d = le()?;
    let ident = d["identidadesGit"].as_array().and_then(|a| a.iter().find(|g| s(&g["id"]) == id)).cloned().ok_or_else(|| erro("Identidade não encontrada.", 400))?;
    let ns = format!("redcode-{}", s(&ident["id"]));
    let mut env: HashMap<String, String> = std::env::vars().collect();
    env.insert("GIT_CONFIG_GLOBAL".into(), gera_gitconfig(&ident).map_err(|e| erro(&e.to_string(), 500))?);
    env.insert("GCM_NAMESPACE".into(), ns.clone()); env.insert("GIT_TERMINAL_PROMPT".into(), "0".into());
    env.remove("GH_TOKEN"); env.remove("GITHUB_TOKEN");
    let (_, conf, _) = roda_git(&["config", "--get", "credential.namespace"], &env, "", 10000);
    if conf.trim() != ns { return Err(erro("Trava de segurança: o namespace da identidade não foi aplicado. Nada foi feito.", 500)); }
    let mut quieto = env.clone(); quieto.insert("GCM_INTERACTIVE".into(), "never".into());
    if acao == "prova" {
        let antes = foto_do_cofre();
        let falsa = "protocol=https\nhost=redcode-teste.invalid\nusername=redcode\npassword=redcode-prova\n\n";
        roda_git(&["credential", "approve"], &quieto, falsa, 20000);
        let apareceu = cmdkey().to_lowercase().contains(&format!("{}:https://redcode-teste.invalid", ns).to_lowercase());
        roda_git(&["credential", "reject"], &quieto, falsa, 20000);
        let depois = foto_do_cofre();
        let ok_ = apareceu && antes == depois;
        if ok_ { let mut d2 = le()?; if let Some(i2) = arr_em(&mut d2, "identidadesGit").iter_mut().find(|g| s(&g["id"]) == id) { set(i2, "namespaceOk", V::Bool(true)); } let _ = grava(&d2); }
        return Ok(json!({ "ok": ok_, "apareceu": apareceu, "cofreIgual": antes == depois }));
    }
    let ug = gs(&ident, &["usuarioGithub"]);
    if ug.is_empty() { return Err(erro("Informe o usuário do GitHub da identidade.", 400)); }
    let pedido = format!("protocol=https\nhost=github.com\nusername={}\n\n", ug);
    match acao {
        "fill" => { let (ok_, saida, _) = roda_git(&["credential", "fill"], &quieto, &pedido, 10000); static PW: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?m)^password=(.+)$").unwrap()); Ok(if ok_ { PW.captures(&saida).map(|m| json!(m[1].trim())).unwrap_or(V::Null) } else { V::Null }) }
        "reject" => { roda_git(&["credential", "reject"], &quieto, &pedido, 20000); Ok(V::Bool(true)) }
        "login" => {
            if !gt(&ident, &["namespaceOk"]) { return Err(erro("Antes do primeiro login, rode a verificação de segurança da identidade.", 400)); }
            if !LOGINS_ID.lock().insert(id.into()) { return Err(erro("Já há um login desta identidade aberto.", 400)); }
            let r = (|| {
                roda_git(&["credential", "reject"], &quieto, &pedido, 20000);
                let (ok_, saida, e) = roda_git(&["credential", "fill"], &env, &pedido, 5 * 60 * 1000);
                static PW: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?m)^password=").unwrap());
                if !ok_ || !PW.is_match(&saida) {
                    static SENHA: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)password").unwrap());
                    let ult = e.split('\n').filter(|l| !SENHA.is_match(l)).last().unwrap_or("").to_string();
                    return Err(erro(&format!("O login não foi concluído{}", if e.is_empty() { ".".into() } else { format!(": {}", ult) }), 400));
                }
                let (salvo, _, _) = roda_git(&["credential", "approve"], &quieto, &format!("{}\n\n", saida.trim()), 20000);
                if !salvo { return Err(erro("O GitHub aceitou, mas não deu para guardar o login.", 400)); }
                TOKENS_GH.lock().remove(id);
                Ok(V::Bool(true))
            })();
            LOGINS_ID.lock().remove(id);
            r
        }
        _ => Err(erro("Ação desconhecida.", 400)),
    }
}
fn token_gh(id: &str) -> Option<String> {
    if let Some((t, em)) = TOKENS_GH.lock().get(id) { if agora_ms() - em < 600000.0 { return t.clone(); } }
    let t = credencial_identidade(id, "fill").ok().filter(|v| v.is_string()).map(|v| s(&v));
    TOKENS_GH.lock().insert(id.into(), (t.clone(), agora_ms()));
    t
}
// Token do gh da identidade do perfil em uso: só para as chamadas do gh que o próprio app faz (avatar, PRs)
pub fn env_gh() -> HashMap<String, String> {
    let d = le_ou_vazio();
    let em_uso = perfil_em_uso();
    let perfil = todos_perfis(&d).into_iter().find(|p| s(&p["id"]) == em_uso).unwrap_or_else(perfil_padrao);
    let Some(ident) = d["identidadesGit"].as_array().and_then(|a| a.iter().find(|g| g["id"] == perfil["git"])).cloned() else { return HashMap::new() };
    if !gt(&ident, &["usuarioGithub"]) { return HashMap::new(); }
    token_gh(&s(&ident["id"])).map(|t| [("GH_TOKEN".to_string(), t)].into_iter().collect()).unwrap_or_default()
}
pub fn env_gh_da_identidade(id: &str) -> HashMap<String, String> {
    if id.is_empty() || id == "padrao" { return HashMap::new(); }
    let d = le_ou_vazio();
    let Some(ident) = d["identidadesGit"].as_array().and_then(|a| a.iter().find(|g| s(&g["id"]) == id)).cloned() else { return HashMap::new() };
    if !gt(&ident, &["usuarioGithub"]) { return HashMap::new(); }
    token_gh(id).map(|t| [("GH_TOKEN".to_string(), t)].into_iter().collect()).unwrap_or_default()
}

// ---------- contas: cópia das configurações, backup ----------
fn sem_segredos(o: &V) -> V {
    static SEG: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)key|token|secret|senha|password|auth").unwrap());
    match o {
        V::Array(a) => V::Array(a.iter().map(sem_segredos).collect()),
        V::Object(m) => {
            let mut r = Obj::new();
            for (k, v) in m {
                if ["apiKeyHelper", "awsAuthRefresh", "awsCredentialExport", "otelHeadersHelper"].contains(&k.as_str()) { continue; }
                if (k == "env" || k == "headers") && v.is_object() { r.insert(k.clone(), V::Object(v.as_object().unwrap().iter().filter(|(n_, _)| !SEG.is_match(n_)).map(|(a, b)| (a.clone(), b.clone())).collect())); continue; }
                r.insert(k.clone(), sem_segredos(v));
            }
            V::Object(r)
        }
        x => x.clone(),
    }
}
fn copia_sem_links(de: &str, para: &str) {
    let Ok(m) = std::fs::symlink_metadata(de) else { return };
    if m.file_type().is_symlink() { return; }
    if m.is_dir() { let _ = std::fs::create_dir_all(para); if let Ok(l) = std::fs::read_dir(de) { for e in l.flatten() { copia_sem_links(&e.path().to_string_lossy(), &join(para, &e.file_name().to_string_lossy())); } } }
    else if !std::path::Path::new(para).exists() { let _ = std::fs::copy(de, para); }
}
fn copia_configuracoes(destino: &str) {
    for item in ["settings.json", "CLAUDE.md", "agents", "commands", "skills", "hooks", "rules", "plugins"] {
        let de = join(&pasta_claude_padrao(), item);
        if !std::path::Path::new(&de).exists() { continue; }
        if item == "settings.json" { if let Some(j) = std::fs::read_to_string(&de).ok().and_then(|t| parse(&t)) { let _ = std::fs::write(join(destino, item), serde_json::to_string_pretty(&sem_segredos(&j)).unwrap()); } continue; }
        copia_sem_links(&de, &join(destino, item));
    }
    if let Some(j) = std::fs::read_to_string(join(&home(), ".claude.json")).ok().and_then(|t| parse(&t)) {
        let alvo = join(destino, ".claude.json");
        if tru(&j["mcpServers"]) && !std::path::Path::new(&alvo).exists() { let _ = std::fs::write(alvo, serde_json::to_string_pretty(&json!({ "mcpServers": sem_segredos(&j["mcpServers"]) })).unwrap()); }
    }
}
fn backup_pasta(pasta: &str, rotulo: &str) -> V {
    if !std::path::Path::new(pasta).exists() { return V::Null; }
    let destino = join(&join(&join(&pasta_perfis(), "backups"), &crate::agentes::carimbo()), rotulo);
    let _ = std::fs::create_dir_all(dirname(&destino));
    if std::fs::rename(pasta, &destino).is_ok() { json!(destino) } else { V::Null }
}

// ---------- Login do Claude por conta (claude auth login com o CLAUDE_CONFIG_DIR dela) ----------
fn env_da_conta(id: &str) -> R<HashMap<String, String>> {
    let mut env: HashMap<String, String> = std::env::vars().collect();
    env.remove("CLAUDE_CONFIG_DIR");
    env.insert("DISABLE_AUTOUPDATER".into(), "1".into());
    if id != "padrao" {
        if !le_ou_vazio()["contasClaude"].as_array().map(|a| a.iter().any(|c| s(&c["id"]) == id)).unwrap_or(false) { return Err(erro("Conta não encontrada.", 400)); }
        let _ = std::fs::create_dir_all(pasta_conta(id));
        env.insert("CLAUDE_CONFIG_DIR".into(), pasta_conta(id));
    }
    Ok(env)
}
static STATUS_CONTAS: Lazy<Mutex<HashMap<String, (f64, V)>>> = Lazy::new(Default::default);
fn status_conta(id: &str, forcar: bool) -> V {
    if !forcar { if let Some((em, v)) = STATUS_CONTAS.lock().get(id) { if agora_ms() - em < 300000.0 { return v.clone(); } } }
    let r = (|| {
        let Ok(env) = env_da_conta(id) else { return json!({ "logada": false }) };
        let tem_cred = std::path::Path::new(&join(&env.get("CLAUDE_CONFIG_DIR").cloned().unwrap_or_else(pasta_claude_padrao), ".credentials.json")).exists();
        let Some(exe) = crate::claude_bin::caminho() else { return json!({ "logada": tem_cred }) };
        let mut c = std::process::Command::new(exe);
        c.args(["auth", "status", "--json"]).env_clear().envs(&env).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
        let saida = crate::processo::sem_janela(&mut c).spawn().ok().and_then(|f| crate::processo::espera_com_prazo_parcial(f, 20000)).map(|(o, _)| o.stdout).unwrap_or_default();
        match serde_json::from_slice::<V>(if saida.is_empty() { b"{}" } else { &saida }) { Ok(j) => json!({ "logada": gt(&j, &["loggedIn"]), "email": gs(&j, &["email"]), "organizacao": gs(&j, &["orgName"]), "metodo": gs(&j, &["authMethod"]) }), Err(_) => json!({ "logada": tem_cred }) }
    })();
    STATUS_CONTAS.lock().insert(id.into(), (agora_ms(), r.clone()));
    r
}
struct LoginConta { filho: std::process::Child, url: std::sync::Arc<Mutex<String>>, saida: std::sync::Arc<Mutex<String>> }
static LOGINS_CLAUDE: Lazy<Mutex<HashMap<String, LoginConta>>> = Lazy::new(Default::default);
fn vivo(l: &mut LoginConta) -> bool { l.filho.try_wait().ok().flatten().is_none() }
fn claude_login_inicia(id: &str) -> R<V> {
    if let Some(mut a) = LOGINS_CLAUDE.lock().remove(id) { if vivo(&mut a) { let _ = a.filho.kill(); } }
    let exe = crate::claude_bin::caminho().ok_or_else(|| erro("Não achei o Claude que vem com o Red Code.", 400))?;
    let mut c = std::process::Command::new(exe);
    c.args(["auth", "login"]).env_clear().envs(env_da_conta(id)?).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    let mut filho = crate::processo::sem_janela(&mut c).spawn().map_err(|e| erro(&e.to_string(), 500))?;
    let url = std::sync::Arc::new(Mutex::new(String::new()));
    let saida = std::sync::Arc::new(Mutex::new(String::new()));
    for r in [filho.stdout.take().map(|x| Box::new(x) as Box<dyn std::io::Read + Send>), filho.stderr.take().map(|x| Box::new(x) as Box<dyn std::io::Read + Send>)].into_iter().flatten() {
        let (u, sd) = (url.clone(), saida.clone());
        std::thread::spawn(move || {
            static OA: Lazy<Regex> = Lazy::new(|| Regex::new(r"https://\S+oauth\S+").unwrap());
            let mut r = r; let mut b = [0u8; 4096];
            while let Ok(k) = r.read(&mut b) { if k == 0 { break; } let mut g = sd.lock(); g.push_str(&String::from_utf8_lossy(&b[..k])); let c: Vec<char> = g.chars().collect(); if c.len() > 4000 { *g = c[c.len() - 4000..].iter().collect(); } if u.lock().is_empty() { if let Some(m) = OA.find(&g) { *u.lock() = m.as_str().into(); } } }
        });
    }
    let pid = filho.id();
    LOGINS_CLAUDE.lock().insert(id.into(), LoginConta { filho, url: url.clone(), saida });
    let idc = id.to_string();
    std::thread::spawn(move || { std::thread::sleep(std::time::Duration::from_secs(600)); if let Some(l) = LOGINS_CLAUDE.lock().get_mut(&idc) { if l.filho.id() == pid && vivo(l) { let _ = l.filho.kill(); } } });
    let t0 = agora_ms();
    loop {
        let (u, v) = { let mut g = LOGINS_CLAUDE.lock(); let l = g.get_mut(id).unwrap(); let u = l.url.lock().clone(); let v = vivo(l); (u, v) };
        if !u.is_empty() || !v || agora_ms() - t0 > 20000.0 { if !v { STATUS_CONTAS.lock().remove(id); } return Ok(json!({ "url": u, "vivo": v })); }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}
fn saida_limpa(t: &str) -> String {
    static URL: Lazy<Regex> = Lazy::new(|| Regex::new(r"https://\S+").unwrap());
    static TOK: Lazy<Regex> = Lazy::new(|| Regex::new(r"[A-Za-z0-9#._~-]{30,}").unwrap());
    let t = TOK.replace_all(&URL.replace_all(t, "[link]"), "[…]").to_string();
    let l: Vec<&str> = t.split('\n').map(|x| x.trim()).filter(|x| !x.is_empty()).collect();
    l[l.len().saturating_sub(4)..].join(" · ")
}
fn claude_login_codigo(id: &str, codigo: &V) -> R<V> {
    static RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z0-9#._~-]{8,800}$").unwrap());
    {
        let mut g = LOGINS_CLAUDE.lock();
        let Some(l) = g.get_mut(id) else { return Err(erro("O login não está mais aberto. Clique em Entrar de novo.", 400)) };
        if !vivo(l) { return Err(erro("O login não está mais aberto. Clique em Entrar de novo.", 400)); }
        let c = s(codigo).trim().to_string();
        if !RE.is_match(&c) { return Err(erro("Esse código não parece o do site do Claude. Copie o código inteiro.", 400)); }
        if let Some(e) = l.filho.stdin.as_mut() { let _ = e.write_all(format!("{}\r\n", c).as_bytes()); }
    }
    let t0 = agora_ms();
    while LOGINS_CLAUDE.lock().get_mut(id).map(vivo).unwrap_or(false) && agora_ms() - t0 < 90000.0 { std::thread::sleep(std::time::Duration::from_millis(300)); }
    let saida = { let mut g = LOGINS_CLAUDE.lock(); match g.get_mut(id) { Some(l) => { if vivo(l) { let _ = l.filho.kill(); } let x = l.saida.lock().clone(); x } None => String::new() } };
    let mut st = status_conta(id, true);
    if !gt(&st, &["logada"]) { let lim = saida_limpa(&saida); set(&mut st, "erro", json!(format!("O login não foi concluído{}", if lim.is_empty() { ".".into() } else { format!(": {}", lim) }))); }
    Ok(st)
}
fn claude_login_estado(id: &str) -> V {
    let mut g = LOGINS_CLAUDE.lock();
    let Some(l) = g.get_mut(id) else { return json!({ "aberto": false }) };
    if vivo(l) { return json!({ "aberto": true, "url": l.url.lock().clone() }); }
    drop(g);
    let mut st = status_conta(id, true); set(&mut st, "aberto", V::Bool(false)); st
}
fn claude_login_cancela(id: &str) { if let Some(mut l) = LOGINS_CLAUDE.lock().remove(id) { if vivo(&mut l) { let _ = l.filho.kill(); } } }
fn login_aberto(id: &str) -> bool { LOGINS_CLAUDE.lock().get_mut(id).map(vivo).unwrap_or(false) }

static GIT_PADRAO: Lazy<Mutex<Option<(f64, V)>>> = Lazy::new(Default::default);
fn git_padrao() -> V {
    if let Some((em, v)) = GIT_PADRAO.lock().as_ref() { if agora_ms() - em < 300000.0 { return v.clone(); } }
    let mut env: HashMap<String, String> = std::env::vars().collect(); env.remove("GIT_CONFIG_GLOBAL");
    let le1 = |k: &str| roda_git(&["config", "--global", "--get", k], &env, "", 10000).1.trim().to_string();
    let v = json!({ "usuario": le1("user.name"), "email": le1("user.email") });
    *GIT_PADRAO.lock() = Some((agora_ms(), v.clone()));
    v
}

// ---------- Ações ----------
pub fn acao(corpo: &V, pendente: Option<&str>) -> R<V> {
    let mut d = le()?;
    let mut em_uso: Vec<String> = vec![perfil_em_uso()];
    if let Some(p) = pendente { em_uso.push(p.into()); }
    let usando = |d: &V, campo: &str, id: &str| todos_perfis(d).iter().any(|p| s(&p[campo]) == id && em_uso.contains(&s(&p["id"])));
    let id_corpo = s(&corpo["id"]);
    match gs(corpo, &["acao"]).as_str() {
        "criar-conta" => {
            let nome = texto(&corpo["nome"], 40, "o nome da conta", true)?;
            let id = id_novo(&nome, &todas_contas(&d));
            let _ = std::fs::create_dir_all(pasta_conta(&id));
            if corpo["copiar"] != V::Bool(false) { copia_configuracoes(&pasta_conta(&id)); }
            arr_em(&mut d, "contasClaude").push(json!({ "id": id, "nome": nome }));
            grava(&d).map_err(|e| erro(&e.to_string(), 500))?;
            Ok(json!({ "id": id }))
        }
        "reserva" => {
            let (principal, reserva) = (id_corpo.clone(), s(&corpo["reserva"]));
            let existe = |id: &str| ID.is_match(id) && todas_contas(&d).iter().any(|c| s(&c["id"]) == id);
            if !existe(&principal) { return Err(erro("Conta não encontrada.", 400)); }
            if !reserva.is_empty() && !existe(&reserva) { return Err(erro("Conta reserva não encontrada.", 400)); }
            if reserva == principal { return Err(erro("A conta reserva precisa ser outra conta.", 400)); }
            let r = obj_em(&mut d, "reservas");
            if reserva.is_empty() { r.shift_remove(&principal); } else { r.insert(principal, json!(reserva)); }
            grava(&d).map_err(|e| erro(&e.to_string(), 500))?;
            Ok(json!({}))
        }
        "editar-conta" => {
            let nome = texto(&corpo["nome"], 40, "o nome da conta", true)?;
            let c = arr_em(&mut d, "contasClaude").iter_mut().find(|x| s(&x["id"]) == id_corpo).ok_or_else(|| erro("Conta não encontrada.", 400))?;
            set(c, "nome", json!(nome));
            grava(&d).map_err(|e| erro(&e.to_string(), 500))?;
            Ok(json!({}))
        }
        "apagar-conta" => {
            if !d["contasClaude"].as_array().map(|a| a.iter().any(|x| s(&x["id"]) == id_corpo)).unwrap_or(false) { return Err(erro("Conta não encontrada.", 400)); }
            let em_exec = std::env::var("CLAUDE_CONFIG_DIR").map(|c| resolve(".", &c).to_lowercase() == resolve(".", &pasta_conta(&id_corpo)).to_lowercase()).unwrap_or(false);
            if em_exec || usando(&d, "claude", &id_corpo) { return Err(erro("Esta conta está em uso pelo perfil atual (ou pelo que vai entrar).", 400)); }
            let _ = std::fs::remove_file(join(&pasta_conta(&id_corpo), ".credentials.json"));
            let bk = backup_pasta(&pasta_conta(&id_corpo), &format!("claude-{}", id_corpo));
            arr_em(&mut d, "contasClaude").retain(|x| s(&x["id"]) != id_corpo);
            for p in arr_em(&mut d, "perfis").iter_mut() { if s(&p["claude"]) == id_corpo { set(p, "claude", json!("padrao")); } }
            grava(&d).map_err(|e| erro(&e.to_string(), 500))?;
            Ok(json!({ "backup": bk }))
        }
        "criar-identidade" => {
            let v = valida_identidade(corpo)?;
            let id = id_novo(&s(&v["nome"]), &todas_identidades(&d));
            let mut ident = json!({ "id": id });
            for (k, x) in v.as_object().unwrap() { set(&mut ident, k, x.clone()); }
            set(&mut ident, "namespaceOk", V::Bool(false));
            arr_em(&mut d, "identidadesGit").push(ident.clone());
            grava(&d).map_err(|e| erro(&e.to_string(), 500))?;
            let _ = gera_gitconfig(&ident);
            Ok(json!({ "id": id }))
        }
        "editar-identidade" => {
            let v = valida_identidade(corpo)?;
            let g = arr_em(&mut d, "identidadesGit").iter_mut().find(|x| s(&x["id"]) == id_corpo).ok_or_else(|| erro("Identidade não encontrada.", 400))?;
            for (k, x) in v.as_object().unwrap() { set(g, k, x.clone()); }
            let gc = g.clone();
            grava(&d).map_err(|e| erro(&e.to_string(), 500))?;
            let _ = gera_gitconfig(&gc);
            TOKENS_GH.lock().remove(&id_corpo);
            Ok(json!({}))
        }
        "apagar-identidade" => {
            let g = d["identidadesGit"].as_array().and_then(|a| a.iter().find(|x| s(&x["id"]) == id_corpo)).cloned().ok_or_else(|| erro("Identidade não encontrada.", 400))?;
            let em_exec = std::env::var("GIT_CONFIG_GLOBAL").map(|c| resolve(".", &c).to_lowercase() == resolve(".", &arquivo_gitconfig(&id_corpo)).to_lowercase()).unwrap_or(false);
            if em_exec || usando(&d, "git", &id_corpo) { return Err(erro("Esta identidade está em uso pelo perfil atual (ou pelo que vai entrar).", 400)); }
            if gt(&g, &["usuarioGithub"]) { credencial_identidade(&id_corpo, "reject")?; }
            let bk = backup_pasta(&pasta_identidade(&id_corpo), &format!("git-{}", id_corpo));
            let mut d2 = le()?;
            arr_em(&mut d2, "identidadesGit").retain(|x| s(&x["id"]) != id_corpo);
            for p in arr_em(&mut d2, "perfis").iter_mut() { if s(&p["git"]) == id_corpo { set(p, "git", json!("padrao")); } }
            grava(&d2).map_err(|e| erro(&e.to_string(), 500))?;
            TOKENS_GH.lock().remove(&id_corpo);
            Ok(json!({ "backup": bk }))
        }
        "prova-identidade" => credencial_identidade(&id_corpo, "prova"),
        "login-identidade" => {
            let ok_ns = d["identidadesGit"].as_array().and_then(|a| a.iter().find(|g| s(&g["id"]) == id_corpo)).map(|g| gt(g, &["namespaceOk"])).unwrap_or(false);
            if !ok_ns { let p = credencial_identidade(&id_corpo, "prova")?; if !gt(&p, &["ok"]) { return Err(erro("A verificação de segurança falhou: o login no GitHub fica bloqueado para não arriscar o login de sempre.", 400)); } }
            Ok(json!({ "ok": credencial_identidade(&id_corpo, "login")? }))
        }
        "claude-login" => { if id_corpo == "padrao" && corpo["confirmado"] != V::Bool(true) { return Err(erro("Entrar na conta padrão troca o login do Claude de sempre: confirme antes.", 400)); } claude_login_inicia(&id_corpo) }
        "claude-login-codigo" => claude_login_codigo(&id_corpo, &corpo["codigo"]),
        "claude-login-estado" => Ok(claude_login_estado(&id_corpo)),
        "claude-login-cancelar" => { claude_login_cancela(&id_corpo); Ok(json!({})) }
        a @ ("criar-perfil" | "editar-perfil") => {
            let nome = texto(&corpo["nome"], 40, "o nome do perfil", true)?;
            let cor = if COR.is_match(&s(&corpo["cor"])) { s(&corpo["cor"]).to_lowercase() } else { "#7aa2f7".into() };
            let claude = if todas_contas(&d).iter().any(|c| c["id"] == corpo["claude"]) { corpo["claude"].clone() } else { json!("padrao") };
            let git = if todas_identidades(&d).iter().any(|c| c["id"] == corpo["git"]) { corpo["git"].clone() } else { json!("padrao") };
            if a == "criar-perfil" {
                let id = id_novo(&nome, &todos_perfis(&d));
                arr_em(&mut d, "perfis").push(json!({ "id": id, "nome": nome, "cor": cor, "claude": claude, "git": git }));
                grava(&d).map_err(|e| erro(&e.to_string(), 500))?;
                return Ok(json!({ "id": id }));
            }
            if id_corpo == "padrao" { set(&mut d, "padraoClaude", claude); set(&mut d, "padraoGit", git); grava(&d).map_err(|e| erro(&e.to_string(), 500))?; return Ok(json!({})); }
            let p = arr_em(&mut d, "perfis").iter_mut().find(|x| s(&x["id"]) == id_corpo).ok_or_else(|| erro("Perfil não encontrado.", 400))?;
            set(p, "nome", json!(nome)); set(p, "cor", json!(cor)); set(p, "claude", claude); set(p, "git", git);
            grava(&d).map_err(|e| erro(&e.to_string(), 500))?;
            Ok(json!({}))
        }
        "apagar-perfil" => {
            if em_uso.contains(&id_corpo) { return Err(erro("Não dá para apagar o perfil em uso (ou o que vai entrar).", 400)); }
            arr_em(&mut d, "perfis").retain(|x| s(&x["id"]) != id_corpo);
            grava(&d).map_err(|e| erro(&e.to_string(), 500))?;
            Ok(json!({}))
        }
        _ => Err(erro("Ação desconhecida.", 400)),
    }
}
pub fn grava_ativo(id: &str) -> bool {
    let Ok(mut d) = le() else { return false };
    if !todos_perfis(&d).iter().any(|p| s(&p["id"]) == id) { return false; }
    set(&mut d, "ativo", json!(id));
    grava(&d).is_ok()
}
pub fn perfil_info(id: Option<&str>) -> V {
    let d = le_ou_vazio();
    let alvo = id.map(|x| x.to_string()).unwrap_or_else(perfil_em_uso);
    let p = todos_perfis(&d).into_iter().find(|x| s(&x["id"]) == alvo).unwrap_or_else(perfil_padrao);
    json!({ "id": p["id"], "nome": p["nome"], "cor": p["cor"] })
}
fn env_visivel(id: &str, d: &V) -> V {
    let perfil = todos_perfis(d).into_iter().find(|p| s(&p["id"]) == id).unwrap_or_else(perfil_padrao);
    let mut env = json!({ "PAINEL_PERFIL": perfil["id"] });
    if d["contasClaude"].as_array().map(|a| a.iter().any(|c| c["id"] == perfil["claude"])).unwrap_or(false) { set(&mut env, "CLAUDE_CONFIG_DIR", json!(pasta_conta(&s(&perfil["claude"])))); }
    if d["identidadesGit"].as_array().map(|a| a.iter().any(|c| c["id"] == perfil["git"])).unwrap_or(false) { set(&mut env, "GIT_CONFIG_GLOBAL", json!(arquivo_gitconfig(&s(&perfil["git"])))); set(&mut env, "GH_CONFIG_DIR", json!(join(&pasta_identidade(&s(&perfil["git"])), "gh"))); }
    env
}
pub fn existe_perfil(id: &str) -> bool { todos_perfis(&le_ou_vazio()).iter().any(|p| s(&p["id"]) == id) }
pub fn pasta_da_conta(id: &str) -> Option<String> {
    if id == "padrao" { return Some(pasta_claude_padrao()); }
    if le_ou_vazio()["contasClaude"].as_array().map(|a| a.iter().any(|c| s(&c["id"]) == id)).unwrap_or(false) { Some(pasta_conta(id)) } else { None }
}
fn lista() -> R<V> {
    let d = le()?;
    let contas: Vec<V> = std::thread::scope(|sc| {
        let h: Vec<_> = todas_contas(&d).into_iter().map(|c| sc.spawn(move || { let id = s(&c["id"]); let mut x = c.clone(); for (k, v) in status_conta(&id, false).as_object().unwrap() { set(&mut x, k, v.clone()); } set(&mut x, "loginAberto", V::Bool(login_aberto(&id))); x })).collect();
        h.into_iter().map(|j| j.join().unwrap()).collect()
    });
    let identidades: Vec<V> = todas_identidades(&d).into_iter().map(|g| {
        let id = s(&g["id"]);
        if id == "padrao" { let mut x = g.clone(); for (k, v) in git_padrao().as_object().unwrap() { set(&mut x, k, v.clone()); } set(&mut x, "logada", V::Bool(true)); return x; }
        let logada = gt(&g, &["usuarioGithub"]) && gt(&g, &["namespaceOk"]) && token_gh(&id).is_some();
        json!({ "id": id, "nome": g["nome"], "usuario": g["usuario"], "email": g["email"], "usuarioGithub": gs(&g, &["usuarioGithub"]), "namespaceOk": gt(&g, &["namespaceOk"]), "logada": logada })
    }).collect();
    Ok(json!({ "ativo": perfil_em_uso(), "perfis": todos_perfis(&d), "contas": contas, "identidades": identidades, "reservas": d["reservas"], "pasta": pasta_perfis() }))
}

// ---------- Rotas /api/perfis ----------
pub fn rota_lista() -> Resposta {
    let vivas = crate::chat::estado().iter().filter(|c| gt(c, &["vivo"]) || ["rodando", "parando"].contains(&gs(c, &["status"]).as_str())).count();
    match lista() {
        Ok(mut r) => {
            let d = le_ou_vazio();
            let env: Obj = r["perfis"].as_array().unwrap().iter().map(|p| (s(&p["id"]), env_visivel(&s(&p["id"]), &d))).collect();
            set(&mut r, "home", json!(home())); set(&mut r, "env", V::Object(env));
            set(&mut r, "pendente", crate::reinicio::perfil_pendente().map(V::String).unwrap_or(V::Null));
            set(&mut r, "segurando", json!({ "conversas": vivas, "terminais": crate::terminal::quantos() }));
            set(&mut r, "comLancador", V::Bool(true));
            ok(r)
        }
        Err(e) => Resposta::erro(e.status, &e.msg),
    }
}
pub fn rota_acao(corpo: &V) -> Resposta {
    let r: Result<V, ErroPerfil> = (|| {
        let a = gs(corpo, &["acao"]);
        if a == "ativar" {
            let id = s(&corpo["id"]);
            if !ID.is_match(&id) { return Err(erro("Perfil inválido.", 400)); }
            if !existe_perfil(&id) { return Err(erro("Perfil não encontrado.", 400)); }
            if id == perfil_em_uso() { crate::reinicio::cancela_troca_perfil(); return Ok(json!({ "ok": true, "pendente": null })); }
            crate::reinicio::troca_perfil(&id);
            return Ok(json!({ "ok": true, "pendente": id }));
        }
        if a == "cancelar" { crate::reinicio::cancela_troca_perfil(); return Ok(json!({ "ok": true })); }
        if a == "apagar-conta" || a == "apagar-identidade" {
            let parte = if a == "apagar-conta" { "claude" } else { "git" };
            let mut dados = crate::nucleo::le_dados();
            let mut usando = vec![]; let mut mudou = false;
            let pc = obj_em(&mut dados, "porConversa");
            let chaves: Vec<String> = pc.keys().cloned().collect();
            for k in chaves {
                let e = pc[&k].clone();
                if s(&e[parte]) != s(&corpo["id"]) || !tru(&e) { continue; }
                if crate::nucleo::arquivo_da_sessao(&s(&e["projeto"]), &s(&e["sessao"])).is_none() { pc.shift_remove(&k); mudou = true; continue; }
                usando.push(k);
            }
            if !usando.is_empty() && corpo["liberar"] == V::Bool(true) {
                for k in &usando { let mut e = pc[k].clone(); e.as_object_mut().unwrap().shift_remove(parte); if gt(&e, &["claude"]) || gt(&e, &["git"]) { pc.insert(k.clone(), e); } else { pc.shift_remove(k); } }
                mudou = true; usando.clear();
            }
            if mudou { crate::nucleo::grava_dados(&dados); }
            if !usando.is_empty() { return Err(ErroPerfil { msg: format!("409|{}|{}", usando.len(), parte), status: 409 }); }
        }
        let r = acao(corpo, crate::reinicio::perfil_pendente().as_deref())?;
        let mut o = json!({ "ok": true });
        for (k, v) in r.as_object().cloned().unwrap_or_default() { set(&mut o, &k, v); }
        Ok(o)
    })();
    match r {
        Ok(v) => ok(v),
        Err(e) if e.status == 409 && e.msg.starts_with("409|") => {
            let p: Vec<&str> = e.msg.split('|').collect();
            let n_: usize = p[1].parse().unwrap_or(0);
            Resposta::json(409, &json!({ "erro": format!("{} isto.", if n_ == 1 { "1 conversa usa".to_string() } else { format!("{} conversas usam", n_) }), "usos": n_, "parte": p[2] }))
        }
        Err(e) => Resposta::erro(e.status, &e.msg),
    }
}
