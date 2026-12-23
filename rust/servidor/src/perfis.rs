// Perfis do Red Code (perfis.js): conta do Claude + identidade do Git. Parte básica usada pelo resto do servidor;
// o CRUD (acao, lista, credenciais) fica em perfis_acoes.rs
use crate::js::*;
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Value as V};

pub static ID: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[a-z0-9-]{1,32}$").unwrap());

pub fn home() -> String { std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into()) }
pub fn appdata() -> String { std::env::var("APPDATA").unwrap_or_else(|_| home()) }
pub fn pasta_perfis() -> String { std::env::var("PAINEL_PERFIS").unwrap_or_else(|_| join(&join(&appdata(), "Red Code"), "perfis")) }
pub fn arq_perfis() -> String { join(&pasta_perfis(), "perfis.json") }
pub fn pasta_claude_padrao() -> String { join(&home(), ".claude") }
pub fn pasta_conta(id: &str) -> String { join(&join(&pasta_perfis(), "claude"), id) }
pub fn pasta_identidade(id: &str) -> String { join(&join(&pasta_perfis(), "git"), id) }
// Pasta do Claude do servidor em execução (o env já vem do perfil ativo)
pub fn pasta_claude() -> String { std::env::var("CLAUDE_CONFIG_DIR").ok().filter(|x| !x.is_empty()).unwrap_or_else(pasta_claude_padrao) }
pub fn perfil_em_uso() -> String { std::env::var("PAINEL_PERFIL").ok().filter(|x| !x.is_empty()).unwrap_or_else(|| "padrao".into()) }

pub fn vazio() -> V { json!({ "ativo": "padrao", "perfis": [], "contasClaude": [], "identidadesGit": [], "padraoClaude": "padrao", "padraoGit": "padrao", "reservas": {} }) }

pub struct ErroPerfil { pub msg: String, pub status: u16 }
pub fn erro(msg: &str, status: u16) -> ErroPerfil { ErroPerfil { msg: msg.into(), status } }

pub fn le() -> Result<V, ErroPerfil> {
    let texto = match std::fs::read_to_string(arq_perfis()) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vazio()),
        Err(_) => return Err(erro("Não deu para ler o perfis.json (erro de leitura). Nada foi alterado; tente de novo ou restaure o perfis.json.bak.", 500)),
    };
    let d: V = parse(texto.trim_start_matches('\u{feff}')).ok_or_else(|| erro("Não deu para ler o perfis.json (JSON inválido). Nada foi alterado; tente de novo ou restaure o perfis.json.bak.", 500))?;
    let lista = |v: &V| V::Array(v.as_array().map(|a| a.iter().filter(|x| tru(x) && ID.is_match(&s(&x["id"])) && s(&x["id"]) != "padrao").cloned().collect()).unwrap_or_default());
    let mut r = json!({
        "ativo": if ID.is_match(&s(&d["ativo"])) { d["ativo"].clone() } else { json!("padrao") },
        "perfis": lista(&d["perfis"]), "contasClaude": lista(&d["contasClaude"]), "identidadesGit": lista(&d["identidadesGit"]),
    });
    let tem = |lista: &V, id: &V| lista.as_array().map(|a| a.iter().any(|c| c["id"] == *id)).unwrap_or(false);
    let pc = if tem(&r["contasClaude"], &d["padraoClaude"]) { d["padraoClaude"].clone() } else { json!("padrao") };
    let pg = if tem(&r["identidadesGit"], &d["padraoGit"]) { d["padraoGit"].clone() } else { json!("padrao") };
    set(&mut r, "padraoClaude", pc);
    set(&mut r, "padraoGit", pg);
    let mut reservas = Obj::new();
    if let Some(o) = d["reservas"].as_object() {
        for (principal, reserva) in o {
            let id_conta = |id: &str| id == "padrao" || tem(&r["contasClaude"], &json!(id));
            let rs = s(reserva);
            if id_conta(principal) && id_conta(&rs) && *principal != rs { reservas.insert(principal.clone(), json!(rs)); }
        }
    }
    set(&mut r, "reservas", V::Object(reservas));
    if s(&r["ativo"]) != "padrao" && !tem(&r["perfis"], &r["ativo"].clone()) { set(&mut r, "ativo", json!("padrao")); }
    Ok(r)
}
pub fn le_ou_vazio() -> V { le().unwrap_or_else(|_| vazio()) }

