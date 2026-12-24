// Roteador (server.js 2682–3756): mesma ordem de checagens do JS, para dar as mesmas respostas (inclusive as recusas)
use crate::http::*;
use crate::js::*;
use crate::nucleo::{self, NUCLEO};
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use regex::Regex;
use serde_json::{json, Value as V};
use std::collections::HashMap;

// Token secreto desta subida do servidor: vai no HTML da página e é exigido pelo terminal e pelas imagens
pub static TOKEN: Lazy<String> = Lazy::new(|| hex_aleatorio(24));
const CSP_EDITOR: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self' data:; worker-src 'self' blob:; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'self'";

struct Cache { dados: V, em: f64 }
static CACHE_USO: Lazy<Mutex<Option<Cache>>> = Lazy::new(Default::default);
static CACHE_USO_CONTAS: Lazy<Mutex<HashMap<String, Cache>>> = Lazy::new(Default::default);
static CACHE_MODELOS: Lazy<Mutex<Option<Cache>>> = Lazy::new(Default::default);
static CACHE_COMANDOS: Lazy<Mutex<HashMap<String, Cache>>> = Lazy::new(Default::default);
// Um pedido de cada vez por cache (o "pedido" do JS): quem chega junto espera o mesmo resultado
static TRAVA_USO: Lazy<Mutex<()>> = Lazy::new(Default::default);
static TRAVA_MODELOS: Lazy<Mutex<()>> = Lazy::new(Default::default);
// Claude Code trocou de versão: a próxima leitura da lista já vem do exe novo
pub fn limpa_cache_modelos() { *CACHE_MODELOS.lock() = None; }
// O mais novo da família na última lista lida (ex.: "opus" -> claude-opus-5-6)
pub fn modelo_mais_novo(familia: &str) -> Option<String> {
    let g = CACHE_MODELOS.lock();
    g.as_ref()?.dados["modelos"].as_array()?.iter().find(|m| gs(m, &["familia"]) == familia && gt(m, &["principal"])).map(|m| gs(m, &["id"]))
}

fn nome_usuario() -> String {
    let u = std::env::var("USERNAME").unwrap_or_default();
    let p = u.split(|c: char| c == '.' || c == '_' || c == '-' || c.is_whitespace()).next().unwrap_or("").to_string();
    let mut c = p.chars();
    match c.next() { Some(f) => f.to_uppercase().collect::<String>() + c.as_str(), None => String::new() }
}
// Lista do supportedModels() -> { modelos: [{ id, nome, descricao, familia, esforcos, principal }] }
fn organiza_modelos(lista: &V) -> V {
    static VERS: Lazy<Regex> = Lazy::new(|| Regex::new(r"^claude-[a-z]+-(\d+)(?:-(\d{1,2}))?(?:-|$)").unwrap());
    static OK: Lazy<Regex> = Lazy::new(|| Regex::new(r"^claude-[a-z]+-\d").unwrap());
    let versao = |id: &str| VERS.captures(id).map(|m| m[1].parse::<i64>().unwrap_or(0) * 100 + m.get(2).map(|x| x.as_str().parse::<i64>().unwrap_or(0)).unwrap_or(0)).unwrap_or(0);
    let mut vistos = std::collections::HashSet::new();
    let mut modelos: Vec<(V, String, i64)> = vec![];
    for m in lista.as_array().cloned().unwrap_or_default() {
        let id = if gt(&m, &["resolvedModel"]) { gs(&m, &["resolvedModel"]) } else { gs(&m, &["value"]) };
        if gs(&m, &["value"]) == "default" || !OK.is_match(&id) || !vistos.insert(id.clone()) { continue; }
        let familia = id.split('-').nth(1).unwrap_or("").to_string();
        let nome = if gt(&m, &["displayName"]) { gs(&m, &["displayName"]) } else { id.clone() };
        let esf = m.get("supportedEffortLevels").cloned().filter(|x| tru(x)).unwrap_or(json!([]));
        modelos.push((json!({ "id": id, "nome": nome, "descricao": gs(&m, &["description"]), "familia": familia, "esforcos": esf }), familia, versao(&id)));
    }
    let mut mais_nova: HashMap<String, i64> = HashMap::new();
    for (_, f, v) in &modelos { let e = mais_nova.entry(f.clone()).or_insert(*v); if *v > *e { *e = *v; } }
    let lista: Vec<V> = modelos.into_iter().map(|(mut m, f, v)| { set(&mut m, "principal", V::Bool(mais_nova[&f] == v)); m }).collect();
    json!({ "modelos": lista, "lidoEm": iso_agora() })
}

fn uso(conta: Option<&str>, atualizar: bool) -> Result<V, Resposta> {
    let _t = TRAVA_USO.lock();
    let agora = agora_ms();
    if let Some(c) = conta {
        if !crate::perfis::ID.is_match(c) || !crate::perfis::existe_conta(c) { return Err(Resposta::erro(400, "Conta inválida.")); }
        if let Some(x) = CACHE_USO_CONTAS.lock().get(c) { if agora - x.em <= 55000.0 { return Ok(x.dados.clone()); } }
        let env = crate::perfis::env_da_conversa(&json!({ "claude": c })).map_err(|e| Resposta::erro(409, &e.msg))?;
        let (dados, em) = match crate::chat_processo::uso_do_plano(Some(env)) { Ok(d) => (d, agora_ms()), Err(_) => (json!({ "disponivel": false }), agora_ms() - 30000.0) };
        CACHE_USO_CONTAS.lock().insert(c.into(), Cache { dados: dados.clone(), em });
        return Ok(dados);
    }
    if let Some(x) = CACHE_USO.lock().as_ref() { if !(agora - x.em > 55000.0 || (atualizar && agora - x.em > 10000.0)) { return Ok(x.dados.clone()); } }
    let (dados, em) = match crate::chat_processo::uso_do_plano(None) { Ok(d) => (d, agora_ms()), Err(e) => (json!({ "disponivel": false, "erro": e }), agora_ms() - 30000.0) };
    *CACHE_USO.lock() = Some(Cache { dados: dados.clone(), em });
    Ok(dados)
}
pub fn garante_uso() -> V { let velho = CACHE_USO.lock().as_ref().map(|c| agora_ms() - c.em > 5.0 * 60.0 * 1000.0).unwrap_or(true); if velho { let _ = uso(None, true); } CACHE_USO.lock().as_ref().map(|c| c.dados.clone()).unwrap_or(V::Null) }

