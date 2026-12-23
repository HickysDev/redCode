// Controle do código-fonte (git-scm.js): estado, diff, grafo, branches, stash e ações, como a extensão Git do VS Code.
// Sempre com argumentos em lista (sem shell) e "--" antes de caminhos.
use crate::js::*;
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use regex::Regex;
use serde_json::{json, Value as V};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::Write;

pub struct Erro { pub status: u16, pub msg: String }
pub fn erro(status: u16, msg: &str) -> Erro { Erro { status, msg: msg.into() } }

// Git do painel na identidade da conversa: a rota roda dentro de com_contexto (o AsyncLocalStorage do JS)
pub struct Contexto { pub env: HashMap<String, String>, pub identidade: Option<String> }
thread_local! { static CONTEXTO: RefCell<Option<Contexto>> = const { RefCell::new(None) }; }
pub fn com_contexto<T>(ctx: Option<Contexto>, f: impl FnOnce() -> T) -> T {
    CONTEXTO.with(|c| *c.borrow_mut() = ctx);
    let r = f();
    CONTEXTO.with(|c| *c.borrow_mut() = None);
    r
}
fn env_base() -> HashMap<String, String> { CONTEXTO.with(|c| c.borrow().as_ref().map(|x| x.env.clone())).unwrap_or_else(|| std::env::vars().collect()) }
fn identidade() -> Option<String> { CONTEXTO.with(|c| c.borrow().as_ref().and_then(|x| x.identidade.clone())) }

pub fn exe_no_path(nome: &str) -> String {
    for p in std::env::var("PATH").unwrap_or_default().split(';') {
        if p.is_empty() || !std::path::Path::new(p).is_absolute() { continue; }
        let e = join(p, &format!("{}.exe", nome));
        if std::path::Path::new(&e).exists() { return e; }
    }
    nome.into()
}
static GIT_EXE: Lazy<String> = Lazy::new(|| exe_no_path("git"));
fn powershell() -> String { join(&std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()), r"System32\WindowsPowerShell\v1.0\powershell.exe") }

struct Opcoes { tempo: u64, entrada: Option<String>, literal: bool }
impl Default for Opcoes { fn default() -> Self { Opcoes { tempo: 30000, entrada: None, literal: true } } }
thread_local! { static ULTIMA_SAIDA: RefCell<String> = const { RefCell::new(String::new()) }; }
fn git_com(args: &[&str], cwd: &str, o: Opcoes) -> Result<Vec<u8>, Erro> {
    let mut env = env_base();
    env.insert("GIT_LITERAL_PATHSPECS".into(), if o.literal { "1" } else { "0" }.into());
    env.insert("GIT_OPTIONAL_LOCKS".into(), "0".into());
    env.insert("GIT_TERMINAL_PROMPT".into(), "0".into());
    let mut c = std::process::Command::new(&*GIT_EXE);
    c.args(args).current_dir(cwd).env_clear().envs(&env).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    let mut filho = crate::processo::sem_janela(&mut c).spawn().map_err(|e| erro(400, &e.to_string()))?;
    if let Some(mut e) = filho.stdin.take() { if let Some(t) = &o.entrada { let _ = e.write_all(t.as_bytes()); } }
    let (saida, cortado) = crate::processo::espera_com_prazo_parcial(filho, o.tempo).ok_or_else(|| erro(400, "git falhou"))?;
    let junto = format!("{}\n{}", String::from_utf8_lossy(&saida.stdout), String::from_utf8_lossy(&saida.stderr)).trim().to_string();
    if cortado || !saida.status.success() {
        let l: Vec<&str> = junto.split('\n').collect();
        let fim = l[l.len().saturating_sub(25)..].join("\n");
        return Err(erro(400, &format!("{}{}", if cortado { "O git demorou demais e foi interrompido.\n" } else { "" }, if fim.is_empty() { "git falhou".into() } else { fim })));
    }
    ULTIMA_SAIDA.with(|u| *u.borrow_mut() = junto);
    Ok(saida.stdout)
}
fn git(args: &[&str], cwd: &str) -> Result<String, Erro> { git_com(args, cwd, Opcoes::default()).map(|b| String::from_utf8_lossy(&b).to_string()) }
// UTF-8 válido fica UTF-8; senão é Latin-1 (arquivos do ERP)
fn texto(b: &[u8]) -> String { match std::str::from_utf8(b) { Ok(t) => t.to_string(), Err(_) => b.iter().map(|&x| x as char).collect() } }