pub fn grava(d: &V) -> std::io::Result<()> {
    std::fs::create_dir_all(pasta_perfis())?;
    let _ = std::fs::copy(arq_perfis(), arq_perfis() + ".bak");
    let tmp = format!("{}.{}.tmp", arq_perfis(), std::process::id());
    std::fs::write(&tmp, serde_json::to_string_pretty(d).unwrap() + "\n")?;
    std::fs::rename(&tmp, arq_perfis())
}

pub fn perfil_padrao() -> V { json!({ "id": "padrao", "nome": "Padrão", "cor": "#d4372c", "claude": "padrao", "git": "padrao" }) }
pub fn todos_perfis(d: &V) -> Vec<V> {
    let mut p = perfil_padrao();
    set(&mut p, "claude", if tru(&d["padraoClaude"]) { d["padraoClaude"].clone() } else { json!("padrao") });
    set(&mut p, "git", if tru(&d["padraoGit"]) { d["padraoGit"].clone() } else { json!("padrao") });
    let mut v = vec![p];
    v.extend(d["perfis"].as_array().cloned().unwrap_or_default());
    v
}

// projects/ de uma conta (onde ficam as conversas dela)
pub fn raiz_da_conta(id: &str) -> String { join(&if id == "padrao" { pasta_claude_padrao() } else { pasta_conta(id) }, "projects") }
pub fn existe_conta(id: &str) -> bool { id == "padrao" || le_ou_vazio()["contasClaude"].as_array().map(|a| a.iter().any(|c| s(&c["id"]) == id)).unwrap_or(false) }
pub fn existe_identidade(id: &str) -> bool { id == "padrao" || le_ou_vazio()["identidadesGit"].as_array().map(|a| a.iter().any(|c| s(&c["id"]) == id)).unwrap_or(false) }
pub fn conta_do_env(env: Option<&std::collections::HashMap<String, String>>) -> String {
    let dir = env.and_then(|e| e.get("CLAUDE_CONFIG_DIR").cloned()).filter(|x| !x.is_empty())
        .unwrap_or_else(|| if env.is_none() { pasta_claude() } else { pasta_claude_padrao() });
    resolve(".", &dir).to_lowercase()
}
pub fn conta_dir_de(id: &str) -> String { resolve(".", &dirname(&raiz_da_conta(id))).to_lowercase() }
pub fn conta_tem_login(id: &str) -> bool { std::path::Path::new(&join(&dirname(&raiz_da_conta(id)), ".credentials.json")).exists() }
pub fn dirname(p: &str) -> String { std::path::Path::new(p).parent().map(|x| x.to_string_lossy().to_string()).unwrap_or_default() }

// ---------- gitconfig da identidade ----------
fn aspas(v: &str) -> String { format!("\"{}\"", v.replace('\\', "\\\\").replace('"', "\\\"")) }
pub fn arquivo_gitconfig(id: &str) -> String { join(&pasta_identidade(id), "gitconfig") }
pub fn gera_gitconfig(ident: &V) -> std::io::Result<String> {
    let id = s(&ident["id"]);
    let mut linhas = vec!["# Gerado pelo Red Code (perfil). É sobrescrito: edite a identidade em Configurações › Perfis.".to_string()];
    let global_real = join(&home(), ".gitconfig");
    if std::path::Path::new(&global_real).exists() { linhas.push("[include]".into()); linhas.push(format!("\tpath = {}", aspas(&global_real.replace('\\', "/")))); }
    linhas.push("[user]".into()); linhas.push(format!("\tname = {}", aspas(&s(&ident["usuario"])))); linhas.push(format!("\temail = {}", aspas(&s(&ident["email"]))));
    linhas.push("[credential]".into()); linhas.push(format!("\tnamespace = {}", aspas(&format!("redcode-{}", id))));
    if tru(&ident["usuarioGithub"]) { linhas.push("[credential \"https://github.com\"]".into()); linhas.push(format!("\tusername = {}", aspas(&s(&ident["usuarioGithub"])))); }
    std::fs::create_dir_all(join(&pasta_identidade(&id), "gh"))?;
    std::fs::write(arquivo_gitconfig(&id), linhas.join("\n") + "\n")?;
    Ok(arquivo_gitconfig(&id))
}