fn pasta_conhecida(cwd: &str) -> bool { nucleo::pasta_conhecida(&mut NUCLEO.lock(), cwd) }
fn erro_status(e: crate::editor::Erro) -> Resposta { Resposta::erro(e.status, &e.msg) }

// ---------- rotaChat ----------
fn rota_chat(p: &Pedido) -> Resposta {
    let c = p.caminho.as_str();
    if c == "/api/versao" && p.get() { return ok(crate::reinicio::versao_servidor()); }
    if c == "/api/chat/estado" && p.get() {
        if p.tem("versao") {
            if !confiavel(p) { return recusado(); }
            let pedida: u64 = p.qs("versao").parse().unwrap_or(0);
            let (m, cv) = &*crate::chat_processo::VERSAO;
            let mut g = m.lock();
            if *g == pedida { cv.wait_for(&mut g, std::time::Duration::from_secs(20)); }
            let versao = *g; drop(g);
            return ok(json!({ "versao": versao, "conversas": crate::chat::estado() }));
        }
        return ok(V::Array(crate::chat::estado()));
    }
    if c == "/api/projetos" && p.get() { return ok(V::Array(crate::projetos::lista_projetos(&mut NUCLEO.lock()))); }
    if c == "/api/projetos/assuntos" && p.get() {
        let (sessoes, projetos) = { let mut n = NUCLEO.lock(); (nucleo::lista_sessoes(&mut n, false, false), crate::projetos::lista_projetos(&mut n)) };
        let mut assuntos = Obj::new();
        for pr in projetos {
            if gt(&pr, &["semProjeto"]) { continue; }
            let cwd = gs(&pr, &["cwd"]);
            let titulos: Vec<String> = sessoes.iter().filter(|x| gt(x, &["cwd"]) && gs(x, &["cwd"]).to_lowercase() == cwd.to_lowercase()).map(|x| gs(x, &["titulo"])).collect();
            assuntos.insert(cwd.clone(), crate::projetos::assuntos_do_projeto(&cwd, &titulos));
        }
        return ok(V::Object(assuntos));
    }
    if c == "/api/disco" && p.get() { if !confiavel(p) { return recusado(); } return ok(crate::disco::relatorio()); }
    if c == "/api/remotos" && p.get() {
        let est = crate::remoto::ESTADO_SERVIDOR.lock().clone();
        let servidores: Vec<V> = crate::remoto::lista(&nucleo::le_dados()).into_iter().map(|mut r| { let e = est.get(&s(&r["id"])).cloned().unwrap_or(V::Null); set(&mut r, "estado", e); r }).collect();
        return ok(json!({ "versaoClaude": crate::remoto::VERSAO_CLAUDE, "temChave": crate::remoto::tem_chave(), "servidores": servidores }));
    }
    if c == "/api/dados" && p.get() {
        let mut d = nucleo::le_dados();
        set(&mut d, "chatProjeto", json!(crate::transcript::pasta_do_projeto(&crate::config::chat_dir())));
        set(&mut d, "usuario", json!(nome_usuario()));
        set(&mut d, "economia", V::Bool(crate::conversas::le_economia()));
        if let Some(c) = nucleo::aviso_dados_corrompidos() { set(&mut d, "avisoDadosCorrompidos", json!(c)); }
        return ok(d);
    }
    if c.starts_with("/api/git/") {
        if !confiavel(p) { return recusado(); }
        let cwd = if p.get() { p.qs("cwd") } else { String::new() };
        static SESS: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^[^\\/]+/[0-9a-f-]{36}$").unwrap());
        let sess = p.qs("sessao");
        let mut ctx = None;
        if SESS.is_match(&sess) {
            let (pj, ss) = sess.split_once('/').unwrap();
            let ent = nucleo::entrada_da_conversa(pj, ss);
            if tru(&ent) { match crate::perfis::env_da_conversa(&ent) { Ok(env) => ctx = Some(crate::git_scm::Contexto { env, identidade: if gt(&ent, &["git"]) { Some(gs(&ent, &["git"])) } else { None } }), Err(e) => return Resposta::erro(409, &e.msg) } }
        }
        return crate::git_scm::com_contexto(ctx, || {
            let r: Result<V, crate::git_scm::Erro> = (|| {
                if p.get() {
                    if !pasta_conhecida(&cwd) { return Err(crate::git_scm::erro(403, "Pasta de projeto desconhecida.")); }
                    let q = |k: &str| p.q(k);
                    return match c {
                        "/api/git/estado" => crate::git_scm::estado(&cwd),
                        "/api/git/diff" => Ok(json!({ "diff": crate::git_scm::diff(&cwd, &p.qs("arquivo"), p.qs("staged") == "1", p.qs("inteiro") == "1")? })),
                        "/api/git/versoes" => crate::git_scm::versoes(&cwd, &p.qs("arquivo"), &p.qs("modo"), &p.qs("hash")),
                        "/api/git/log" => crate::git_scm::log(&cwd, q("n")),
                        "/api/git/por-conversa" => Ok(crate::conversas::conversas_do_repositorio(&mut NUCLEO.lock(), &q("raiz").filter(|x| !x.is_empty()).unwrap_or(cwd.clone()))),
                        "/api/git/commit" => if p.tem("arquivo") && !p.qs("arquivo").is_empty() { Ok(json!({ "diff": crate::git_scm::commit_arquivo(&cwd, &p.qs("hash"), &p.qs("arquivo"), p.qs("inteiro") == "1")? })) } else { crate::git_scm::commit(&cwd, &p.qs("hash")) },
                        "/api/git/branches" => crate::git_scm::branches(&cwd),
                        "/api/git/a-subir" => Ok(json!({ "commits": crate::git_scm::a_subir(&cwd)?, "hooks": crate::git_scm::hooks_com_efeito(&cwd) })),
                        "/api/git/hooks" => Ok(json!({ "hooks": crate::git_scm::hooks_com_efeito(&cwd) })),
                        "/api/git/avatar" => Ok(json!({ "dataUrl": crate::git_scm::avatar(&cwd, &p.qs("email"), &p.qs("hash")) })),
                        _ => Err(crate::git_scm::erro(404, "não encontrado")),
                    };
                }
                if !p.post() || c != "/api/git/acao" { return Err(crate::git_scm::erro(405, "use POST")); }
                let corpo = p.json(1_000_000).map_err(|e| crate::git_scm::erro(400, &e))?;
                if !pasta_conhecida(&gs(&corpo, &["cwd"])) { return Err(crate::git_scm::erro(403, "Pasta de projeto desconhecida.")); }
                crate::git_scm::acao(&gs(&corpo, &["cwd"]), &corpo)
            })();
            match r { Ok(v) => ok(v), Err(e) => Resposta::erro(e.status, &e.msg) }
        });
    }
    if p.get() && c == "/api/automacao" {
        if !confiavel(p) { return recusado(); }
        let d = nucleo::le_dados();
        let desde: f64 = p.qs("desde").parse().unwrap_or(0.0);
        let ag = d["agendamentos"].as_array().cloned().unwrap_or_default();
        let fi = d["fila"].as_array().cloned().unwrap_or_default();
        let outros = ag.iter().filter(|a| !crate::automacao::do_perfil(a)).count() + fi.iter().filter(|a| !crate::automacao::do_perfil(a)).count();
        return ok(json!({ "agendamentos": ag.iter().filter(|a| crate::automacao::do_perfil(a)).collect::<Vec<_>>(), "fila": fi.iter().filter(|a| crate::automacao::do_perfil(a)).collect::<Vec<_>>(), "outrosPerfis": outros, "filaPausada": tru(&d["filaPausada"]), "eventos": crate::automacao::eventos_desde(desde), "agora": num(agora_ms()) }));
    }
    if p.get() && (c == "/api/github" || c == "/api/hooks") {
        if !confiavel(p) { return recusado(); }
        let cwd = p.qs("cwd");
        if !cwd.is_empty() && !pasta_conhecida(&cwd) { return Resposta::erro(403, "Pasta de projeto desconhecida."); }
        if c == "/api/hooks" { return ok(crate::integracoes::hooks(&cwd)); }
        if cwd.is_empty() { return Resposta::erro(400, "cwd?"); }
        return match crate::integracoes::github(&cwd) { Ok(v) => ok(v), Err(e) => Resposta::erro(500, &e) };
    }
    if p.get() && ["/api/busca", "/api/resumo-dia", "/api/modelos-pedido"].contains(&c) {
        if !confiavel(p) { return recusado(); }
        let r = match c {
            "/api/busca" => { let sessoes = nucleo::lista_sessoes(&mut NUCLEO.lock(), false, false); crate::alem::busca(&sessoes, &p.qs("q"), if p.qs("tipo") == "arquivo" { "arquivo" } else { "texto" }) }
            "/api/resumo-dia" => Ok(crate::alem::resumo_dia()),
            _ => Ok(crate::alem::modelos(&nucleo::le_dados())),
        };
        return match r { Ok(v) => ok(v), Err(e) => Resposta::erro(400, &e) };
    }
    if p.get() && ["/api/worktree/repo", "/api/worktrees", "/api/resolver-arquivo"].contains(&c) {
        if !confiavel(p) { return recusado(); }
        let cwd = p.qs("cwd");
        if !pasta_conhecida(&cwd) { return Resposta::erro(403, "Pasta de projeto desconhecida."); }
        let r = match c { "/api/worktree/repo" => crate::worktrees::repo_de(&cwd).map(|r| json!({ "repo": r })), "/api/resolver-arquivo" => crate::worktrees::resolver_arquivo(&cwd, &p.qs("caminho")), _ => crate::worktrees::listar(&cwd) };
        return match r { Ok(v) => ok(v), Err(e) => Resposta::erro(500, &e) };
    }
    if p.get() && (c == "/api/por-comando/vivo" || c == "/api/por-comando") {
        if !confiavel(p) { return recusado(); }
        let projeto = p.qs("projeto"); let sessao = p.qs("sessao");
        if projeto.is_empty() || sessao.is_empty() || !sem_barra(&format!("{}{}", projeto, sessao)) { return Resposta::erro(400, "sessão inválida"); }
        let mut n = NUCLEO.lock();
        let r = if c == "/api/por-comando/vivo" {
            let visto = parse(&p.q("visto").unwrap_or_else(|| "{}".into())).filter(|v| v.is_object()).unwrap_or(obj());
            nucleo::alteracoes_ao_vivo(&mut n, &projeto, &sessao, &p.qs("id"), &visto)
        } else { nucleo::alteracoes_do_comando(&mut n, &projeto, &sessao, &p.qs("id")) };
        return if r.is_null() { Resposta::erro(404, "Sessão não encontrada.") } else { ok(r) };
    }
    if p.get() && c.starts_with("/api/editor/") {
        if !confiavel(p) { return recusado(); }
        let cwd = p.qs("cwd");
        if !pasta_conhecida(&cwd) { return Resposta::erro(403, "Pasta de projeto desconhecida."); }
        let r = match c {
            "/api/editor/arvore" => crate::editor::arvore(&cwd, &p.q("dir").filter(|x| !x.is_empty()).unwrap_or_else(|| ".".into())),
            "/api/editor/arquivo" => {
                let caminho = p.qs("caminho");
                let abs = resolve(&cwd, &caminho);
                let dentro = abs.to_lowercase().starts_with(&format!("{}\\", resolve(".", &cwd).to_lowercase()));
                let cod = p.q("codificacao");
                let lido = if !dentro && nucleo::editado_na_sessao(&mut NUCLEO.lock(), &p.qs("projeto"), &p.qs("sessao"), &abs) { crate::editor::ler(&crate::perfis::dirname(&abs), &basename(&abs), cod.as_deref()) } else { crate::editor::ler(&cwd, &caminho, cod.as_deref()) };
                if let Ok(l) = &lido { nucleo::guarda_retrato(&mut NUCLEO.lock(), &gs(l, &["caminho"]), gs(l, &["conteudo"])); }
                lido
            }
            "/api/editor/buscar" => crate::editor::buscar(&cwd, &p.qs("q"), p.qs("caso") == "1", p.qs("regex") == "1"),
            "/api/editor/diagnosticos" => crate::editor::diagnosticos(&cwd, &p.qs("caminho")),
            _ => return nao_encontrado(),
        };
        return match r { Ok(v) => ok(v), Err(e) => erro_status(e) };
    }
    if p.get() && ["/api/diff", "/api/mcp", "/api/plugins"].contains(&c) {
        if !confiavel(p) { return recusado(); }
        if c == "/api/plugins" { return match crate::conversas::le_plugins() { Ok(v) => ok(v), Err(e) => Resposta::erro(500, &e) }; }
        let detalhe = crate::conversas::sessao_do_corpo(&mut NUCLEO.lock(), &json!({ "projeto": p.q("projeto"), "sessao": p.q("sessao") }));
        let Some(detalhe) = detalhe else { return Resposta::erro(404, "Sessão não encontrada.") };
        if c == "/api/diff" {
            let arquivo = p.qs("arquivo");
            if arquivo.is_empty() { return Resposta::erro(400, "arquivo?"); }
            let mut d = crate::conversas::diffs_do_arquivo(&p.qs("projeto"), &p.qs("sessao"), &arquivo);
            let cwd = gs(&detalhe, &["cwd"]);
            set(&mut d, "git", crate::conversas::git_diff(&cwd, &resolve(&cwd, &arquivo)).map(V::String).unwrap_or(V::Null));
            return ok(d);
        }
        if NUCLEO.lock().trocando_conta.contains(&p.qs("sessao")) { return Resposta::erro(409, "A conversa está trocando de conta. Tente de novo em alguns segundos."); }
        let ent = nucleo::entrada_da_conversa(&p.qs("projeto"), &p.qs("sessao"));
        let env = if tru(&ent) { match crate::perfis::env_da_conversa(&ent) { Ok(e) => Some(e), Err(e) => return Resposta::erro(500, &e.msg) } } else { None };
        return match crate::chat_processo::status_mcp(&p.qs("sessao"), &gs(&detalhe, &["cwd"]), env) { Ok(v) => ok(v), Err(e) => Resposta::erro(500, &e) };
    }
    if c == "/api/perfis" && p.get() {
        if !confiavel(p) { return recusado(); }
        return crate::perfis_acoes::rota_lista();
    }
    if !p.post() { return Resposta::erro(405, "use POST"); }
    if !confiavel(p) { return recusado(); }
    let limite = if c == "/api/chat/enviar" { 35_000_000 } else if c == "/api/editor/salvar" { 8_000_000 } else { 1_000_000 };
    let corpo = match p.json(limite) { Ok(v) => v, Err(e) => return Resposta::erro(500, &e) };
    if gt(&corpo, &["sessao"]) && NUCLEO.lock().trocando_conta.contains(&s(&corpo["sessao"])) && ["/api/chat/enviar", "/api/chat/voltar", "/api/chat/ramificar", "/api/mcp/acao"].contains(&c) {
        return Resposta::erro(409, "A conversa está trocando de conta. Tente de novo em alguns segundos.");
    }
    crate::rotas_post::trata(c, &corpo)
}