pub fn raiz_do(cwd: &str) -> Option<String> { git(&["rev-parse", "--show-toplevel"], cwd).ok().map(|s| resolve(".", s.trim())) }
fn caminho_seguro(raiz: &str, p: &str) -> Result<String, Erro> {
    if p.is_empty() || p.starts_with('-') { return Err(erro(400, "Caminho inválido.")); }
    let abs = resolve(raiz, p);
    let rel = crate::editor::relativo(raiz, &abs);
    if rel.is_empty() || rel.starts_with("..") || std::path::Path::new(&rel).is_absolute() { return Err(erro(403, "Fora do repositório.")); }
    Ok(rel.replace('\\', "/"))
}
fn branch_valida(raiz: &str, nome: &str) -> Result<String, Erro> {
    if nome.is_empty() || nome.starts_with('-') { return Err(erro(400, "Nome de branch inválido.")); }
    git(&["check-ref-format", "--branch", nome], raiz).map_err(|_| erro(400, "Nome de branch inválido."))?;
    Ok(nome.into())
}
fn sem_repo() -> Erro { erro(400, "Não é um repositório git.") }

// ---------- Estado ----------
pub fn estado(cwd: &str) -> Result<V, Erro> {
    let Some(raiz) = raiz_do(cwd) else { return Ok(json!({ "repo": null })) };
    let branch_bruto = git(&["rev-parse", "--abbrev-ref", "HEAD"], &raiz).unwrap_or_else(|_| "HEAD".into());
    let status = git_com(&["status", "--porcelain=v2", "-z", "--branch", "--untracked-files=all"], &raiz, Opcoes::default())?;
    let wt = git(&["worktree", "list", "--porcelain"], &raiz).unwrap_or_default();
    let stash = git(&["stash", "list", "--format=%gd%x1f%s%x1f%cr%x1f%H"], &raiz).unwrap_or_default();
    let git_dir = git(&["rev-parse", "--git-dir"], &raiz).ok().map(|s| resolve(&raiz, s.trim()));
    let mut branch = branch_bruto.trim().to_string();
    let (mut upstream, mut ahead, mut behind, mut hash) = (V::Null, 0i64, 0i64, V::Null);
    let (mut staged, mut unstaged, mut untracked, mut conflitos) = (vec![], vec![], vec![], vec![]);
    let t = texto(&status);
    let partes: Vec<&str> = t.split('\0').collect();
    static AB: Lazy<Regex> = Lazy::new(|| Regex::new(r"\+(\d+) -(\d+)").unwrap());
    let mut i = 0;
    while i < partes.len() {
        let l = partes[i];
        if l.is_empty() { i += 1; continue; }
        if let Some(x) = l.strip_prefix("# branch.oid ") { hash = json!(x); }
        else if let Some(x) = l.strip_prefix("# branch.head ") { branch = x.into(); }
        else if let Some(x) = l.strip_prefix("# branch.upstream ") { upstream = json!(x); }
        else if l.starts_with("# branch.ab ") { if let Some(m) = AB.captures(l) { ahead = m[1].parse().unwrap_or(0); behind = m[2].parse().unwrap_or(0); } }
        else if l.starts_with('1') || l.starts_with('2') {
            let campos: Vec<&str> = l.split(' ').collect();
            let xy: Vec<char> = campos[1].chars().collect();
            let caminho = campos[if l.starts_with('1') { 8 } else { 9 }..].join(" ");
            let mut origem = V::Null;
            if l.starts_with('2') { i += 1; origem = partes.get(i).map(|x| json!(x)).unwrap_or(V::Null); }
            if xy[0] != '.' { staged.push(json!({ "caminho": caminho, "letra": xy[0].to_string(), "origem": origem })); }
            if xy[1] != '.' { unstaged.push(json!({ "caminho": caminho, "letra": xy[1].to_string() })); }
        } else if l.starts_with('u') { conflitos.push(json!({ "caminho": l.split(' ').skip(10).collect::<Vec<_>>().join(" "), "letra": "U" })); }
        else if l.starts_with('?') { untracked.push(json!({ "caminho": &l[2..], "letra": "U" })); }
        i += 1;
    }
    static WT: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?m)^worktree (.+)$").unwrap());
    static BR: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?m)^branch refs/heads/(.+)$").unwrap());
    static DET: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?m)^detached$").unwrap());
    static SEP: Lazy<Regex> = Lazy::new(|| Regex::new(r"\r?\n\r?\n").unwrap());
    let mut worktrees: Vec<V> = vec![];
    for bloco in SEP.split(&wt) {
        let Some(c) = WT.captures(bloco).map(|m| m[1].trim_end_matches('\r').to_string()) else { continue };
        let caminho = resolve(".", &c.replace('/', "\\"));
        let b = BR.captures(bloco).map(|m| m[1].trim_end_matches('\r').to_string()).unwrap_or_else(|| if DET.is_match(bloco) { "(destacado)".into() } else { String::new() });
        let principal = worktrees.is_empty();
        worktrees.push(json!({ "caminho": caminho, "branch": b, "atual": caminho.to_lowercase() == raiz.to_lowercase(), "principal": principal }));
    }
    let stashes: Vec<V> = stash.split('\n').map(|l| l.trim_end_matches('\r')).filter(|l| !l.is_empty()).enumerate().map(|(i, l)| { let p: Vec<&str> = l.split('\x1f').collect(); json!({ "indice": i, "ref": p.first(), "mensagem": p.get(1), "quando": p.get(2), "hash": p.get(3) }) }).collect();
    let em = git_dir.map(|g| { let e = |x: &str| std::path::Path::new(&join(&g, x)).exists(); if e("MERGE_HEAD") { json!("merge") } else if e("rebase-merge") || e("rebase-apply") { json!("rebase") } else if e("CHERRY_PICK_HEAD") { json!("cherry-pick") } else { V::Null } }).unwrap_or(V::Null);
    Ok(json!({ "repo": raiz, "nome": basename(&raiz), "branch": branch, "hash": if hash.is_null() { V::Null } else { json!(fatia(&s(&hash), 8)) }, "upstream": upstream, "ahead": ahead, "behind": behind,
        "staged": staged, "unstaged": unstaged, "untracked": untracked, "conflitos": conflitos, "worktrees": worktrees, "stashes": stashes, "emAndamento": em }))
}