// env do perfil: aplicado no próprio processo antes de qualquer thread (ver main do app)
pub fn env_do_perfil(id: &str) -> Vec<(String, String)> {
    let d = le_ou_vazio();
    let perfil = todos_perfis(&d).into_iter().find(|p| s(&p["id"]) == id).unwrap_or_else(perfil_padrao);
    let mut env = vec![("PAINEL_PERFIL".to_string(), s(&perfil["id"])), ("DISABLE_AUTOUPDATER".to_string(), "1".to_string())];
    if let Some(conta) = d["contasClaude"].as_array().and_then(|a| a.iter().find(|c| c["id"] == perfil["claude"])) {
        let p = pasta_conta(&s(&conta["id"]));
        let _ = std::fs::create_dir_all(&p);
        env.push(("CLAUDE_CONFIG_DIR".into(), p));
    }
    if let Some(ident) = d["identidadesGit"].as_array().and_then(|a| a.iter().find(|c| c["id"] == perfil["git"])) {
        if let Ok(g) = gera_gitconfig(ident) {
            env.push(("GIT_CONFIG_GLOBAL".into(), g));
            env.push(("GH_CONFIG_DIR".into(), join(&pasta_identidade(&s(&ident["id"])), "gh")));
        }
    }
    env
}

// env completo de uma conversa com conta/identidade próprias (o do servidor quando não tem escolha)
pub fn env_da_conversa(entrada: &V) -> Result<std::collections::HashMap<String, String>, ErroPerfil> {
    let mut env: std::collections::HashMap<String, String> = std::env::vars().collect();
    if !tru(entrada) { return Ok(env); }
    let d = le_ou_vazio();
    if tru(&entrada["claude"]) {
        env.remove("CLAUDE_CONFIG_DIR");
        let c = s(&entrada["claude"]);
        if c != "padrao" {
            if !d["contasClaude"].as_array().map(|a| a.iter().any(|x| s(&x["id"]) == c)).unwrap_or(false) { return Err(erro("A conta do Claude desta conversa não existe mais.", 400)); }
            let _ = std::fs::create_dir_all(pasta_conta(&c));
            env.insert("CLAUDE_CONFIG_DIR".into(), pasta_conta(&c));
        }
    }
    if tru(&entrada["git"]) {
        for k in ["GIT_CONFIG_GLOBAL", "GH_CONFIG_DIR", "GCM_NAMESPACE", "GH_TOKEN", "GITHUB_TOKEN"] { env.remove(k); }
        let gid = s(&entrada["git"]);
        if gid != "padrao" {
            let ident = d["identidadesGit"].as_array().and_then(|a| a.iter().find(|x| s(&x["id"]) == gid)).cloned();
            let Some(ident) = ident else { return Err(erro("A identidade do Git desta conversa não existe mais.", 400)) };
            // gitconfig gerado uma vez por identidade (não regrava a cada comando do git)
            static PRONTOS: Lazy<parking_lot::Mutex<std::collections::HashSet<String>>> = Lazy::new(Default::default);
            let pronto = PRONTOS.lock().contains(&gid) && std::path::Path::new(&arquivo_gitconfig(&gid)).exists();
            if !pronto && gera_gitconfig(&ident).is_ok() { PRONTOS.lock().insert(gid.clone()); }
            env.insert("GIT_CONFIG_GLOBAL".into(), arquivo_gitconfig(&gid));
            env.insert("GH_CONFIG_DIR".into(), join(&pasta_identidade(&gid), "gh"));
        }
    }
    Ok(env)
}