// ---------- Estáticos ----------
fn estatico(nome: &str, tipo: &str, extra: &[(&str, &str)]) -> Resposta {
    match crate::estaticos::arquivo(nome) { Some(b) => Resposta::bytes(200, tipo, b, extra), None => nao_encontrado() }
}
const VENDOR: &[(&str, &str, &str)] = &[
    ("/vendor/xterm.js", "@xterm/xterm/lib/xterm.js", "text/javascript; charset=utf-8"),
    ("/vendor/xterm.css", "@xterm/xterm/css/xterm.css", "text/css; charset=utf-8"),
    ("/vendor/addon-fit.js", "@xterm/addon-fit/lib/addon-fit.js", "text/javascript; charset=utf-8"),
    ("/vendor/popper.js", "@popperjs/core/dist/umd/popper.min.js", "text/javascript; charset=utf-8"),
    ("/vendor/tippy.js", "tippy.js/dist/tippy-bundle.umd.min.js", "text/javascript; charset=utf-8"),
    ("/vendor/marked.js", "marked/lib/marked.umd.js", "text/javascript; charset=utf-8"),
    ("/vendor/purify.js", "dompurify/dist/purify.js", "text/javascript; charset=utf-8"),
];

pub fn trata(p: &Pedido) -> Resposta {
    let inicio = agora_ms();
    let r = trata_dentro(p);
    let ms = agora_ms() - inicio;
    static LONGOS: Lazy<Regex> = Lazy::new(|| Regex::new(r"^/(api/voz|api/extensoes/eventos|api/por-comando/vivo|api/chat/estado|api/midia$|ws/)").unwrap());
    if ms > 8000.0 && !LONGOS.is_match(&p.caminho) { crate::log::linha(&format!("pedido lento: {} {} {} ms", p.metodo, p.caminho, ms as u64)); }
    r
}
fn trata_dentro(p: &Pedido) -> Resposta {
    let c = p.caminho.as_str();
    if c == "/api/desktop" { if !host_local(p) { return Resposta::bytes(421, "text/plain; charset=utf-8", "Host não permitido".as_bytes().to_vec(), &[]); } return crate::desktop::rota(p); }
    if c == "/api/diagnostico" && p.post() {
        if !host_local(p) || p.h("origin").map(|o| !origem_local(o)).unwrap_or(false) { return Resposta::vazio(403); }
        let corpo: String = String::from_utf8_lossy(&p.corpo).chars().take(4000).collect();
        crate::log::linha(&format!("página com pedidos presos: {}", fatia(&corpo.replace(['\r', '\n'], " "), 1500)));
        return Resposta::vazio(204);
    }
    if !host_local(p) { return Resposta::bytes(421, "text/plain; charset=utf-8", "Host não permitido".as_bytes().to_vec(), &[]); }
    if c == "/" || c == "/editor.html" {
        let nome = if c == "/" { "index.html" } else { "editor.html" };
        let Some(b) = crate::estaticos::arquivo(nome) else { return nao_encontrado() };
        let html = String::from_utf8_lossy(&b).replacen("__PAINEL_TOKEN__", &TOKEN, 1).into_bytes();
        let r = Resposta::bytes(200, "text/html; charset=utf-8", html, &[("Cache-Control", "no-store")]);
        return if c == "/" { r } else { r.com("Content-Security-Policy", CSP_EDITOR) };
    }
    if c == "/favicon.svg" || c == "/favicon.ico" { return estatico("favicon.svg", "image/svg+xml", &[("Cache-Control", "max-age=86400"), ("X-Content-Type-Options", "nosniff")]); }
    if c == "/formatador.html" { return estatico("formatador.html", "text/html; charset=utf-8", &[("Cache-Control", "no-store"), ("Content-Security-Policy", CSP_EDITOR)]); }
    if c == "/formatador.js" || c == "/editor.js" { return estatico(&c[1..], "text/javascript; charset=utf-8", &[("Cache-Control", "no-store"), ("X-Content-Type-Options", "nosniff")]); }
    if c == "/editor-md.js" || c == "/editor-recursos.js" { return estatico(&c[1..], "text/javascript; charset=utf-8", &[("Cache-Control", "no-store")]); }
    if let Some(resto) = c.strip_prefix("/vendor/monaco/") {
        let rel = decodifica(resto);
        if rel.split(['/', '\\']).any(|x| x == "..") { return nao_encontrado(); }
        let tipo = match crate::editor::extensao(&rel).as_str() { ".js" => "text/javascript; charset=utf-8", ".css" => "text/css; charset=utf-8", ".ttf" => "font/ttf", ".json" | ".map" => "application/json", _ => return nao_encontrado() };
        return match crate::estaticos::modulo(&format!("monaco-editor/min/vs/{}", rel)) { Some(b) => Resposta::bytes(200, tipo, b, &[("Cache-Control", "max-age=86400"), ("X-Content-Type-Options", "nosniff")]), None => nao_encontrado() };
    }
    if let Some((_, rel, tipo)) = VENDOR.iter().find(|(r, _, _)| *r == c) {
        return match crate::estaticos::modulo(rel) { Some(b) => Resposta::bytes(200, tipo, b, &[("Cache-Control", "max-age=86400"), ("X-Content-Type-Options", "nosniff")]), None => nao_encontrado() };
    }
    if let Some(r) = crate::estaticos::vendor_extra(c) { return r; }
    if p.get() && c == "/api/editor/imagem" {
        let cwd = p.qs("cwd");
        if p.qs("t") != *TOKEN || !pasta_conhecida(&cwd) { return Resposta::vazio(403); }
        let raiz = resolve(".", &cwd);
        let abs = resolve(&raiz, &p.qs("caminho"));
        let tipo = match crate::editor::extensao(&abs).as_str() { ".png" => "image/png", ".jpg" | ".jpeg" => "image/jpeg", ".gif" => "image/gif", ".webp" => "image/webp", ".bmp" => "image/bmp", ".svg" => "image/svg+xml", _ => return Resposta::vazio(404) };
        if !abs.to_lowercase().starts_with(&format!("{}\\", raiz.to_lowercase())) { return Resposta::vazio(404); }
        let Ok(m) = std::fs::metadata(&abs) else { return Resposta::vazio(404) };
        if !m.is_file() || m.len() > 10 * 1024 * 1024 { return Resposta::vazio(404); }
        // Arquivo sumiu entre o stat e a leitura: 404 (no JS o stream sem tratamento de erro podia derrubar o servidor)
        return match std::fs::read(&abs) { Ok(b) => Resposta::bytes(200, tipo, b, &[("Cache-Control", "no-cache"), ("X-Content-Type-Options", "nosniff"), ("Content-Security-Policy", "default-src 'none'; style-src 'unsafe-inline'; sandbox")]), Err(_) => Resposta::vazio(404) };
    }
    if p.get() && c == "/icone-arquivo" {
        let arq = nucleo::icone_do_arquivo(&mut NUCLEO.lock(), &p.qs("nome"), &p.qs("tema"), p.qs("pasta") == "1", p.qs("aberta") == "1");
        return match arq.and_then(|a| std::fs::read(a).ok()) { Some(b) => Resposta::bytes(200, "image/svg+xml", b, &[("Cache-Control", "max-age=86400"), ("X-Content-Type-Options", "nosniff")]), None => Resposta::vazio(404) };
    }
    const DO_CHAT: &[&str] = &["/api/projetos", "/api/projetos/assuntos", "/api/dados", "/api/favorito", "/api/grupos", "/api/voz", "/api/terminal/externo", "/api/arquivar-auto", "/api/renomear", "/api/arquivar", "/api/versao", "/api/reiniciar", "/api/diff", "/api/mcp", "/api/mcp/acao", "/api/plugins", "/api/editor/arvore", "/api/editor/arquivo", "/api/editor/salvar", "/api/editor/diagnosticos", "/api/editor/buscar", "/api/editor/formatar", "/api/por-comando", "/api/por-comando/vivo", "/api/worktree/repo", "/api/worktrees", "/api/resolver-arquivo", "/api/worktree/criar", "/api/worktree/remover", "/api/busca", "/api/resumo-dia", "/api/modelos-pedido", "/api/github", "/api/hooks", "/api/trello", "/api/automacao", "/api/agendamentos", "/api/agendamentos/rodar", "/api/fila", "/api/pastas", "/api/navegador", "/api/agentes", "/api/perfis", "/api/conversa/conta", "/api/conversa/mover-conta", "/api/remotos", "/api/economia", "/api/disco"];
    if c.starts_with("/api/chat/") || ["/api/auth/entrar", "/api/auth/cancelar", "/api/auth/codigo", "/api/plugins/acao"].contains(&c) || c.starts_with("/api/git/") || DO_CHAT.contains(&c) { return rota_chat(p); }
    if c == "/api/auth/estado" { if !confiavel(p) { return recusado(); } return ok(crate::login::estado()); }
    if c == "/api/plugins/estado" { if !confiavel(p) { return recusado(); } return ok(crate::plugins::estado()); }
    if c == "/api/sessoes" { return ok(V::Array(nucleo::lista_sessoes(&mut NUCLEO.lock(), p.qs("antigas") == "1", false))); }
    if c == "/api/tasks" {
        let t = nucleo::lista_tasks(&mut NUCLEO.lock());
        if p.q("desde").as_deref() == Some(gs(&t, &["hash"]).as_str()) { return Resposta::vazio(304); }
        return ok(t);
    }
    if c == "/api/midia/capa" && p.get() {
        let capa = crate::midia::capa_atual();
        if p.qs("t") != *TOKEN || capa.is_none() { return Resposta::vazio(if capa.is_some() { 403 } else { 404 }); }
        return Resposta::bytes(200, "image/png", capa.unwrap(), &[("Cache-Control", "max-age=3600"), ("X-Content-Type-Options", "nosniff")]);
    }
    if c == "/api/midia/video" && p.post() {
        static EXT: Lazy<Regex> = Lazy::new(|| Regex::new(r"^chrome-extension://[a-p]{32}$").unwrap());
        let origem = p.h("origin").unwrap_or("");
        if p.h("x-redcode-extensao") != Some("1") || (!origem.is_empty() && !EXT.is_match(origem)) { return Resposta::erro(403, "só a extensão do Red Code"); }
        return match p.json(10_000) { Ok(mut v) => { set(&mut v, "fonte", json!("extensao")); crate::video::recebe(v); ok(json!({ "ok": true })) } Err(e) => Resposta::erro(400, &e) };
    }
    if c == "/api/midia/extensao" && p.post() {
        if !confiavel(p) { return recusado(); }
        return match p.json(10_000).and_then(|v| crate::video::instala_extensao(&gs(&v, &["navegador"]), gt(&v, &["reiniciar"]))) { Ok(v) => ok(v), Err(e) => Resposta::erro(400, &e) };
    }
    if c == "/api/midia/video" && p.get() { if !confiavel(p) { return recusado(); } return ok(crate::video::estado_para_pagina()); }
    if c == "/api/players-externos" {
        if !confiavel(p) { return recusado(); }
        if p.get() { return ok(crate::players_externos::lista()); }
        return match p.json(10_000).and_then(|v| crate::players_externos::executa(&gs(&v, &["id"]), &gs(&v, &["acao"]))) { Ok(v) => ok(v), Err(e) => Resposta::erro(400, &e) };
    }
    if c == "/api/midia/video-url" && p.get() {
        if !confiavel(p) { return recusado(); }
        return match crate::video::url_do_video(&p.qs("id")) { Ok(u) => ok(json!({ "url": u })), Err((codigo, msg)) => Resposta::json(if codigo == "sem-ytdlp" { 404 } else { 502 }, &json!({ "erro": msg, "codigo": codigo })) };
    }
    if c == "/api/midia/ytdlp" && p.post() {
        if !confiavel(p) { return recusado(); }
        return match crate::video::instala_ytdlp() { Ok(cam) => ok(json!({ "ok": true, "caminho": cam })), Err(e) => Resposta::erro(502, &e) };
    }
    if c == "/clipe.html" || c == "/clipe.js" || c == "/tasks.js" {
        return estatico(&c[1..], if c.ends_with(".js") { "text/javascript; charset=utf-8" } else { "text/html; charset=utf-8" }, &[("Cache-Control", "no-store"), ("X-Content-Type-Options", "nosniff")]);
    }
    if c == "/api/visual-pets" { if !confiavel(p) { return recusado(); } return crate::rotas_post::visual_pets(p); }
    if c.starts_with("/api/extensoes/") { return crate::extensoes::rota(p); }
    if c == "/api/credenciais-conversas" || c == "/api/credenciais-conversas/valor" {
        if !confiavel(p) { return recusado(); }
        if c == "/api/credenciais-conversas/valor" {
            if !p.post() { return Resposta::erro(405, "método não permitido"); }
            let id = p.json(1000).map(|v| s(&v["id"])).unwrap_or_default();
            return match crate::credenciais::valor(&id) { Some(v) => ok(json!({ "valor": v })), None => Resposta::erro(404, "Não achei mais essa credencial: procure de novo.") };
        }
        let Some(tipo) = crate::credenciais::tipo_do_pedido(&p.qs("titulo"), &p.qs("prompt")) else { return ok(json!({ "tipo": null, "itens": [] })) };
        let (titulos, raizes) = { let mut n = NUCLEO.lock(); let t: HashMap<String, String> = nucleo::lista_sessoes(&mut n, false, false).iter().map(|x| (gs(x, &["id"]), gs(x, &["titulo"]))).collect(); let mut r = vec![nucleo::raiz_projetos()]; r.extend(nucleo::raizes_extras(&nucleo::le_dados()).into_iter().map(|x| x.0)); (t, r) };
        return ok(json!({ "tipo": tipo, "itens": crate::credenciais::procura(&tipo, &raizes, &titulos) }));
    }
    if c == "/api/novidades" && p.get() { if !confiavel(p) { return recusado(); } return ok(json!({ "versaoApp": crate::config::versao(), "versoes": crate::novidades::lista() })); }
    if c == "/api/midia" {
        if !confiavel(p) { return recusado(); }
        if p.get() {
            let estado = if p.tem("versao") { crate::midia::espera(&p.qs("versao"), 20000) } else { crate::midia::le() };
            if crate::video::eh_navegador(&gs(&estado, &["app"])) && !crate::video::extensao_ativa() { crate::video::nativo_usado(); }
            return ok(estado);
        }
        return match p.json(10_000).and_then(|v| crate::midia::comando(&gs(&v, &["acao"]), if v["segundos"].is_number() { n(&v["segundos"]) } else { f64::NAN })) { Ok(_) => ok(json!({ "ok": true })), Err(e) => Resposta::erro(400, &e) };
    }
    if c == "/api/modelos-claude" {
        if !confiavel(p) { return recusado(); }
        let _t = TRAVA_MODELOS.lock();
        let (tem, em) = CACHE_MODELOS.lock().as_ref().map(|c| (true, c.em)).unwrap_or((false, 0.0));
        let vencido = !tem || agora_ms() - em > 6.0 * 3600e3 || (p.tem("atualizar") && agora_ms() - em > 60000.0);
        if vencido {
            match crate::chat_processo::modelos_disponiveis() {
                Ok(l) => *CACHE_MODELOS.lock() = Some(Cache { dados: organiza_modelos(&l), em: agora_ms() }),
                Err(e) => { let mut g = CACHE_MODELOS.lock(); let dados = g.as_ref().map(|c| c.dados.clone()).unwrap_or(json!({ "erro": e, "modelos": [] })); *g = Some(Cache { dados, em: agora_ms() - 6.0 * 3600e3 + 120000.0 }); }
            }
        }
        return ok(CACHE_MODELOS.lock().as_ref().map(|c| c.dados.clone()).unwrap_or(V::Null));
    }
    if c == "/api/uso" { return match uso(p.q("conta").filter(|x| !x.is_empty()).as_deref(), p.tem("atualizar")) { Ok(v) => ok(v), Err(r) => r }; }
    if c == "/api/regras" { let cwd = p.qs("cwd"); let cwd = if pasta_conhecida(&cwd) { cwd } else { String::new() }; return ok(crate::projetos::regras_e_agentes(&mut NUCLEO.lock(), &cwd)); }
    if c == "/api/config-modelos" { let cwd = p.qs("cwd"); return ok(nucleo::config_modelos(if pasta_conhecida(&cwd) { &cwd } else { "" })); }
    if c == "/api/comandos" {
        let cwd = p.qs("cwd");
        let pasta = if pasta_conhecida(&cwd) { cwd } else { String::new() };
        let do_disco = crate::projetos::lista_comandos(&pasta);
        if pasta.is_empty() { return ok(V::Array(do_disco)); }
        let chave = pasta.to_lowercase();
        let velho = CACHE_COMANDOS.lock().get(&chave).map(|c| agora_ms() - c.em > 600000.0).unwrap_or(true);
        if velho {
            match crate::chat_processo::comandos_disponiveis(&pasta) {
                Ok(lista) => {
                    let origem: HashMap<String, String> = do_disco.iter().map(|x| (gs(x, &["nome"]), gs(x, &["origem"]))).collect();
                    let det: HashMap<String, V> = do_disco.iter().map(|x| (gs(x, &["nome"]), x.clone())).collect();
                    let itens: Vec<V> = lista.as_array().cloned().unwrap_or_default().into_iter().filter(|x| !gs(x, &["name"]).starts_with("__")).map(|x| {
                        let nome = gs(&x, &["name"]);
                        let o = if gt(&x, &["builtin"]) { "Claude Code".to_string() } else { origem.get(&nome).cloned().unwrap_or_else(|| if nome.contains(':') { "plugin".into() } else { "skill".into() }) };
                        let d = det.get(&nome);
                        let longa = d.map(|d| gs(d, &["descricaoLonga"])).filter(|x| !x.is_empty()).unwrap_or_else(|| corta(&gs(&x, &["description"]), 600));
                        json!({ "nome": nome, "descricao": corta(&gs(&x, &["description"]), 140), "dica": gs(&x, &["argumentHint"]), "origem": o, "descricaoLonga": longa, "parametros": d.map(|d| d["parametros"].clone()).filter(|v| tru(v)).unwrap_or(json!([])) })
                    }).collect();
                    let mut g = CACHE_COMANDOS.lock();
                    if g.len() > 100 { g.clear(); }
                    g.insert(chave.clone(), Cache { dados: V::Array(itens), em: agora_ms() });
                }
                Err(_) => return ok(V::Array(do_disco)),
            }
        }
        let lista = CACHE_COMANDOS.lock().get(&chave).map(|c| c.dados.as_array().cloned().unwrap_or_default()).unwrap_or_default();
        return ok(V::Array(crate::projetos::com_clear(lista)));
    }
    if c == "/api/arquivos" {
        let cwd = p.qs("cwd");
        if !pasta_conhecida(&cwd) { return Resposta::erro(400, "pasta desconhecida"); }
        return ok(json!(crate::projetos::busca_arquivos(&cwd, &p.qs("q"))));
    }
    static EXP: Lazy<Regex> = Lazy::new(|| Regex::new(r"^/api/exportar/([^/]+)/([^/]+)$").unwrap());
    if let Some(m) = EXP.captures(c) {
        let projeto = decodifica(&m[1]); let id = decodifica(&m[2]);
        if !sem_barra(&format!("{}{}", projeto, id)) { return Resposta::erro(400, "inválido"); }
        let Some(md) = crate::projetos::exporta_markdown(&mut NUCLEO.lock(), &projeto, &id) else { return Resposta::erro(404, "sessão não encontrada") };
        let disp = format!("attachment; filename=\"conversa-{}.md\"", fatia(&id, 8));
        return Resposta::bytes(200, "text/markdown; charset=utf-8", md.into_bytes(), &[("Content-Disposition", &disp)]);
    }
    static ARQ: Lazy<Regex> = Lazy::new(|| Regex::new(r"^/api/arquivo/([a-f0-9]{24})(?:/[^/]*)?$").unwrap());
    if let Some(m) = ARQ.captures(c) { return serve_arquivo(&m[1]); }
    static IMG: Lazy<Regex> = Lazy::new(|| Regex::new(r"^/api/imagem/([a-f0-9]{20})$").unwrap());
    if let Some(m) = IMG.captures(c) {
        static TIPO: Lazy<Regex> = Lazy::new(|| Regex::new(r"^image/(png|jpeg|gif|webp)$").unwrap());
        let ponteiro = NUCLEO.lock().l.imagens.get(&m[1]).cloned();
        let Some(pt) = ponteiro.filter(|x| TIPO.is_match(&gs(x, &["tipo"]))) else { return Resposta::erro(404, "imagem não encontrada") };
        let Some(b) = crate::transcript::le_imagem(&pt) else { return Resposta::erro(404, "imagem não encontrada") };
        return Resposta::bytes(200, &gs(&pt, &["tipo"]), b, &[("Cache-Control", "private, max-age=3600"), ("X-Content-Type-Options", "nosniff")]);
    }
    static SES: Lazy<Regex> = Lazy::new(|| Regex::new(r"^/api/sessao/([^/]+)/([^/]+)$").unwrap());
    if let Some(m) = SES.captures(c) {
        return match nucleo::detalhe_sessao(&mut NUCLEO.lock(), &decodifica(&m[1]), &decodifica(&m[2])) { Some(d) => ok(d), None => Resposta::erro(404, "sessão não encontrada") };
    }
    nao_encontrado()
}