const CONTEXTO_INTEIRO: &str = "-U1000000";
pub fn diff(cwd: &str, arquivo: &str, staged: bool, inteiro: bool) -> Result<V, Erro> {
    let raiz = raiz_do(cwd).ok_or_else(sem_repo)?;
    let rel = caminho_seguro(&raiz, arquivo)?;
    let mut a = vec!["diff", "--no-color"];
    if inteiro { a.push(CONTEXTO_INTEIRO); }
    if staged { a.push("--cached"); }
    a.push("--"); a.push(&rel);
    let saida = git_com(&a, &raiz, Opcoes::default())?;
    if saida.is_empty() && !staged {
        let abs = join(&raiz, &rel);
        if let Ok(m) = std::fs::metadata(&abs) { if m.is_file() && m.len() <= 2 * 1024 * 1024 {
            let t = texto(&std::fs::read(&abs).unwrap_or_default());
            let linhas: Vec<&str> = t.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
            return Ok(json!(format!("--- /dev/null\n+++ b/{}\n@@ -0,0 +1,{} @@\n{}", rel, linhas.len(), linhas.iter().map(|l| format!("+{}", l)).collect::<Vec<_>>().join("\n"))));
        } }
    }
    Ok(json!(texto(&saida)))
}
pub fn versoes(cwd: &str, arquivo: &str, modo: &str, hash: &str) -> Result<V, Erro> {
    static HASH: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^[0-9a-f]{7,40}$").unwrap());
    let raiz = raiz_do(cwd).ok_or_else(sem_repo)?;
    let rel = caminho_seguro(&raiz, arquivo)?;
    let dec = |b: &[u8]| if crate::editor::utf8_valido(b) { String::from_utf8_lossy(b).to_string() } else { crate::editor::decodifica_1252(b) };
    let do_git = |r: &str| -> Option<String> { let b = git_com(&["show", &format!("{}:{}", r, rel)], &raiz, Opcoes::default()).ok()?; if b.len() > 3 * 1024 * 1024 { None } else { Some(dec(&b)) } };
    let (antes, depois) = if modo == "commit" {
        if !HASH.is_match(hash) { return Err(erro(400, "Hash inválido.")); }
        (do_git(&format!("{}^", hash)), do_git(hash))
    } else if modo == "staged" { (do_git("HEAD"), do_git("")) } else {
        let antes = do_git("").or_else(|| do_git("HEAD"));
        let abs = join(&raiz, &rel);
        let depois = std::fs::metadata(&abs).ok().filter(|m| m.is_file() && m.len() <= 3 * 1024 * 1024).and_then(|_| std::fs::read(&abs).ok()).map(|b| dec(&b));
        (antes, depois)
    };
    if antes.is_none() && depois.is_none() { return Err(erro(404, "Não deu para ler este arquivo (binário, grande ou inexistente).")); }
    Ok(json!({ "rel": rel, "antes": antes.clone().unwrap_or_default(), "depois": depois.clone().unwrap_or_default(), "antesExiste": antes.is_some(), "depoisExiste": depois.is_some() }))
}
pub fn log(cwd: &str, n_: Option<String>) -> Result<V, Erro> {
    let raiz = raiz_do(cwd).ok_or_else(sem_repo)?;
    let qtd = (n_.and_then(|x| x.parse::<f64>().ok()).filter(|x| *x != 0.0).unwrap_or(150.0) as i64).clamp(20, 300);
    let saida = git_com(&["log", "--branches", "--remotes", "--tags", "HEAD", "--date-order", &format!("-n{}", qtd), "--format=%x1f%H%x1f%h%x1f%an%x1f%ae%x1f%ar%x1f%D%x1f%P%x1f%s"], &raiz, Opcoes::default())?;
    Ok(V::Array(texto(&saida).split('\n').map(|l| l.trim_end_matches('\r')).filter(|l| !l.is_empty()).map(|l| {
        let Some(i) = l.find('\x1f') else { return json!({ "grafo": l }) };
        let p: Vec<&str> = l[i + 1..].split('\x1f').collect();
        let g = |k: usize| p.get(k).copied().unwrap_or("");
        json!({ "hash": g(0), "curto": g(1), "autor": g(2), "email": g(3), "quando": g(4), "refs": g(5).split(", ").filter(|x| !x.is_empty()).collect::<Vec<_>>(), "pais": g(6).split(' ').filter(|x| !x.is_empty()).collect::<Vec<_>>(), "assunto": g(7) })
    }).collect()))
}

