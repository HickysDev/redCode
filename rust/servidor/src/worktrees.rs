// Worktrees git para conversas em paralelo (worktrees.js): cópia isolada do repositório num branch painel/<nome>
use crate::js::*;
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Value as V};

fn git(args: &[&str], cwd: &str) -> Result<String, String> {
    let mut c = std::process::Command::new("git");
    c.args(args).current_dir(cwd).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    let f = crate::processo::sem_janela(&mut c).spawn().map_err(|e| e.to_string())?;
    let (o, cortado) = crate::processo::espera_com_prazo_parcial(f, 20000).ok_or("git falhou")?;
    if cortado || !o.status.success() {
        let e = String::from_utf8_lossy(&o.stderr).trim().to_string();
        let l: Vec<&str> = e.split('\n').collect();
        return Err(l[l.len().saturating_sub(2)..].join(" "));
    }
    Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
}
pub fn repo_de(cwd: &str) -> Result<V, String> { Ok(repo(cwd).map(V::String).unwrap_or(V::Null)) }
fn repo(cwd: &str) -> Option<String> { git(&["rev-parse", "--show-toplevel"], cwd).ok().map(|s| resolve(".", &s)) }
fn slug(nome: &str) -> String {
    static SEP: Lazy<Regex> = Lazy::new(|| Regex::new(r"[^a-z0-9]+").unwrap());
    let b = SEP.replace_all(&crate::editor::chave_locale(nome), "-").trim_matches('-').to_string();
    let b = { let f = fatia(&b, 40); if f.is_empty() { "conversa".to_string() } else { f } };
    format!("{}-{}", b, chrono::Local::now().format("%Y%m%d-%H%M%S"))
}
fn nao_rastreados(repo: &str) -> Vec<String> {
    let mut l: indexmap::IndexSet<String> = indexmap::IndexSet::new();
    for extra in [&["--others", "--exclude-standard"][..], &["--others", "--ignored", "--exclude-standard"][..]] {
        let mut a = vec!["ls-files"]; a.extend_from_slice(extra); a.extend(["--", ".claude", ".mcp.json"]);
        if let Ok(t) = git(&a, repo) { for f in t.split('\n').map(|x| x.trim()).filter(|x| !x.is_empty()) { l.insert(f.into()); } }
    }
    l.into_iter().collect()
}
fn exclui_do_git(repo: &str, arquivos: &[String]) -> Result<(), String> {
    if arquivos.is_empty() { return Ok(()); }
    let comum = resolve(repo, &git(&["rev-parse", "--git-common-dir"], repo)?);
    let arq = join(&join(&comum, "info"), "exclude");
    let _ = std::fs::create_dir_all(crate::perfis::dirname(&arq));
    let atual = std::fs::read_to_string(&arq).unwrap_or_default();
    let existentes: Vec<&str> = atual.split('\n').map(|l| l.trim_end_matches('\r')).collect();
    let novos: Vec<String> = arquivos.iter().map(|f| format!("/{}", f.replace('\\', "/").chars().map(|c| if "[]*?!#".contains(c) { format!("\\{}", c) } else { c.to_string() }).collect::<String>())).filter(|l| !existentes.contains(&l.as_str())).collect();
    if !novos.is_empty() {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&arq).map_err(|e| e.to_string())?;
        let _ = write!(f, "{}# copias do Painel Claude nos worktrees\n{}\n", if !atual.is_empty() && !atual.ends_with('\n') { "\n" } else { "" }, novos.join("\n"));
    }
    Ok(())
}
pub fn criar(cwd: &str, nome: &str) -> Result<V, String> {
    let repo = repo(cwd).ok_or("Esta pasta não é um repositório git.")?;
    let s_ = slug(nome);
    let destino = join(&join(&crate::perfis::dirname(&repo), &format!("{}-worktrees", basename(&repo))), &s_);
    if std::path::Path::new(&destino).exists() { return Err("Já existe uma pasta com esse nome.".into()); }
    let _ = std::fs::create_dir_all(crate::perfis::dirname(&destino));
    let branch = format!("painel/{}", s_);
    git(&["worktree", "add", "-b", &branch, &destino, "HEAD"], &repo)?;
    let mut copiados = vec![];
    for rel in nao_rastreados(&repo) {
        let origem = join(&repo, &rel.replace('/', "\\")); let alvo = join(&destino, &rel.replace('/', "\\"));
        if !std::path::Path::new(&origem).is_file() || std::path::Path::new(&alvo).exists() { continue; }
        let _ = std::fs::create_dir_all(crate::perfis::dirname(&alvo));
        if std::fs::copy(&origem, &alvo).is_ok() { copiados.push(rel); }
    }
    exclui_do_git(&repo, &copiados)?;
    Ok(json!({ "cwd": destino, "branch": branch, "repo": repo, "copiados": copiados }))
}
static WT: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?m)^worktree (.+)$").unwrap());
static BR: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?m)^branch refs/heads/(.+)$").unwrap());
static SEP: Lazy<Regex> = Lazy::new(|| Regex::new(r"\r?\n\r?\n").unwrap());
pub fn listar(cwd: &str) -> Result<V, String> {
    let Some(repo) = repo(cwd) else { return Ok(json!({ "repo": null, "lista": [] })) };
    let texto = git(&["worktree", "list", "--porcelain"], &repo)?;
    let mut lista = vec![];
    for bloco in SEP.split(&texto) {
        let Some(caminho) = WT.captures(bloco).map(|m| m[1].trim().to_string()) else { continue };
        let branch = BR.captures(bloco).map(|m| m[1].trim().to_string()).unwrap_or_default();
        if !branch.starts_with("painel/") { continue; }
        let caminho = resolve(".", &caminho.replace('/', "\\"));
        let pendentes = git(&["status", "--porcelain"], &caminho).ok().map(|t| json!(t.split('\n').filter(|x| !x.is_empty()).count())).unwrap_or(V::Null);
        let a_frente = git(&["rev-list", "--count", &format!("HEAD..{}", branch)], &repo).ok().and_then(|t| t.parse::<i64>().ok()).map(|x| json!(x)).unwrap_or(V::Null);
        lista.push(json!({ "caminho": caminho, "branch": branch, "pendentes": pendentes, "aFrente": a_frente }));
    }
    Ok(json!({ "repo": repo, "lista": lista }))
}
pub fn remover(cwd: &str, caminho: &str) -> Result<V, String> {
    let l = listar(cwd)?;
    let Some(repo) = l["repo"].as_str().map(|x| x.to_string()) else { return Err("Esta pasta não é um repositório git.".into()) };
    let alvo_c = resolve(".", caminho).to_lowercase();
    let alvo = l["lista"].as_array().unwrap().iter().find(|w| gs(w, &["caminho"]).to_lowercase() == alvo_c).cloned().ok_or("Esse worktree não é do painel (só removo branches painel/*).")?;
    if n(&alvo["pendentes"]) > 0.0 { return Err(format!("O worktree tem {} alteração(ões) não commitada(s). Commite ou descarte antes de remover.", s(&alvo["pendentes"]))); }
    let c = gs(&alvo, &["caminho"]);
    if let Err(e) = git(&["worktree", "remove", &c], &repo) {
        let _ = git(&["worktree", "prune"], &repo);
        let sobrou = std::path::Path::new(&c).exists();
        return Err(format!("Não consegui remover: {}.{} O branch {} continua no repositório.", e, if sobrou { format!(" A pasta {} ficou no disco (feche o programa que a usa e apague-a).", c) } else { String::new() }, gs(&alvo, &["branch"])));
    }
    Ok(json!({ "removido": c, "branchMantido": alvo["branch"] }))
}
// Caminho relativo citado numa conversa: acha onde ele existe de fato (pasta da conversa, raiz e outras worktrees)
pub fn resolver_arquivo(cwd: &str, rel: &str) -> Result<V, String> {
    static BARRAS: Lazy<Regex> = Lazy::new(|| Regex::new(r"[\\/]+").unwrap());
    static INI: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\.?[\\/]+").unwrap());
    let r = INI.replace(&BARRAS.replace_all(rel, "\\"), "").to_string();
    if r.is_empty() || r.chars().count() > 400 || std::path::Path::new(&r).is_absolute() || r.split('\\').any(|x| x == "..") { return Ok(json!({ "caminho": null, "achados": [] })); }
    let pasta = resolve(".", cwd);
    let mut bases = vec![pasta.clone()];
    if let Some(rp) = repo(&pasta) {
        let sub = crate::editor::relativo(&rp, &pasta);
        bases.push(rp.clone());
        if let Ok(t) = git(&["worktree", "list", "--porcelain"], &rp) {
            for m in WT.captures_iter(&t) {
                let raiz = resolve(".", &m[1].trim().replace('/', "\\"));
                if !sub.is_empty() && !sub.starts_with("..") { bases.push(join(&raiz, &sub)); }
                bases.push(raiz);
            }
        }
    }
    let mut vistas = std::collections::HashSet::new();
    let mut achados = vec![];
    for b in bases { if !vistas.insert(b.to_lowercase()) { continue; } let alvo = join(&b, &r); if let Ok(m) = std::fs::metadata(&alvo) { achados.push(json!({ "caminho": alvo, "base": b, "mtime": crate::editor::num_f_ms(mtime_ms(&m)) })); } }
    if achados.is_empty() { return Ok(json!({ "caminho": null, "achados": achados })); }
    let escolhido = achados.iter().find(|a| gs(a, &["base"]).to_lowercase() == pasta.to_lowercase()).cloned().unwrap_or_else(|| { let mut v = achados.clone(); v.sort_by(|a, b| n(&b["mtime"]).partial_cmp(&n(&a["mtime"])).unwrap()); v[0].clone() });
    Ok(json!({ "caminho": escolhido["caminho"], "base": escolhido["base"], "achados": achados }))
}