// Abre um relatório numa aba nova: HTML gerado pela IA abre isolado (sandbox, sem a origem do painel)
fn serve_arquivo(id: &str) -> Resposta {
    let caminho = NUCLEO.lock().l.arquivos_abriveis.get(id).cloned();
    let Some(caminho) = caminho.filter(|c| std::path::Path::new(c).is_file()) else { return Resposta::erro(404, "Arquivo não encontrado (pode ter sido movido ou apagado).") };
    let ext = crate::editor::extensao(&caminho);
    let base = [("Cache-Control", "no-store"), ("X-Content-Type-Options", "nosniff"), ("Content-Security-Policy", "sandbox allow-scripts allow-popups allow-modals allow-downloads")];
    if ext == ".md" {
        let texto = std::fs::read_to_string(&caminho).unwrap_or_default().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let html = format!("<!doctype html><meta charset=\"utf-8\"><title>{}</title>\n            <style>body{{font:15px/1.6 \"Segoe UI\",system-ui,sans-serif;max-width:900px;margin:32px auto;padding:0 20px;color:#1f2a37}}\n            pre{{white-space:pre-wrap;font:inherit}}@media(prefers-color-scheme:dark){{body{{background:#171c23;color:#e3e8ee}}}}</style>\n            <pre>{}</pre>", basename(&caminho), texto);
        return Resposta::bytes(200, "text/html; charset=utf-8", html.into_bytes(), &base);
    }
    let tipo = match ext.as_str() { ".html" | ".htm" => Some("text/html; charset=utf-8"), ".pdf" => Some("application/pdf"), ".csv" | ".tsv" | ".txt" | ".json" => Some("text/plain; charset=utf-8"), ".png" => Some("image/png"), ".jpg" | ".jpeg" => Some("image/jpeg"), ".gif" => Some("image/gif"), ".webp" => Some("image/webp"), ".svg" => Some("image/svg+xml"), _ => None };
    let Ok(b) = std::fs::read(&caminho) else { return Resposta::erro(404, "Arquivo não encontrado (pode ter sido movido ou apagado).") };
    let mut r = Resposta::bytes(200, tipo.unwrap_or("application/octet-stream"), b, &base);
    if tipo.is_none() { r = r.com("Content-Disposition", &format!("attachment; filename=\"{}\"", basename(&caminho).replace('"', ""))); }
    r
}