// Foto do autor pelo gh (o repositório pode ser privado), com cache em %APPDATA%\Red Code\avatars
static AVATARES: Lazy<Mutex<()>> = Lazy::new(Default::default);
pub fn avatar(cwd: &str, email: &str, hash: &str) -> V {
    use sha1::Digest;
    static EMAIL: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[^\s@]+@[^\s@]+$").unwrap());
    static HASH: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^[0-9a-f]{7,40}$").unwrap());
    let email = email.trim().to_lowercase();
    if !EMAIL.is_match(&email) || !HASH.is_match(hash) { return V::Null; }
    let Some(raiz) = raiz_do(cwd) else { return V::Null };
    let pasta = join(&join(&crate::perfis::appdata(), "Red Code"), "avatars");
    let chave = hex::encode(sha1::Sha1::digest(email.as_bytes()));
    let perfil = identidade().map(|i| format!("id-{}", i)).unwrap_or_else(crate::perfis::perfil_em_uso);
    let arq_sem = if perfil == "padrao" { None } else { Some(join(&pasta, &format!("{}.{}.json", chave, perfil))) };
    let arq = join(&pasta, &format!("{}.json", chave));
    let _t = AVATARES.lock();
    for a in [Some(arq.clone()), arq_sem.clone()].into_iter().flatten() {
        if let Some(c) = std::fs::read_to_string(&a).ok().and_then(|t| parse(&t)) {
            if gt(&c, &["dataUrl"]) { return c["dataUrl"].clone(); }
            if (a == arq) == arq_sem.is_none() && agora_ms() - n(&c["em"]) < if gt(&c, &["semGh"]) { 3600e3 } else { 86400e3 } { return V::Null; }
        }
    }
    let mut env = env_base();
    env.extend(match identidade() { Some(i) => crate::perfis_acoes::env_gh_da_identidade(&i), None => crate::perfis_acoes::env_gh() });
    let mut c = std::process::Command::new(exe_no_path("gh"));
    c.args(["api", &format!("repos/{{owner}}/{{repo}}/commits/{}", hash), "--jq", ".author.avatar_url"]).current_dir(&raiz).env_clear().envs(&env).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    let r = crate::processo::sem_janela(&mut c).spawn().ok().and_then(|f| crate::processo::espera_com_prazo_parcial(f, 15000));
    let (ok_, saida, err) = match &r { Some((o, false)) => (o.status.success(), String::from_utf8_lossy(&o.stdout).trim().to_string(), String::from_utf8_lossy(&o.stderr).to_string()), _ => (false, String::new(), String::new()) };
    static AUTH: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)auth|login").unwrap());
    let sem_gh = r.is_none() || (!ok_ && AUTH.is_match(&err));
    let mut data_url = V::Null;
    if ok_ && saida.starts_with("https://avatars.githubusercontent.com/") {
        let url = format!("{}{}s=64", saida, if saida.contains('?') { "&" } else { "?" });
        if let Ok(resp) = ureq::get(&url).timeout(std::time::Duration::from_secs(10)).call() {
            let tipo = resp.content_type().to_string();
            let mut b = vec![];
            use std::io::Read;
            let _ = resp.into_reader().take(300001).read_to_end(&mut b);
            if tipo.starts_with("image/") && b.len() < 300000 { use base64::Engine; data_url = json!(format!("data:{};base64,{}", tipo, base64::engine::general_purpose::STANDARD.encode(&b))); }
        }
    }
    let _ = std::fs::create_dir_all(&pasta);
    let destino = if !data_url.is_null() || arq_sem.is_none() { arq } else { arq_sem.unwrap() };
    let _ = std::fs::write(destino, json!({ "email": email, "dataUrl": data_url, "semGh": sem_gh, "em": num(agora_ms()) }).to_string());
    data_url
}
pub fn commit_arquivo(cwd: &str, hash: &str, arquivo: &str, inteiro: bool) -> Result<V, Erro> {
    static HASH: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^[0-9a-f]{7,40}$").unwrap());
    let raiz = raiz_do(cwd).ok_or_else(sem_repo)?;
    if !HASH.is_match(hash) { return Err(erro(400, "Hash inválido.")); }
    let rel = caminho_seguro(&raiz, arquivo)?;
    let mut a = vec!["show", "--no-color", "--format="];
    if inteiro { a.push(CONTEXTO_INTEIRO); }
    a.extend([hash, "--", &rel]);
    Ok(json!(texto(&git_com(&a, &raiz, Opcoes::default())?)))
}
pub fn commit(cwd: &str, hash: &str) -> Result<V, Erro> {
    static HASH: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^[0-9a-f]{7,40}$").unwrap());
    let raiz = raiz_do(cwd).ok_or_else(sem_repo)?;
    if !HASH.is_match(hash) { return Err(erro(400, "Hash inválido.")); }
    let cab = git(&["show", "--no-color", "-s", "--format=%H%x1f%an <%ae>%x1f%ad%x1f%D%x1f%B", "--date=format:%d/%m/%Y %H:%M", hash], &raiz)?;
    let p: Vec<&str> = cab.splitn(5, '\x1f').collect();
    let g = |k: usize| p.get(k).copied().unwrap_or("");
    let mut arquivos: Vec<V> = git(&["show", "--no-color", "--format=", "--name-status", hash], &raiz)?.split('\n').map(|l| l.trim_end_matches('\r')).filter(|l| !l.is_empty()).map(|l| { let c: Vec<&str> = l.split('\t').collect(); json!({ "letra": c[0].chars().next().map(|x| x.to_string()).unwrap_or_default(), "caminho": c[c.len() - 1] }) }).collect();
    let numeros: Vec<Vec<String>> = git(&["show", "--no-color", "--format=", "--numstat", hash], &raiz).unwrap_or_default().split('\n').map(|l| l.trim_end_matches('\r')).filter(|l| !l.is_empty()).map(|l| l.split('\t').map(|x| x.to_string()).collect()).collect();
    for (i, a) in arquivos.iter_mut().enumerate() {
        let Some(nm) = numeros.get(i) else { continue };
        set(a, "mais", if nm[0] == "-" { V::Null } else { json!(nm[0].parse::<i64>().unwrap_or(0)) });
        set(a, "menos", if nm.get(1).map(|x| x == "-").unwrap_or(true) { V::Null } else { json!(nm[1].parse::<i64>().unwrap_or(0)) });
    }
    Ok(json!({ "hash": g(0), "autor": g(1), "data": g(2), "refs": g(3), "mensagem": g(4).trim(), "arquivos": arquivos }))
}
pub fn branches(cwd: &str) -> Result<V, Erro> {
    let raiz = raiz_do(cwd).ok_or_else(sem_repo)?;
    let saida = git(&["for-each-ref", "--sort=-committerdate", "--format=%(refname)%1f%(refname:short)%1f%(upstream:short)%1f%(committerdate:relative)%1f%(HEAD)", "refs/heads", "refs/remotes"], &raiz)?;
    Ok(V::Array(saida.split('\n').map(|l| l.trim_end_matches('\r')).filter(|l| !l.is_empty()).filter_map(|l| {
        let p: Vec<&str> = l.split('\x1f').collect();
        let g = |k: usize| p.get(k).copied().unwrap_or("");
        if g(1).ends_with("/HEAD") { return None; }
        Some(json!({ "nome": g(1), "remota": g(0).starts_with("refs/remotes/"), "upstream": g(2), "quando": g(3), "atual": g(4) == "*" }))
    }).collect()))
}

