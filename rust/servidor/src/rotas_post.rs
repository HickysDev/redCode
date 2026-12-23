// POSTs da rotaChat (server.js 2850–3375): o corpo já veio lido e conferido
use crate::http::*;
use crate::js::*;
use crate::nucleo::{self, NUCLEO};
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use regex::Regex;
use serde_json::{json, Value as V};

const CORES_GRUPO: &[&str] = &["voce", "atencao", "ok", "agente", "modelo", "erro"];
const ICONES_GRUPO: &[&str] = &["", "📁", "⭐", "🔥", "🐛", "🚀", "💡", "🧪", "📊", "💰", "🛠️", "📦", "🧾", "🎯", "🔒", "📝"];
fn cor_valida(c: &V) -> bool { static HEX: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^#[0-9a-f]{6}$").unwrap()); let t = s(c); CORES_GRUPO.contains(&t.as_str()) || HEX.is_match(&t) }
fn pasta_conhecida(cwd: &str) -> bool { nucleo::pasta_conhecida(&mut NUCLEO.lock(), cwd) }
static VOZ: Lazy<Mutex<Option<u32>>> = Lazy::new(Default::default);
static ESPACO: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s+").unwrap());
fn nome_limpo(v: &V, max: usize) -> String { fatia(ESPACO.replace_all(&s(v), " ").trim(), max) }
fn arr_str(v: &V) -> Vec<String> { v.as_array().map(|a| a.iter().map(s).collect()).unwrap_or_default() }

pub fn trata(c: &str, corpo: &V) -> Resposta {
    match c {
        "/api/agendamentos" => {
            let mut d = nucleo::le_dados();
            let todos = d["agendamentos"].as_array().cloned().unwrap_or_default();
            let outros: Vec<V> = todos.iter().filter(|a| !crate::automacao::do_perfil(a)).cloned().collect();
            let meus_antes: Vec<V> = todos.iter().filter(|a| crate::automacao::do_perfil(a)).cloned().collect();
            match crate::automacao::valida_agendamentos(&corpo["lista"], &meus_antes) {
                Ok(meus) => { let mut t = outros; t.extend(meus.clone()); set(&mut d, "agendamentos", V::Array(t)); nucleo::grava_dados(&d); ok(V::Array(meus)) }
                Err(e) => Resposta::erro(400, &e),
            }
        }
        "/api/agendamentos/rodar" => match crate::automacao::roda_agendada(&s(&corpo["id"])) { Ok(v) => ok(v), Err(e) => Resposta::erro(409, &e) },
        "/api/fila" => {
            let r: Result<V, String> = (|| {
                let mut d = nucleo::le_dados();
                let mut fila = d["fila"].as_array().cloned().unwrap_or_default();
                match gs(corpo, &["acao"]).as_str() {
                    "adicionar" => {
                        if fila.iter().filter(|i| gs(i, &["status"]) == "esperando").count() >= 50 { return Err("A fila já tem 50 pedidos esperando.".into()); }
                        let pd = crate::automacao::valida_pedido(&corpo["pedido"])?;
                        let mut item = json!({ "id": hex_aleatorio(6) });
                        for (k, v) in pd.as_object().unwrap() { set(&mut item, k, v.clone()); }
                        set(&mut item, "status", json!("esperando")); set(&mut item, "criado", json!(iso_agora())); set(&mut item, "perfil", json!(crate::perfis::perfil_em_uso()));
                        fila.push(item);
                    }
                    "remover" => { let id = s(&corpo["id"]); fila.retain(|i| !(s(&i["id"]) == id && gs(i, &["status"]) != "rodando" && crate::automacao::do_perfil(i))); }
                    "limpar" => fila.retain(|i| gs(i, &["status"]) == "esperando" || gs(i, &["status"]) == "rodando" || !crate::automacao::do_perfil(i)),
                    "pausar" => set(&mut d, "filaPausada", V::Bool(tru(&corpo["pausada"]))),
                    _ => return Err("ação inválida".into()),
                }
                set(&mut d, "fila", V::Array(fila.clone()));
                nucleo::grava_dados(&d);
                std::thread::spawn(|| { std::thread::sleep(std::time::Duration::from_millis(500)); crate::automacao::ciclo(); });
                Ok(json!({ "fila": fila.iter().filter(|i| crate::automacao::do_perfil(i)).collect::<Vec<_>>(), "filaPausada": tru(&d["filaPausada"]) }))
            })();
            match r { Ok(v) => ok(v), Err(e) => Resposta::erro(400, &e) }
        }
        "/api/trello" => {
            if !chave_valida(&corpo["chave"]) { return Resposta::erro(400, "conversa inválida"); }
            match crate::integracoes::valida_trello(&corpo["url"]) {
                Ok(link) => {
                    let mut d = nucleo::le_dados();
                    let t = obj_em(&mut d, "trello");
                    match &link { Some(l) => { t.insert(s(&corpo["chave"]), json!(l)); } None => { t.shift_remove(&s(&corpo["chave"])); } }
                    nucleo::grava_dados(&d);
                    ok(json!({ "ok": true, "url": link }))
                }
                Err(e) => Resposta::erro(400, &e),
            }
        }
        "/api/modelos-pedido" => match crate::alem::valida_modelos(&corpo["modelos"]) {
            Ok(m) => { let mut d = nucleo::le_dados(); set(&mut d, "modelosPedido", m.clone()); nucleo::grava_dados(&d); ok(m) }
            Err(e) => Resposta::erro(400, &e),
        },
        "/api/worktree/criar" | "/api/worktree/remover" => {
            let cwd = gs(corpo, &["cwd"]);
            if !pasta_conhecida(&cwd) { return Resposta::erro(403, "Pasta de projeto desconhecida."); }
            if c == "/api/worktree/criar" { return match crate::worktrees::criar(&cwd, &{ let n = gs(corpo, &["nome"]); if n.is_empty() { "conversa".into() } else { n } }) { Ok(v) => ok(v), Err(e) => Resposta::erro(400, &e) }; }
            let alvo = resolve(".", &gs(corpo, &["caminho"])).to_lowercase();
            if crate::chat::estado().iter().any(|x| gt(x, &["vivo"]) && gt(x, &["cwd"]) && resolve(".", &gs(x, &["cwd"])).to_lowercase() == alvo) {
                return Resposta::erro(409, "Há uma conversa aberta no painel usando este worktree. Feche-a (ou espere ela ficar parada uns minutos) antes de remover.");
            }
            if crate::terminal::pastas_abertas().iter().any(|p| { let r = resolve(".", p).to_lowercase(); r == alvo || r.starts_with(&format!("{}\\", alvo)) }) {
                return Resposta::erro(409, "Há um terminal do painel aberto dentro deste worktree. Feche-o (digite exit) antes de remover.");
            }
            match crate::worktrees::remover(&cwd, &gs(corpo, &["caminho"])) { Ok(v) => ok(v), Err(e) => Resposta::erro(400, &e) }
        }
        // A formatação passou para a própria página (prettier e sql-formatter rodam no navegador)
        "/api/editor/formatar" => Resposta::json(410, &json!({ "erro": "A formatação agora roda na página.", "formatarNaPagina": true })),
        "/api/editor/salvar" => {
            let cwd = gs(corpo, &["cwd"]);
            if !pasta_conhecida(&cwd) { return Resposta::erro(403, "Pasta de projeto desconhecida."); }
            if !corpo["conteudo"].is_string() || s(&corpo["conteudo"]).chars().count() as f64 > 6e6 { return Resposta::erro(400, "Conteúdo inválido."); }
            match crate::editor::salvar(&cwd, corpo) {
                Ok(mut r) => { let d = crate::editor::diagnosticos(&cwd, &gs(corpo, &["caminho"])).unwrap_or(json!({ "verificado": false, "erros": [] })); set(&mut r, "diagnosticos", d); ok(r) }
                Err(e) => Resposta::erro(e.status, &e.msg),
            }
        }
        "/api/plugins" => {
            if crate::plugins::em_andamento() { return Resposta::erro(409, "Há uma operação de plugin em andamento. Espere terminar."); }
            match crate::conversas::grava_plugin(&s(&corpo["nome"]), tru(&corpo["ligado"])) {
                Ok(b) => ok(json!({ "ok": true, "backup": b, "plugins": crate::conversas::le_plugins().unwrap_or(json!([])), "aviso": "Vale para as conversas abertas a partir de agora." })),
                Err(e) => Resposta::erro(400, &e),
            }
        }
        "/api/mcp/acao" => {
            let acao = gs(corpo, &["acao"]);
            if !["reconectar", "ligar", "desligar"].contains(&acao.as_str()) { return Resposta::erro(400, "ação inválida"); }
            match crate::chat_processo::acao_mcp(&s(&corpo["sessao"]), &s(&corpo["servidor"]), &acao) { Ok(v) => ok(v), Err(e) => Resposta::erro(409, &e) }
        }
        "/api/chat/voltar" | "/api/chat/ramificar" => voltar_ou_ramificar(c, corpo),
        "/api/agentes" => {
            let projetos = crate::projetos::lista_projetos(&mut NUCLEO.lock());
            if let Err(e) = crate::agentes::acao_agente(corpo, &projetos) { return Resposta::erro(400, &e.0); }
            let cwd = gs(corpo, &["cwd"]);
            let cwd = if !cwd.is_empty() && pasta_conhecida(&cwd) { cwd } else { String::new() };
            ok(crate::projetos::regras_e_agentes(&mut NUCLEO.lock(), &cwd))
        }
        "/api/pastas" => {
            let mut d = nucleo::le_dados();
            let mut lista = arr_str(&d["pastasExtras"]);
            static ASPAS: Lazy<Regex> = Lazy::new(|| Regex::new(r#"^"|"$"#).unwrap());
            let bruto = gs(corpo, &["pasta"]);
            let limpo = ASPAS.replace_all(bruto.trim(), "").to_string();
            let pasta = resolve(".", if limpo.is_empty() { "." } else { &limpo });
            if gs(corpo, &["acao"]) == "remover" {
                lista.retain(|p| p.to_lowercase() != pasta.to_lowercase());
                set(&mut d, "pastasExtras", json!(lista)); nucleo::grava_dados(&d);
                return ok(json!({ "ok": true, "pastasExtras": lista }));
            }
            if gs(corpo, &["acao"]) != "adicionar" || bruto.trim().is_empty() { return Resposta::erro(400, "Pedido inválido."); }
            let Ok(m) = std::fs::metadata(&pasta) else { return Resposta::erro(400, "Pasta não encontrada.") };
            if !m.is_dir() { return Resposta::erro(400, "Isso não é uma pasta."); }
            if crate::chat::eh_chat(&pasta) { return Resposta::erro(400, "A pasta das conversas de Chat não entra na lista."); }
            if !lista.iter().any(|p| p.to_lowercase() == pasta.to_lowercase()) { lista.push(pasta); }
            set(&mut d, "pastasExtras", json!(lista)); nucleo::grava_dados(&d);
            ok(json!({ "ok": true, "pastasExtras": lista }))
        }
        "/api/navegador" => {
            if !["padrao", "edge", "chrome", "firefox"].contains(&gs(corpo, &["navegador"]).as_str()) { return Resposta::erro(400, "Navegador inválido."); }
            let mut d = nucleo::le_dados(); set(&mut d, "navegador", corpo["navegador"].clone()); nucleo::grava_dados(&d);
            ok(json!({ "ok": true }))
        }
        "/api/disco" => match crate::disco::acao(corpo) { Ok(v) => ok(v), Err(e) => Resposta::erro(400, &e) },
        "/api/economia" => match crate::conversas::grava_economia(tru(&corpo["ligada"])) { Ok(_) => ok(json!({ "ok": true, "economia": crate::conversas::le_economia() })), Err(e) => Resposta::erro(500, &format!("Não deu para gravar o settings.json: {}", e)) },
        "/api/chat/modo" => {
            if !crate::chat_processo::MODOS.contains(&gs(corpo, &["modo"]).as_str()) { return Resposta::erro(400, "modo inválido"); }
            match crate::chat_processo::troca_modo(&s(&corpo["chave"]), &gs(corpo, &["modo"])) { Ok(true) => ok(json!({ "ok": true })), Ok(false) => ok(json!({ "ok": true, "proxima": true })), Err(e) => Resposta::erro(409, &e) }
        }
        "/api/chat/enviar" => enviar(corpo),
        "/api/chat/cancelar-comentario" => {
            if !gt(corpo, &["sessao"]) || !sem_barra(&s(&corpo["sessao"])) { return Resposta::erro(400, "sessão inválida"); }
            ok(json!({ "cancelado": crate::chat_processo::cancela_comentario(&s(&corpo["sessao"]), &s(&corpo["id"])) }))
        }
        "/api/conversa/conta" => {
            let (pj, ss) = (s(&corpo["projeto"]), s(&corpo["sessao"]));
            if pj.is_empty() || ss.is_empty() || !sem_barra(&format!("{}{}", pj, ss)) { return Resposta::erro(400, "sessão inválida"); }
            let Some((_, raiz)) = nucleo::arquivo_da_sessao(&pj, &ss) else { return Resposta::erro(404, "Conversa não encontrada.") };
            let git = s(&corpo["git"]);
            if !crate::perfis::ID.is_match(&git) || !crate::perfis::existe_identidade(&git) { return Resposta::erro(400, "Identidade do Git inválida."); }
            let mut d = nucleo::le_dados();
            let k = nucleo::chave_conversa(&pj, &ss);
            let atual = d["porConversa"].get(&k).cloned().unwrap_or(obj());
            let conta = if gt(&atual, &["claude"]) { gs(&atual, &["claude"]) } else {
                let mut ids = vec!["padrao".to_string()];
                ids.extend(crate::perfis::le_ou_vazio()["contasClaude"].as_array().map(|a| a.iter().map(|c| s(&c["id"])).collect::<Vec<_>>()).unwrap_or_default());
                ids.into_iter().find(|id| resolve(".", &crate::perfis::raiz_da_conta(id)).to_lowercase() == resolve(".", &raiz).to_lowercase()).unwrap_or_else(|| "padrao".into())
            };
            let mut e = json!({ "claude": conta, "git": git, "projeto": pj, "sessao": ss });
            if tru(&atual["historicoContas"]) { set(&mut e, "historicoContas", atual["historicoContas"].clone()); }
            obj_em(&mut d, "porConversa").insert(k, e);
            nucleo::grava_dados(&d);
            let viva = crate::chat_processo::viva_na_sessao(&ss);
            let depois = viva.map(|v| ["rodando", "parando"].contains(&gs(&v, &["status"]).as_str()) || n(&v["tarefasBg"]) > 0.0).unwrap_or(false);
            ok(json!({ "ok": true, "aplicaDepois": depois }))
        }
        "/api/remotos" => {
            let mut d = nucleo::le_dados();
            let lista = crate::remoto::lista(&d);
            let r: Result<V, String> = (|| match gs(corpo, &["acao"]).as_str() {
                "salvar" => {
                    let mut sv = corpo.get("servidor").cloned().filter(|x| x.is_object()).unwrap_or(obj());
                    if !gt(&sv, &["id"]) { set(&mut sv, "id", json!(format!("s{}", base36(agora_ms() as u64)))); }
                    let novo = crate::remoto::valida(&sv)?;
                    let mut t: Vec<V> = lista.iter().filter(|r| r["id"] != novo["id"]).cloned().collect(); t.push(novo.clone());
                    set(&mut d, "servidores", V::Array(t.clone())); nucleo::grava_dados(&d);
                    Ok(json!({ "ok": true, "servidores": t, "id": novo["id"] }))
                }
                "remover" => {
                    let id = s(&corpo["id"]);
                    let t: Vec<V> = lista.into_iter().filter(|r| s(&r["id"]) != id).collect();
                    set(&mut d, "servidores", V::Array(t.clone())); nucleo::grava_dados(&d);
                    Ok(json!({ "ok": true, "servidores": t }))
                }
                "preparar" => {
                    let id = s(&corpo["id"]);
                    let Some(alvo) = lista.into_iter().find(|r| s(&r["id"]) == id) else { return Err("404".into()) };
                    let r = crate::remoto::preparar(&alvo, &s(&corpo["senha"]), &s(&corpo["fingerprint"]), &|_| {})?;
                    if gt(&r, &["ok"]) { nucleo::espelha_remotos(&mut NUCLEO.lock(), &[alvo], 0.0); }
                    Ok(r)
                }
                _ => Err("Ação inválida.".into()),
            })();
            match r { Ok(v) => ok(v), Err(e) if e == "404" => Resposta::erro(404, "Servidor não encontrado."), Err(e) => Resposta::erro(400, &e) }
        }
        "/api/conversa/mover-conta" => {
            let git = corpo.get("git").filter(|g| !g.is_null()).map(s);
            let (st, e) = crate::conversas::move_conta_da_conversa(&s(&corpo["projeto"]), &s(&corpo["sessao"]), &s(&corpo["claude"]), git.as_deref(), None);
            if st == 200 { ok(json!({ "ok": true })) } else { Resposta::erro(st, &e.unwrap_or_default()) }
        }
        "/api/perfis" => crate::perfis_acoes::rota_acao(corpo),
        "/api/reiniciar" => {
            crate::reinicio::pedido_de_codigo();
            crate::reinicio::agenda(gt(corpo, &["encerrar"]) && corpo["encerrar"] == V::Bool(true));
            ok(json!({ "ok": true, "reinicioAgendado": crate::reinicio::agendado() }))
        }
        "/api/chat/fechar-ociosas" => { let m = if corpo["minutos"].is_number() { n(&corpo["minutos"]) } else { 20.0 }; ok(json!({ "fechadas": crate::chat_processo::fecha_ociosas(m) })) }
        "/api/renomear" => {
            if !chave_valida(&corpo["chave"]) { return Resposta::erro(400, "conversa inválida"); }
            let mut d = nucleo::le_dados();
            let nome = nome_limpo(&corpo["nome"], 120);
            let nomes = obj_em(&mut d, "nomes");
            if nome.is_empty() { nomes.shift_remove(&s(&corpo["chave"])); } else { nomes.insert(s(&corpo["chave"]), json!(nome)); }
            nucleo::grava_dados(&d);
            ok(json!({ "nome": nome }))
        }
        "/api/arquivar" => {
            if !chave_valida(&corpo["chave"]) { return Resposta::erro(400, "conversa inválida"); }
            let chave = s(&corpo["chave"]);
            let mut d = nucleo::le_dados();
            let mut arq = arr_str(&d["arquivadas"]);
            let ja = arq.contains(&chave);
            if ja { arq.retain(|a| *a != chave); } else { arq.push(chave.clone()); }
            set(&mut d, "arquivadas", json!(arq));
            let des = obj_em(&mut d, "desarquivadasEm");
            if ja { des.insert(chave, num(agora_ms())); } else { des.shift_remove(&chave); }
            nucleo::grava_dados(&d);
            ok(json!({ "arquivada": !ja }))
        }
        "/api/arquivar-auto" => {
            let dias = n(&corpo["dias"]);
            if ![0.0, 1.0, 2.0, 3.0, 5.0].contains(&dias) || !corpo["dias"].is_number() && !corpo["dias"].is_string() { return Resposta::erro(400, "Prazo inválido."); }
            let mut d = nucleo::le_dados(); set(&mut d, "arquivarDias", num(dias)); nucleo::grava_dados(&d);
            ok(json!({ "ok": true, "arquivadas": crate::manutencao::arquiva_paradas() }))
        }
        "/api/favorito" => {
            if !chave_valida(&corpo["chave"]) { return Resposta::erro(400, "conversa inválida"); }
            let chave = s(&corpo["chave"]);
            let mut d = nucleo::le_dados();
            let mut f = arr_str(&d["favoritos"]);
            let ja = f.contains(&chave);
            if ja { f.retain(|a| *a != chave); } else { f.push(chave); }
            set(&mut d, "favoritos", json!(f)); nucleo::grava_dados(&d);
            ok(json!({ "favorita": !ja }))
        }
        "/api/grupos" => grupos(corpo),
        "/api/terminal/externo" => {
            static ARQ: Lazy<Regex> = Lazy::new(|| Regex::new(r#"^[A-Za-z]:\\[^'"`$;&|<>\r\n*?]+$"#).unwrap());
            let pasta = s(&corpo["pasta"]);
            let shell = { let sh = gs(corpo, &["shell"]); if ["powershell", "cmd", "gitbash"].contains(&sh.as_str()) { sh } else { "powershell".into() } };
            let arquivo = s(&corpo["arquivo"]);
            if !arquivo.is_empty() { if !ARQ.is_match(&arquivo) || !std::path::Path::new(&arquivo).exists() { return Resposta::erro(400, "Arquivo inválido ou não existe mais."); } }
            else if pasta.is_empty() || !std::path::Path::new(&pasta).is_dir() { return Resposta::erro(400, "Pasta não encontrada."); }
            match crate::terminal::abre_externo(&pasta, &shell, &arquivo) { Ok(_) => ok(json!({ "ok": true })), Err(e) => Resposta::erro(500, &e) }
        }
        "/api/voz" => voz(corpo),
        "/api/chat/responder" => if crate::chat_processo::responder(&s(&corpo["id"]), corpo) { ok(json!({ "ok": true })) } else { Resposta::erro(404, "Este pedido já foi respondido ou expirou.") },
        "/api/chat/parar" => if crate::chat_processo::parar(&s(&corpo["chave"])) { ok(json!({ "ok": true })) } else { Resposta::erro(404, "Nada rodando para parar.") },
        "/api/auth/entrar" => match crate::login::entrar(&gs(corpo, &["tipo"])) { Ok(v) => ok(v), Err((st, m)) => Resposta::erro(st, &m) },
        "/api/auth/codigo" => match crate::login::codigo(&s(&corpo["codigo"])) { Ok(v) => ok(v), Err((st, m)) => Resposta::erro(st, &m) },
        "/api/plugins/acao" => {
            let alvo = &corpo["alvo"];
            let aceitar = &corpo["aceitarComando"];
            let r = match gs(corpo, &["acao"]).as_str() {
                "instalar" => crate::plugins::instalar(alvo, aceitar), "atualizar" => crate::plugins::atualizar(alvo, aceitar), "desinstalar" => crate::plugins::desinstalar(alvo),
                "mercado-adicionar" => crate::plugins::mercado_adicionar(alvo), "mercado-remover" => crate::plugins::mercado_remover(alvo),
                _ => return Resposta::erro(400, "ação inválida"),
            };
            match r { Ok(v) => ok(v), Err((st, m)) => Resposta::erro(st, &m) }
        }
        "/api/auth/cancelar" => ok(json!({ "cancelado": crate::login::cancelar() })),
        "/api/chat/parar-tarefa" => if crate::chat_processo::parar_tarefa(&s(&corpo["chave"]), &s(&corpo["id"])) { ok(json!({ "ok": true })) } else { Resposta::erro(404, "Esta tarefa já terminou.") },
        _ => nao_encontrado(),
    }
}
pub fn base36(mut x: u64) -> String { let d = b"0123456789abcdefghijklmnopqrstuvwxyz"; let mut v = vec![]; if x == 0 { return "0".into(); } while x > 0 { v.push(d[(x % 36) as usize]); x /= 36; } v.reverse(); String::from_utf8(v).unwrap() }

fn voltar_ou_ramificar(c: &str, corpo: &V) -> Resposta {
    static UUID: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^[0-9a-f-]{36}$").unwrap());
    let detalhe = crate::conversas::sessao_do_corpo(&mut NUCLEO.lock(), corpo);
    let Some(detalhe) = detalhe else { return Resposta::erro(404, "Sessão não encontrada.") };
    if !UUID.is_match(&s(&corpo["uuid"])) { return Resposta::erro(400, "mensagem inválida"); }
    let (pj, ss, cwd) = (s(&corpo["projeto"]), s(&corpo["sessao"]), gs(&detalhe, &["cwd"]));
    let ent = nucleo::entrada_da_conversa(&pj, &ss);
    let env = if tru(&ent) { match crate::perfis::env_da_conversa(&ent) { Ok(e) => Some(e), Err(e) => return Resposta::erro(409, &e.msg) } } else { None };
    if c == "/api/chat/ramificar" {
        return match crate::chat_processo::ramificar(&ss, &cwd, &s(&corpo["uuid"]), env) {
            Ok(r) => {
                let nova = s(&r["sessionId"]);
                let mut d = nucleo::le_dados();
                obj_em(&mut d, "vinculos").insert(format!("{}/{}", pj, nova), json!(format!("{}/{}", pj, ss)));
                if tru(&ent) { let mut e = ent.clone(); set(&mut e, "projeto", json!(pj)); set(&mut e, "sessao", json!(nova)); obj_em(&mut d, "porConversa").insert(nucleo::chave_conversa(&pj, &nova), e); }
                nucleo::grava_dados(&d);
                ok(json!({ "ok": true, "chave": format!("{}/{}", pj, nova) }))
            }
            Err(e) => Resposta::erro(500, &e),
        };
    }
    if let Some(t) = crate::conversas::trava_da_sessao(&detalhe, &ss) { if !tru(&corpo["simular"]) { return Resposta::erro(409, &t); } }
    match crate::chat_processo::voltar_arquivos(&ss, &cwd, &s(&corpo["uuid"]), tru(&corpo["simular"]), env) { Ok(v) => ok(v), Err(e) => Resposta::erro(500, &e) }
}

fn enviar(corpo: &V) -> Resposta {
    static IMG: Lazy<Regex> = Lazy::new(|| Regex::new(r"^image/(png|jpeg|gif|webp)$").unwrap());
    let texto = gs(corpo, &["texto"]).trim().to_string();
    if texto.is_empty() { return Resposta::erro(400, "Escreva uma mensagem."); }
    let sessao = if gt(corpo, &["sessao"]) { Some(s(&corpo["sessao"])) } else { None };
    let projeto = s(&corpo["projeto"]);
    let mut cwd = gs(corpo, &["cwd"]);
    if sessao.is_none() && gs(corpo, &["tipo"]) == "chat" { let _ = std::fs::create_dir_all(crate::config::chat_dir()); cwd = crate::config::chat_dir(); }
    let limpar = sessao.is_none() && tru(&corpo["limpar"]);
    let (mut pj_origem, mut ss_origem) = (String::new(), String::new());
    if limpar {
        if !chave_valida(&corpo["origem"]) { return Resposta::erro(400, "conversa inválida"); }
        let o = s(&corpo["origem"]); let (a, b) = o.split_once('/').unwrap(); pj_origem = a.into(); ss_origem = b.into();
        let Some(d) = nucleo::detalhe_sessao(&mut NUCLEO.lock(), &pj_origem, &ss_origem) else { return Resposta::erro(404, "Sessão não encontrada.") };
        if crate::chat_processo::rodando_na_sessao(&ss_origem).is_some() || gt(&d, &["agentesRodando"]) || (crate::chat_processo::viva_na_sessao(&ss_origem).is_none() && gt(&d, &["ativa"])) {
            return Resposta::erro(409, "A conversa está trabalhando. Espere ela terminar (ou pare) antes de limpar o contexto.");
        }
        cwd = gs(&d, &["cwd"]);
    }
    if let Some(sid) = &sessao {
        if !sem_barra(&format!("{}{}", crate::transcript::js_str(&corpo["projeto"]), sid)) { return Resposta::erro(400, "sessão inválida"); }
        let Some(d) = nucleo::detalhe_sessao(&mut NUCLEO.lock(), &projeto, sid) else { return Resposta::erro(404, "Sessão não encontrada.") };
        let viva = crate::chat_processo::viva_na_sessao(sid);
        if viva.is_none() && tru(&d["pergunta"]) && !(tru(&corpo["assumirPergunta"]) && !gt(&d, &["ativa"])) {
            return Resposta::erro(409, "Esta conversa fez uma pergunta em outro lugar (provavelmente no VS Code). Responda lá antes de escrever aqui.");
        }
        if viva.is_none() && gt(&d, &["ativa"]) {
            return Resposta::erro(409, if gt(&d, &["agentesRodando"]) && gt(&d, &["fimTurno"]) { "Esta conversa tem um agente rodando em segundo plano e vai continuar sozinha quando ele terminar. Espere para escrever aqui." } else { "Esta conversa está trabalhando agora em outro lugar (provavelmente no VS Code). Espere ela terminar para escrever aqui." });
        }
        cwd = gs(&d, &["cwd"]);
    }
    // Servidor remoto da conversa
    let entrada_remota = if let Some(sid) = &sessao { nucleo::entrada_da_conversa(&projeto, sid) } else if limpar { nucleo::entrada_da_conversa(&pj_origem, &ss_origem) } else { V::Null };
    let id_remoto = if sessao.is_some() || limpar {
        let r = gs(&entrada_remota, &["remoto"]);
        if !r.is_empty() { r } else { let alvo = sessao.clone().unwrap_or(ss_origem.clone()); nucleo::lista_sessoes(&mut NUCLEO.lock(), false, false).into_iter().find(|x| gs(x, &["id"]) == alvo && gt(x, &["remoto"])).map(|x| gs(&x, &["remoto"])).unwrap_or_default() }
    } else { gs(corpo, &["remoto"]) };
    let servidor = if id_remoto.is_empty() { None } else { crate::remoto::lista(&nucleo::le_dados()).into_iter().find(|r| s(&r["id"]) == id_remoto) };
    if !id_remoto.is_empty() && servidor.is_none() { return Resposta::erro(400, "Servidor remoto não encontrado. Confira em Configurações › Servidores remotos."); }
    let anexos = corpo.get("anexos").cloned().filter(|a| a.is_array()).unwrap_or(json!([]));
    if let Some(sv) = servidor {
        if !crate::remoto::tem_chave() { return Resposta::erro(409, "Prepare o servidor primeiro (Configurações › Servidores remotos)."); }
        if sessao.is_none() && !limpar { cwd = if gt(corpo, &["cwdRemoto"]) { gs(corpo, &["cwdRemoto"]) } else { gs(&sv, &["pastaPadrao"]) }; }
        if !crate::remoto::pasta_remota_valida(&cwd) { return Resposta::erro(400, "Pasta remota inválida (caminho absoluto, sem espaços)."); }
        if gs(corpo, &["modo"]) == "bypassPermissions" && gs(&sv, &["usuario"]) == "root" { return Resposta::erro(400, "No servidor como root o Claude Code não aceita \"Sem permissões\" (regra de segurança dele). Escolha outro modo."); }
        if anexos.as_array().unwrap().iter().any(|a| !IMG.is_match(&gs(a, &["tipo"]))) { return Resposta::erro(400, "Numa conversa no servidor só dá para anexar imagens. Cole o texto do arquivo na mensagem."); }
        let (imagens, _) = nucleo::prepara_anexos(&anexos);
        let origem = if sessao.is_none() && chave_valida(&corpo["origem"]) { Some(s(&corpo["origem"])) } else { None };
        if limpar { crate::chat_processo::fecha_sessao(&ss_origem); }
        let id_sv = gs(&sv, &["id"]);
        let ao_criar: Option<crate::chat_processo::AoCriar> = if sessao.is_some() { None } else {
            let id_sv = id_sv.clone();
            Some(Box::new(move |projeto: String, sid: String| {
                let mut d = nucleo::le_dados();
                obj_em(&mut d, "porConversa").insert(nucleo::chave_conversa(&projeto, &sid), json!({ "remoto": id_sv, "projeto": projeto, "sessao": sid }));
                if let Some(o) = origem { obj_em(&mut d, "vinculos").insert(format!("{}/{}", projeto, sid), json!(o)); }
                nucleo::grava_dados(&d);
            }))
        };
        return match crate::chat_processo::enviar(crate::chat_processo::Envio { cwd, sessao, texto, modelo: gs(corpo, &["modelo"]), esforco: gs(corpo, &["esforco"]), modo: gs(corpo, &["modo"]), imagens, env: None, assinatura: format!("remoto:{}", id_sv), remoto: Some(sv), ao_criar }) {
            Ok(r) => ok(json!({ "chave": r["chave"], "projeto": r["projeto"] })),
            Err(e) => Resposta::erro(500, &e),
        };
    }
    if cwd.is_empty() || !std::path::Path::new(&cwd).exists() { return Resposta::erro(400, "Pasta do projeto não encontrada."); }
    let origem = if sessao.is_none() && chave_valida(&corpo["origem"]) { Some(s(&corpo["origem"])) } else { None };
    let mut entrada = V::Null;
    if let Some(sid) = &sessao { entrada = nucleo::entrada_da_conversa(&projeto, sid); }
    else if limpar { let o = nucleo::entrada_da_conversa(&pj_origem, &ss_origem); if tru(&o) { entrada = json!({ "claude": o["claude"], "git": o["git"] }); } }
    else if gt(corpo, &["claude"]) || gt(corpo, &["git"]) {
        let (pc, pg) = crate::perfis_acoes::ids_do_perfil_em_uso();
        let cl = if gt(corpo, &["claude"]) { gs(corpo, &["claude"]) } else { pc };
        let gi = if gt(corpo, &["git"]) { gs(corpo, &["git"]) } else { pg };
        if !crate::perfis::ID.is_match(&cl) || !crate::perfis::existe_conta(&cl) { return Resposta::erro(400, "Conta do Claude inválida."); }
        if !crate::perfis::ID.is_match(&gi) || !crate::perfis::existe_identidade(&gi) { return Resposta::erro(400, "Identidade do Git inválida."); }
        entrada = json!({ "claude": cl, "git": gi });
    }
    // Conta reserva: a conversa com a conta sem limite vai para a reserva (e volta quando o limite volta)
    if let Some(sid) = &sessao {
        if crate::chat_processo::rodando_na_sessao(sid).is_none() {
            let atual = crate::conversas::conta_da_conversa(&projeto, sid);
            let original = gs(&entrada, &["contaOriginal"]);
            let alvo = crate::conversas::conta_com_limite(&atual, &original);
            if alvo != atual {
                let (st, _) = crate::conversas::move_conta_da_conversa(&projeto, sid, &alvo, None, if alvo == original { None } else { Some(&atual) });
                if st == 200 { entrada = nucleo::entrada_da_conversa(&projeto, sid); }
            }
        }
    } else if !limpar {
        let (pc, pg) = crate::perfis_acoes::ids_do_perfil_em_uso();
        let base = if tru(&entrada) { gs(&entrada, &["claude"]) } else { pc };
        let alvo = crate::conversas::conta_com_limite(&base, "");
        if alvo != base { entrada = json!({ "claude": alvo, "git": if tru(&entrada) { entrada["git"].clone() } else { json!(pg) }, "contaOriginal": base }); }
    }
    let env = if tru(&entrada) { match crate::perfis::env_da_conversa(&entrada) { Ok(e) => Some(e), Err(e) => return Resposta::erro(409, &e.msg) } } else { None };
    let nova_com_entrada = tru(&entrada) && sessao.is_none();
    let ao_criar: Option<crate::chat_processo::AoCriar> = if origem.is_some() || nova_com_entrada {
        let (origem, entrada2, nome_corpo) = (origem.clone(), entrada.clone(), corpo["nome"].clone());
        Some(Box::new(move |projeto: String, sid: String| {
            let mut d = nucleo::le_dados();
            let nova = format!("{}/{}", projeto, sid);
            if let Some(o) = &origem { obj_em(&mut d, "vinculos").insert(nova.clone(), json!(o)); }
            if limpar { if let Some(o) = &origem {
                obj_em(&mut d, "vinculosClear").insert(nova.clone(), V::Bool(true));
                let nome = { let n = nome_limpo(&nome_corpo, 120); if n.is_empty() { nome_limpo(&d["nomes"][o.as_str()], 120) } else { n } };
                if !nome.is_empty() { obj_em(&mut d, "nomes").insert(nova.clone(), json!(nome)); }
                let fav = arr_str(&d["favoritos"]);
                if fav.contains(o) && !fav.contains(&nova) { arr_em(&mut d, "favoritos").push(json!(nova)); }
            } }
            if nova_com_entrada { let mut e = entrada2.clone(); set(&mut e, "projeto", json!(projeto)); set(&mut e, "sessao", json!(sid)); obj_em(&mut d, "porConversa").insert(nucleo::chave_conversa(&projeto, &sid), e); }
            nucleo::grava_dados(&d);
        }))
    } else { None };
    if crate::chat::eh_chat(&cwd) && anexos.as_array().unwrap().iter().any(|a| !IMG.is_match(&gs(a, &["tipo"]))) {
        return Resposta::erro(400, "Na conversa de Chat só dá para anexar imagens. Cole o texto do arquivo na mensagem ou use o modo Código.");
    }
    let (imagens, extra) = nucleo::prepara_anexos(&anexos);
    if limpar { crate::chat_processo::fecha_sessao(&ss_origem); }
    let tem_sessao = sessao.is_some();
    match crate::chat_processo::enviar(crate::chat_processo::Envio { cwd, sessao, texto: texto + &extra, modelo: gs(corpo, &["modelo"]), esforco: gs(corpo, &["esforco"]), modo: gs(corpo, &["modo"]), imagens, env, assinatura: nucleo::assinatura_de(&entrada), remoto: None, ao_criar }) {
        Ok(r) => { let mut v = json!({ "chave": r["chave"], "projeto": r["projeto"] }); if tem_sessao && !r["comentarioId"].is_null() { set(&mut v, "comentarioId", r["comentarioId"].clone()); } ok(v) }
        Err(e) => Resposta::erro(500, &e),
    }
}

fn grupos(corpo: &V) -> Resposta {
    let mut d = nucleo::le_dados();
    let mut grupos = d["grupos"].as_array().cloned().unwrap_or_default();
    let idx = grupos.iter().position(|g| g["id"] == corpo["id"] && !corpo["id"].is_null());
    let nome = nome_limpo(&corpo["nome"], 60);
    let chaves: Vec<String> = corpo["chaves"].as_array().map(|a| a.iter().filter(|c| chave_valida(c)).map(s).collect()).unwrap_or_default();
    let acao = gs(corpo, &["acao"]);
    if acao != "criar" && acao != "tirar" && idx.is_none() { return Resposta::erro(404, "grupo não encontrado"); }
    if (acao == "criar" || acao == "renomear") && nome.is_empty() { return Resposta::erro(400, "dê um nome ao grupo"); }
    if (acao == "colocar" || acao == "tirar") && chaves.is_empty() { return Resposta::erro(400, "conversa inválida"); }
    let tira = |gs_: &mut Vec<V>| for g in gs_.iter_mut() { let c: Vec<V> = g["conversas"].as_array().cloned().unwrap_or_default().into_iter().filter(|x| !chaves.contains(&s(x))).collect(); set(g, "conversas", V::Array(c)); };
    let mut criado = V::Null;
    match acao.as_str() {
        "criar" => {
            use rand::Rng;
            let sufixo: String = (0..4).map(|_| { let x = rand::thread_rng().gen_range(0..36u8); if x < 10 { (b'0' + x) as char } else { (b'a' + x - 10) as char } }).collect();
            let id = format!("g{}{}", base36(agora_ms() as u64), sufixo);
            let cor = if cor_valida(&corpo["cor"]) { corpo["cor"].clone() } else { json!(CORES_GRUPO[0]) };
            let icone = if ICONES_GRUPO.contains(&gs(corpo, &["icone"]).as_str()) && corpo["icone"].is_string() { corpo["icone"].clone() } else { json!("") };
            let mut g = json!({ "id": id, "nome": nome, "cor": cor, "icone": icone, "conversas": [] });
            if !chaves.is_empty() { tira(&mut grupos); arr_em(&mut g, "conversas").push(json!(chaves[0])); }
            criado = json!(id);
            grupos.push(g);
        }
        "renomear" => { let g = &mut grupos[idx.unwrap()]; set(g, "nome", json!(nome)); if cor_valida(&corpo["cor"]) { set(g, "cor", corpo["cor"].clone()); } if corpo["icone"].is_string() && ICONES_GRUPO.contains(&gs(corpo, &["icone"]).as_str()) { set(g, "icone", corpo["icone"].clone()); } }
        "cor" => { if !cor_valida(&corpo["cor"]) { return Resposta::erro(400, "cor inválida"); } set(&mut grupos[idx.unwrap()], "cor", corpo["cor"].clone()); }
        "mover" => { let de = idx.unwrap() as i64; let para = de + if n(&corpo["passo"]) < 0.0 { -1 } else { 1 }; if para >= 0 && (para as usize) < grupos.len() { grupos.swap(de as usize, para as usize); } }
        "posicao" => { let g = grupos.remove(idx.unwrap()); let para = (n(&corpo["para"]).trunc() as i64).clamp(0, grupos.len() as i64) as usize; grupos.insert(para, g); }
        "apagar" => { grupos.remove(idx.unwrap()); }
        "colocar" => { tira(&mut grupos); arr_em(&mut grupos[idx.unwrap()], "conversas").push(json!(chaves[0])); }
        "tirar" => tira(&mut grupos),
        _ => return Resposta::erro(400, "ação inválida"),
    }
    set(&mut d, "grupos", V::Array(grupos.clone()));
    nucleo::grava_dados(&d);
    ok(json!({ "grupos": grupos, "criado": criado }))
}

// Ler a resposta em voz alta pela voz do Windows em português (System.Speech). Uma leitura por vez; o pedido só
// responde quando a leitura acaba (ou é parada). Prazo de 5 min (o JS podia ficar preso para sempre)
fn voz(corpo: &V) -> Resposta {
    if let Some(pid) = VOZ.lock().take() { crate::processo::mata_arvore(pid); }
    if gs(corpo, &["acao"]) != "falar" { return ok(json!({ "ok": true })); }
    let texto = fatia(&s(&corpo["texto"]), 20000).trim().to_string();
    if texto.is_empty() { return Resposta::erro(400, "Nada para ler."); }
    let script = "$t = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String([Console]::In.ReadToEnd())); Add-Type -AssemblyName System.Speech; $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; $v = $s.GetInstalledVoices() | Where-Object { $_.Enabled -and $_.VoiceInfo.Culture.Name -like 'pt*' } | Select-Object -First 1; if ($v) { $s.SelectVoice($v.VoiceInfo.Name) }; $s.Speak($t)";
    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", script]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    let Ok(mut filho) = crate::processo::sem_janela(&mut cmd).spawn() else { return Resposta::erro(500, "Não deu para ler em voz alta.") };
    use base64::Engine;
    if let Some(mut e) = filho.stdin.take() { use std::io::Write; let _ = e.write_all(base64::engine::general_purpose::STANDARD.encode(texto.as_bytes()).as_bytes()); }
    let pid = filho.id();
    *VOZ.lock() = Some(pid);
    let _ = crate::processo::espera_com_prazo_parcial(filho, 5 * 60 * 1000);
    let mut g = VOZ.lock(); if *g == Some(pid) { *g = None; }
    ok(json!({ "ok": true }))
}

// Mascotes dos agentes (Configurações › Regras e agentes › Personalizar)
pub fn visual_pets(p: &Pedido) -> Resposta {
    if p.get() { return ok(nucleo::le_dados().get("visualPets").cloned().filter(|v| tru(v)).unwrap_or(obj())); }
    let corpo = match p.json(10_000) { Ok(v) => v, Err(e) => return Resposta::erro(400, &e) };
    static NOME: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[a-z0-9:_-]{1,64}$").unwrap());
    static PARTE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[a-z]{0,20}(,[a-z]{1,20}){0,11}$").unwrap());
    static HEX: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^#[0-9a-f]{6}$").unwrap());
    static ATR: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[1-5]{4}$").unwrap());
    let nome = s(&corpo["nome"]).to_lowercase();
    if !NOME.is_match(&nome) { return Resposta::erro(400, "Mascote inválido."); }
    let mut d = nucleo::le_dados();
    if !tru(&corpo["visual"]) { obj_em(&mut d, "visualPets").shift_remove(&nome); }
    else {
        let vis = &corpo["visual"];
        let mut v = Obj::new();
        for k in ["forma", "olhos", "boca", "chapeu", "cara", "bochechas", "item", "jeito", "roupa", "estampa", "costas", "quarto", "parede", "piso", "janela", "moveis", "luz", "pers"] {
            let val = s(&vis[k]);
            if !PARTE.is_match(&val) { return Resposta::erro(400, "Visual inválido."); }
            v.insert(k.into(), json!(val));
        }
        let cor = s(&vis["cor"]);
        if !HEX.is_match(&cor) { return Resposta::erro(400, "Cor inválida."); }
        v.insert("cor".into(), json!(cor.to_lowercase()));
        let cr = if tru(&vis["corRoupa"]) { s(&vis["corRoupa"]) } else { "#e8483d".into() };
        if !HEX.is_match(&cr) { return Resposta::erro(400, "Cor da roupa inválida."); }
        v.insert("corRoupa".into(), json!(cr.to_lowercase()));
        for k in ["corParede", "corPiso"] {
            let c = s(&vis[k]);
            if !c.is_empty() && !HEX.is_match(&c) { return Resposta::erro(400, "Cor do quarto inválida."); }
            v.insert(k.into(), json!(c.to_lowercase()));
        }
        let atr = if tru(&vis["atr"]) { s(&vis["atr"]) } else { "3323".into() };
        if !ATR.is_match(&atr) { return Resposta::erro(400, "Atributos inválidos."); }
        v.insert("atr".into(), json!(atr));
        obj_em(&mut d, "visualPets").insert(nome, V::Object(v));
    }
    nucleo::grava_dados(&d);
    ok(d["visualPets"].clone())
}