// ---------- Ações (uma de cada vez, como a fila do JS) ----------
static FILA_ACOES: Lazy<Mutex<()>> = Lazy::new(Default::default);
pub fn acao(cwd: &str, c: &V) -> Result<V, Erro> {
    let _vez = FILA_ACOES.lock();
    let raiz = raiz_do(cwd).ok_or_else(sem_repo)?;
    let arquivos = || -> Result<Vec<String>, Erro> { let l: Vec<String> = c["arquivos"].as_array().map(|a| a.iter().map(|x| caminho_seguro(&raiz, &s(x))).collect::<Result<Vec<_>, _>>()).unwrap_or(Ok(vec![]))?; if l.is_empty() { Err(erro(400, "Nenhum arquivo.")) } else { Ok(l) } };
    let rede = || Opcoes { tempo: 300000, ..Default::default() };
    let com_args = |base: &[&str], extra: &[String]| -> Vec<String> { base.iter().map(|x| x.to_string()).chain(extra.iter().cloned()).collect() };
    let roda = |a: Vec<String>, o: Opcoes| -> Result<Vec<u8>, Erro> { let r: Vec<&str> = a.iter().map(|x| x.as_str()).collect(); git_com(&r, &raiz, o) };
    ULTIMA_SAIDA.with(|u| u.borrow_mut().clear());
    match gs(c, &["acao"]).as_str() {
        "stage" => { roda(com_args(&["add", "--"], &arquivos()?), Opcoes::default())?; }
        "unstage" => { roda(com_args(&["restore", "--staged", "--"], &arquivos()?), Opcoes::default())?; }
        "stage-tudo" => { git(&["add", "-A"], &raiz)?; }
        "unstage-tudo" => { if git(&["restore", "--staged", "--", "."], &raiz).is_err() { git(&["reset", "-q"], &raiz)?; } }
        "descartar" => {
            let lista = arquivos()?;
            let st = estado(&raiz)?;
            let nao: std::collections::HashSet<String> = st["untracked"].as_array().unwrap().iter().map(|u| gs(u, &["caminho"])).collect();
            let rastreados: Vec<String> = lista.iter().filter(|a| !nao.contains(*a)).cloned().collect();
            let novos: Vec<String> = lista.iter().filter(|a| nao.contains(*a)).cloned().collect();
            if !rastreados.is_empty() { roda(com_args(&["restore", "--"], &rastreados), Opcoes::default())?; }
            if !novos.is_empty() { para_lixeira(&novos.iter().map(|a| join(&raiz, &a.replace('/', "\\"))).collect::<Vec<_>>())?; }
        }
        "commit" => {
            let msg = gs(c, &["mensagem"]).trim().to_string();
            if msg.is_empty() && !tru(&c["amend"]) { return Err(erro(400, "Escreva a mensagem do commit.")); }
            if msg.chars().count() > 5000 { return Err(erro(400, "Mensagem longa demais.")); }
            if tru(&c["prepararTudo"]) { git(&["add", "-A"], &raiz)?; }
            let mut a = vec!["commit".to_string()];
            if tru(&c["amend"]) { a.push("--amend".into()); }
            if msg.is_empty() { a.push("--no-edit".into()); } else { a.push("-F".into()); a.push("-".into()); }
            roda(a, Opcoes { tempo: 300000, entrada: if msg.is_empty() { None } else { Some(format!("{}\n", msg)) }, literal: true })?;
        }
        "fetch" => { roda(vec!["fetch".into(), "--prune".into()], rede())?; }
        "pull" => { roda(vec!["pull".into(), "--ff-only".into()], rede())?; }
        "push" => {
            let st = estado(&raiz)?;
            let b = gs(&st, &["branch"]);
            if b == "HEAD" || b == "(detached)" || b.is_empty() { return Err(erro(400, "HEAD destacado: crie uma branch antes do push.")); }
            if gt(&st, &["upstream"]) { roda(vec!["push".into()], rede())?; } else { let nome = branch_valida(&raiz, &b)?; roda(vec!["push".into(), "-u".into(), "origin".into(), nome], rede())?; }
        }
        "trocar-branch" => {
            let nome = branch_valida(&raiz, &gs(c, &["branch"]))?;
            if tru(&c["remota"]) { roda(vec!["switch".into(), "--track".into(), nome], rede())?; } else { roda(vec!["switch".into(), nome], rede())?; }
        }
        "criar-branch" => { let nome = branch_valida(&raiz, &gs(c, &["nome"]))?; roda(vec!["switch".into(), "-c".into(), nome], rede())?; }
        "stash" => {
            let mut a = vec!["stash".to_string(), "push".into(), "--include-untracked".into()];
            if tru(&c["mensagem"]) { a.push("-m".into()); a.push(fatia(&s(&c["mensagem"]), 200)); }
            roda(a, Opcoes { literal: false, ..Default::default() })?;
        }
        x @ ("stash-aplicar" | "stash-pop" | "stash-apagar") => {
            let i = n(&c["indice"]);
            if i.fract() != 0.0 || !(0.0..=500.0).contains(&i) || !(c["indice"].is_number() || c["indice"].is_string()) { return Err(erro(400, "Stash inválido.")); }
            let refe = format!("stash@{{{}}}", i as i64);
            let atual = git(&["rev-parse", "--verify", "-q", &refe], &raiz).unwrap_or_default().trim().to_lowercase();
            static H40: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^[0-9a-f]{40}$").unwrap());
            if !H40.is_match(&s(&c["hash"])) || atual != s(&c["hash"]).to_lowercase() { return Err(erro(409, "A lista de stash mudou desde que a tela foi atualizada. Confira e tente de novo.")); }
            let verbo = if x == "stash-aplicar" { "apply" } else if x == "stash-pop" { "pop" } else { "drop" };
            roda(vec!["stash".into(), verbo.into(), refe], Opcoes { literal: false, ..Default::default() })?;
        }
        _ => return Err(erro(400, "Ação desconhecida.")),
    }
    let saida_hooks = ULTIMA_SAIDA.with(|u| u.borrow().clone());
    let mut novo = estado(&raiz)?;
    let l: Vec<&str> = saida_hooks.split('\n').collect();
    set(&mut novo, "saida", json!(l[l.len().saturating_sub(30)..].join("\n")));
    Ok(novo)
}
// O repo tem hooks que mexem fora daqui ao trocar de branch / pull? (ex.: Royal sincroniza o programador7)
pub fn hooks_com_efeito(cwd: &str) -> V {
    let Some(raiz) = raiz_do(cwd) else { return json!([]) };
    let cfg = git(&["config", "--get", "core.hooksPath"], &raiz).unwrap_or_default().trim().to_string();
    let caminho = if !cfg.is_empty() { cfg } else { match git(&["rev-parse", "--git-common-dir"], &raiz) { Ok(s_) => join(&resolve(&raiz, s_.trim()), "hooks"), Err(_) => return json!([]) } };
    let pasta = resolve(&raiz, &caminho);
    static RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)rsync|ssh |scp |curl |sftp").unwrap());
    V::Array(["post-checkout", "post-merge", "pre-commit", "commit-msg", "pre-push"].iter().filter(|h| std::fs::read_to_string(join(&pasta, h)).map(|t| RE.is_match(&t)).unwrap_or(false)).map(|h| json!(h)).collect())
}
pub fn a_subir(cwd: &str) -> Result<V, Erro> {
    let Some(raiz) = raiz_do(cwd) else { return Ok(json!([])) };
    let linhas = |t: String| V::Array(t.split('\n').map(|l| l.trim_end_matches('\r')).filter(|l| !l.is_empty()).map(|l| json!(l)).collect());
    match git(&["log", "--format=%h %s", "@{u}..HEAD"], &raiz) {
        Ok(t) => Ok(linhas(t)),
        Err(_) => Ok(linhas(git(&["log", "--format=%h %s", "-n", "50", "HEAD", "--not", "--remotes"], &raiz).unwrap_or_default())),
    }
}
// Não rastreado descartado vai para a Lixeira do Windows (dá para recuperar)
fn para_lixeira(caminhos: &[String]) -> Result<(), Erro> {
    use base64::Engine;
    let script = "Add-Type -AssemblyName Microsoft.VisualBasic; $input | ForEach-Object { if (-not $_) { return }; $p = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($_)); if (Test-Path -LiteralPath $p -PathType Container) { [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteDirectory($p, \"OnlyErrorDialogs\", \"SendToRecycleBin\") } elseif (Test-Path -LiteralPath $p) { [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile($p, \"OnlyErrorDialogs\", \"SendToRecycleBin\") } }";
    let mut c = std::process::Command::new(powershell());
    c.args(["-NoProfile", "-NonInteractive", "-Command", script]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped());
    let mut f = crate::processo::sem_janela(&mut c).spawn().map_err(|e| erro(500, &format!("Não consegui mandar para a Lixeira (nada foi apagado): {}", e)))?;
    if let Some(mut e) = f.stdin.take() { let _ = e.write_all((caminhos.iter().map(|x| base64::engine::general_purpose::STANDARD.encode(x.as_bytes())).collect::<Vec<_>>().join("\n") + "\n").as_bytes()); }
    let r = crate::processo::espera_com_prazo_parcial(f, 30000);
    if !matches!(&r, Some((o, false)) if o.status.success()) { return Err(erro(500, &format!("Não consegui mandar para a Lixeira (nada foi apagado): {}", r.map(|(o, _)| String::from_utf8_lossy(&o.stderr).to_string()).unwrap_or_default()))); }
    let sobrou: Vec<String> = caminhos.iter().filter(|c| std::path::Path::new(c).exists()).map(|c| basename(c)).collect();
    if !sobrou.is_empty() { return Err(erro(500, &format!("Não consegui mandar para a Lixeira: {}", sobrou.join(", ")))); }
    Ok(())
}
