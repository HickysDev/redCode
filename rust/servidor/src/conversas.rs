// Troca de conta de uma conversa, conta reserva, diffs e arquivos por conversa, plugins/economia no settings.json
// (server.js 2390–2662)
use crate::js::*;
use crate::nucleo::{self, Nucleo, NUCLEO};
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use regex::Regex;
use serde_json::{json, Value as V};
use std::collections::HashMap;

// Mesma trava do enviar: não mexe numa conversa trabalhando em outro lugar
pub fn trava_da_sessao(detalhe: &V, sessao: &str) -> Option<String> {
    if let Some(v) = crate::chat_processo::viva_na_sessao(sessao) { let st = gs(&v, &["status"]); if st == "rodando" || st == "parando" { return Some("A conversa está respondendo agora. Espere ela terminar (ou pare a resposta).".into()); } }
    if tru(&detalhe["pergunta"]) { return Some("A conversa tem uma pergunta esperando resposta.".into()); }
    if gt(detalhe, &["ativa"]) || gt(detalhe, &["agentesRodando"]) { return Some("A conversa está trabalhando (aqui, no VS Code ou com agente em segundo plano). Espere ela terminar.".into()); }
    None
}
pub fn sessao_do_corpo(n: &mut Nucleo, corpo: &V) -> Option<V> {
    static BLOQ: Lazy<Regex> = Lazy::new(|| Regex::new(r"[\\/]|\.\.").unwrap());
    if !tru(corpo) || BLOQ.is_match(&format!("{}{}", tr_s(&corpo["projeto"]), tr_s(&corpo["sessao"]))) { return None; }
    let d = nucleo::detalhe_sessao(n, &s(&corpo["projeto"]), &s(&corpo["sessao"]))?;
    if gt(&d, &["cwd"]) { Some(d) } else { None }
}
fn tr_s(v: &V) -> String { crate::transcript::js_str(v) }

fn guarda_movida(origem: &str, pasta_guardado: &str, nome: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(pasta_guardado)?;
    let mut destino = join(pasta_guardado, nome);
    if std::path::Path::new(&destino).exists() {
        let ext = crate::editor::extensao(nome);
        let base = nome.strip_suffix(&ext).unwrap_or(nome);
        destino = join(pasta_guardado, &format!("{}-{}{}", base, agora_ms() as u64, ext));
    }
    std::fs::rename(origem, destino)
}
fn copia_pasta(de: &str, para: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(para)?;
    for e in std::fs::read_dir(de)? {
        let e = e?;
        let alvo = join(para, &e.file_name().to_string_lossy());
        if e.file_type()?.is_dir() { copia_pasta(&e.path().to_string_lossy(), &alvo)?; } else { std::fs::copy(e.path(), &alvo)?; }
    }
    Ok(())
}

// Conta em que a conversa está agora
pub fn conta_da_conversa(projeto: &str, sessao: &str) -> String {
    let e = nucleo::entrada_da_conversa(projeto, sessao);
    let c = gs(&e, &["claude"]);
    if !c.is_empty() && crate::perfis::existe_conta(&c) { return c; }
    if let Some((_, raiz)) = nucleo::arquivo_da_sessao(projeto, sessao) {
        let mut ids = vec!["padrao".to_string()];
        ids.extend(crate::perfis::le_ou_vazio()["contasClaude"].as_array().map(|a| a.iter().map(|c| s(&c["id"])).collect::<Vec<_>>()).unwrap_or_default());
        if let Some(id) = ids.into_iter().find(|id| resolve(".", &crate::perfis::raiz_da_conta(id)).to_lowercase() == resolve(".", &raiz).to_lowercase()) { return id; }
    }
    crate::perfis_acoes::ids_do_perfil_em_uso().0
}

pub fn move_conta_da_conversa(projeto: &str, sessao: &str, nova: &str, git: Option<&str>, conta_original: Option<&str>) -> (u16, Option<String>) {
    static SESSAO: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)^[0-9a-f-]{36}$").unwrap());
    static BLOQ: Lazy<Regex> = Lazy::new(|| Regex::new(r"[\\/]|\.\.").unwrap());
    if projeto.is_empty() || !SESSAO.is_match(sessao) || BLOQ.is_match(projeto) { return (400, Some("sessão inválida".into())); }
    if !crate::perfis::ID.is_match(nova) || !crate::perfis::existe_conta(nova) { return (400, Some("Conta do Claude inválida.".into())); }
    if let Some(g) = git { if !crate::perfis::ID.is_match(g) || !crate::perfis::existe_identidade(g) { return (400, Some("Identidade do Git inválida.".into())); } }
    if !NUCLEO.lock().trocando_conta.insert(sessao.to_string()) { return (409, Some("Esta conversa já está trocando de conta.".into())); }
    let r = (|| -> (u16, Option<String>) {
        let detalhe = { let mut n = NUCLEO.lock(); nucleo::detalhe_sessao(&mut n, projeto, sessao) };
        let Some(detalhe) = detalhe else { return (404, Some("Conversa não encontrada.".into())) };
        if let Some(t) = trava_da_sessao(&detalhe, sessao) { return (409, Some(t)); }
        if crate::chat_processo::viva_na_sessao(sessao).is_some() {
            if !crate::chat_processo::fecha_sessao(sessao) { return (409, Some("A conversa ainda está ocupada. Tente de novo quando ela terminar.".into())); }
            // Espera o processo sair de verdade (fora de qualquer trava: o JS segurava a requisição aqui)
            let t0 = agora_ms();
            while crate::chat_processo::viva_na_sessao(sessao).is_some() && agora_ms() - t0 < 10000.0 { std::thread::sleep(std::time::Duration::from_millis(200)); }
            if crate::chat_processo::viva_na_sessao(sessao).is_some() { return (409, Some("A conversa ainda está fechando. Tente de novo em alguns segundos.".into())); }
        }
        let Some((arquivo, raiz)) = nucleo::arquivo_da_sessao(projeto, sessao) else { return (404, Some("Conversa não encontrada.".into())) };
        let raiz_nova = crate::perfis::raiz_da_conta(nova);
        let mut dados = nucleo::le_dados();
        let k = nucleo::chave_conversa(projeto, sessao);
        let atual = dados["porConversa"].get(&k).cloned().unwrap_or(obj());
        let mut entrada = json!({ "claude": nova, "projeto": projeto, "sessao": sessao });
        let git_final = git.map(|x| x.to_string()).unwrap_or_else(|| gs(&atual, &["git"]));
        if !git_final.is_empty() { set(&mut entrada, "git", V::String(git_final)); }
        if let Some(c) = conta_original { if !c.is_empty() { set(&mut entrada, "contaOriginal", json!(c)); } }
        let anterior = conta_da_conversa(projeto, sessao);
        let mut historico = atual["historicoContas"].as_array().cloned().unwrap_or_default();
        if anterior != nova { historico.push(json!({ "ate": num(agora_ms()), "claude": anterior })); }
        if !historico.is_empty() { set(&mut entrada, "historicoContas", V::Array(historico)); }
        if resolve(".", &raiz).to_lowercase() != resolve(".", &raiz_nova).to_lowercase() {
            let pasta_origem = join(&raiz, projeto);
            let pasta_destino = join(&raiz_nova, projeto);
            let destino_jsonl = join(&pasta_destino, &format!("{}.jsonl", sessao));
            let destino_pasta = join(&pasta_destino, sessao);
            let config_origem = crate::perfis::dirname(&raiz);
            let config_destino = crate::perfis::dirname(&raiz_nova);
            if std::path::Path::new(&destino_jsonl).exists() { return (409, Some("A outra conta já tem uma cópia desta conversa. Nada foi mudado.".into())); }
            if std::path::Path::new(&destino_pasta).exists() && guarda_movida(&destino_pasta, &join(&join(&config_destino, "redcode-movidas"), projeto), sessao).is_err() {
                return (409, Some("A outra conta tem uma pasta antiga desta conversa que está em uso. Feche o VS Code nela e tente de novo. Nada foi mudado.".into()));
            }
            let hist_origem = join(&join(&config_origem, "file-history"), sessao);
            let hist_destino = join(&join(&config_destino, "file-history"), sessao);
            let mut copiados: Vec<String> = vec![];
            let copia = (|| -> std::io::Result<()> {
                std::fs::create_dir_all(&pasta_destino)?;
                std::fs::copy(&arquivo, &destino_jsonl)?; copiados.push(destino_jsonl.clone());
                if std::path::Path::new(&join(&pasta_origem, sessao)).exists() { copia_pasta(&join(&pasta_origem, sessao), &destino_pasta)?; copiados.push(destino_pasta.clone()); }
                if std::path::Path::new(&hist_origem).exists() && !std::path::Path::new(&hist_destino).exists() { copia_pasta(&hist_origem, &hist_destino)?; copiados.push(hist_destino.clone()); }
                if std::fs::metadata(&destino_jsonl)?.len() != std::fs::metadata(&arquivo)?.len() { return Err(std::io::Error::other("cópia incompleta")); }
                Ok(())
            })();
            let desfaz = |c: &[String]| for x in c { let _ = std::fs::remove_dir_all(x).or_else(|_| std::fs::remove_file(x)); };
            if copia.is_err() { desfaz(&copiados); return (500, Some("Não deu para copiar a conversa para a outra conta. Nada foi mudado.".into())); }
            let guardado = join(&join(&config_origem, "redcode-movidas"), projeto);
            if guarda_movida(&arquivo, &guardado, &format!("{}.jsonl", sessao)).is_err() {
                desfaz(&copiados);
                return (409, Some("O arquivo da conversa está em uso (VS Code ou outro programa aberto nela?). Feche e tente de novo. Nada foi mudado.".into()));
            }
            if std::path::Path::new(&join(&pasta_origem, sessao)).exists() { let _ = guarda_movida(&join(&pasta_origem, sessao), &guardado, sessao); }
            NUCLEO.lock().l.esquece(&arquivo);
        }
        obj_em(&mut dados, "porConversa").insert(k, entrada);
        nucleo::grava_dados(&dados);
        (200, None)
    })();
    NUCLEO.lock().trocando_conta.remove(sessao);
    r
}

// Conta reserva: a conversa vai para a reserva da conta dela quando esta está sem limite, e volta depois
pub fn conta_com_limite(atual: &str, conta_original: &str) -> String {
    let sem_limite = |id: &str| crate::chat_processo::conta_bloqueada_ate(&crate::perfis::conta_dir_de(id)) > 0.0;
    if !conta_original.is_empty() && conta_original != atual && crate::perfis::existe_conta(conta_original) { return if sem_limite(conta_original) { atual.into() } else { conta_original.into() }; }
    let reserva = gs(&crate::perfis::le_ou_vazio(), &["reservas", atual]);
    if reserva.is_empty() { return atual.into(); }
    if sem_limite(atual) && !sem_limite(&reserva) && crate::perfis::conta_tem_login(&reserva) { reserva } else { atual.into() }
}
pub const MENSAGEM_CONTINUAR: &str = "(O limite de uso da conta anterior acabou no meio da resposta e esta conversa passou para a conta reserva. Continue de onde parou, sem refazer o que já foi feito.)";
// Uma conversa terminou o turno por falta de limite: passa para a reserva (se houver e estiver livre) e continua
pub fn ao_estourar_limite(conversa: V) {
    std::thread::spawn(move || {
        let sessao = gs(&conversa, &["sessionId"]);
        if sessao.is_empty() || gt(&conversa, &["remoto"]) || gs(&conversa, &["contaDir"]).starts_with("remoto:") { return; }
        let projeto = gs(&conversa, &["projeto"]);
        let atual = conta_da_conversa(&projeto, &sessao);
        let alvo = conta_com_limite(&atual, &gs(&nucleo::entrada_da_conversa(&projeto, &sessao), &["contaOriginal"]));
        if alvo == atual { return; }
        let mut r = (409, None);
        for _ in 0..15 {
            r = move_conta_da_conversa(&projeto, &sessao, &alvo, None, Some(&atual));
            if r.0 != 409 { break; }
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
        if r.0 != 200 { eprintln!("Conta reserva: não deu para mover a conversa: {:?}", r.1); return; }
        let entrada = nucleo::entrada_da_conversa(&projeto, &sessao);
        let Ok(env) = crate::perfis::env_da_conversa(&entrada) else { return };
        let _ = crate::chat_processo::enviar(crate::chat_processo::Envio {
            cwd: gs(&conversa, &["cwd"]), sessao: Some(sessao), texto: MENSAGEM_CONTINUAR.into(), modelo: gs(&conversa, &["modelo"]), esforco: gs(&conversa, &["esforco"]),
            modo: gs(&conversa, &["modo"]), imagens: vec![], env: Some(env), assinatura: nucleo::assinatura_de(&entrada), remoto: None, ao_criar: None,
        });
    });
}

// Edições de um arquivo feitas na conversa (Edit, MultiEdit, Write), lidas do transcript
pub fn diffs_do_arquivo(projeto: &str, id: &str, arquivo_alvo: &str) -> V {
    let arquivo = nucleo::arquivo_da_sessao(projeto, id).map(|x| x.0).unwrap_or_else(|| join(&join(&nucleo::raiz_projetos(), projeto), &format!("{}.jsonl", id)));
    let alvo = resolve(".", arquivo_alvo).to_lowercase();
    let mut lista = vec![]; let mut total = 0usize; let mut cortado = false;
    let texto = std::fs::read_to_string(&arquivo).unwrap_or_default();
    for linha in texto.split('\n') {
        if !linha.contains("\"tool_use\"") || !linha.contains("file_path") { continue; }
        let Some(r) = parse(linha) else { continue };
        if gs(&r, &["type"]) != "assistant" || gt(&r, &["isSidechain"]) { continue; }
        for b in r["message"]["content"].as_array().cloned().unwrap_or_default() {
            if gs(&b, &["type"]) != "tool_use" || !gt(&b, &["input", "file_path"]) { continue; }
            if resolve(".", &gs(&b, &["input", "file_path"])).to_lowercase() != alvo { continue; }
            let mut junta = |tipo: &str, antes: String, depois: String| {
                total += antes.chars().count() + depois.chars().count();
                if total <= 300000 { lista.push(json!({ "hora": r["timestamp"], "tipo": tipo, "antes": antes, "depois": depois })); } else { cortado = true; }
            };
            match gs(&b, &["name"]).as_str() {
                "Edit" => junta("edicao", gs(&b, &["input", "old_string"]), gs(&b, &["input", "new_string"])),
                "MultiEdit" => for e in b["input"]["edits"].as_array().cloned().unwrap_or_default() { junta("edicao", gs(&e, &["old_string"]), gs(&e, &["new_string"])); },
                "Write" => junta("criacao", String::new(), gs(&b, &["input", "content"])),
                _ => {}
            }
        }
    }
    json!({ "edicoes": lista, "cortado": cortado })
}
static CACHE_ARQ_CONVERSA: Lazy<Mutex<HashMap<String, (f64, Vec<String>)>>> = Lazy::new(Default::default);
fn arquivos_da_conversa(arquivo: &str) -> Option<Vec<String>> {
    let mt = std::fs::metadata(arquivo).ok().map(|m| mtime_ms(&m))?;
    if let Some((m, l)) = CACHE_ARQ_CONVERSA.lock().get(arquivo) { if *m == mt { return Some(l.clone()); } }
    let mut lista: indexmap::IndexSet<String> = indexmap::IndexSet::new();
    for linha in std::fs::read_to_string(arquivo).ok()?.split('\n') {
        if !linha.contains("\"tool_use\"") || !(linha.contains("file_path") || linha.contains("notebook_path")) { continue; }
        let Some(r) = parse(linha) else { continue };
        if gs(&r, &["type"]) != "assistant" { continue; }
        for b in r["message"]["content"].as_array().cloned().unwrap_or_default() {
            if gs(&b, &["type"]) != "tool_use" || !["Edit", "MultiEdit", "Write", "NotebookEdit"].contains(&gs(&b, &["name"]).as_str()) { continue; }
            let alvo = if gt(&b, &["input", "file_path"]) { gs(&b, &["input", "file_path"]) } else { gs(&b, &["input", "notebook_path"]) };
            if !alvo.is_empty() { lista.insert(resolve(".", &alvo).to_lowercase()); }
        }
    }
    let l: Vec<String> = lista.into_iter().collect();
    let mut c = CACHE_ARQ_CONVERSA.lock();
    if c.len() > 2000 { c.clear(); }
    c.insert(arquivo.to_string(), (mt, l.clone()));
    Some(l)
}
// Para o painel Git: quais conversas (dos últimos 14 dias) mexeram em arquivos deste repositório
pub fn conversas_do_repositorio(n: &mut Nucleo, raiz: &str) -> V {
    let base = format!("{}\\", resolve(".", raiz).to_lowercase());
    let limite = agora_ms() - 14.0 * 24.0 * 3600.0 * 1000.0;
    let mut conversas = vec![]; let mut arquivos = Obj::new();
    for sv in nucleo::lista_sessoes(n, false, true) {
        if gt(&sv, &["chat"]) || gt(&sv, &["remoto"]) || n_o(sv.get("atualizado")) < limite { continue; }
        let Some((arq, _)) = nucleo::arquivo_da_sessao(&s(&sv["projeto"]), &s(&sv["id"])) else { continue };
        let Some(lista) = arquivos_da_conversa(&arq) else { continue };
        let mut indice: i64 = -1;
        for alvo in lista {
            if !alvo.starts_with(&base) { continue; }
            if indice < 0 { indice = conversas.len() as i64; conversas.push(json!({ "projeto": sv["projeto"], "id": sv["id"], "titulo": sv["titulo"], "atualizado": sv["atualizado"] })); }
            let rel = alvo[base.len()..].replace('\\', "/");
            arquivos.entry(rel).or_insert_with(|| json!([])).as_array_mut().unwrap().push(V::from(indice));
        }
    }
    json!({ "conversas": conversas, "arquivos": arquivos })
}
// git diff atual do arquivo (só leitura). Arquivos Latin-1 (Royal) são lidos como tal
pub fn git_diff(cwd: &str, arquivo: &str) -> Option<String> {
    let rel = crate::editor::relativo(&resolve(".", cwd), &resolve(".", arquivo));
    if rel.starts_with("..") || std::path::Path::new(&rel).is_absolute() { return None; }
    let o = crate::processo::roda("git", &["-C", cwd, "diff", "--no-color", "--", &rel], 5000)?;
    if !o.status.success() { return None; }
    let utf8 = String::from_utf8_lossy(&o.stdout).to_string();
    Some(if utf8.contains('\u{FFFD}') { o.stdout.iter().map(|&b| b as char).collect() } else { utf8 })
}

// ---------- settings.json: plugins e economia ----------
pub fn arq_settings() -> String { join(&crate::perfis::pasta_claude(), "settings.json") }
// Cópia do settings.json antes de gravar: numa pasta só do Red Code (podada), sem misturar com os backups do usuário
pub fn backup_settings(bruto: &str) -> String {
    let base = join(&join(&crate::perfis::pasta_claude(), "backups"), "redcode-settings");
    let pasta = join(&base, &crate::agentes::carimbo());
    let _ = std::fs::create_dir_all(&pasta);
    let _ = std::fs::write(join(&pasta, "settings.json"), bruto);
    if let Ok(l) = std::fs::read_dir(&base) {
        let mut nomes: Vec<String> = l.flatten().filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false)).map(|e| e.file_name().to_string_lossy().to_string()).collect();
        nomes.sort();
        while nomes.len() > 20 { let velho = nomes.remove(0); let _ = std::fs::remove_dir_all(join(&base, &velho)); }
    }
    pasta
}
pub fn le_plugins() -> Result<V, String> {
    if !std::path::Path::new(&arq_settings()).exists() { return Ok(json!([])); }
    let j = std::fs::read_to_string(arq_settings()).ok().and_then(|t| parse(&t)).ok_or_else(|| "settings.json com erro de JSON".to_string())?;
    Ok(V::Array(j["enabledPlugins"].as_object().map(|o| o.iter().map(|(nome, l)| json!({ "nome": nome, "ligado": tru(l) })).collect()).unwrap_or_default()))
}
fn grava_settings(bruto: &str, json_v: &V, sempre_quebra: bool) -> std::io::Result<()> {
    let crlf = bruto.contains("\r\n");
    let mut novo = serde_json::to_string_pretty(json_v).unwrap();
    if sempre_quebra || bruto.ends_with('\n') { novo.push('\n'); }
    if crlf { novo = novo.replace('\n', "\r\n"); }
    std::fs::create_dir_all(crate::perfis::pasta_claude())?;
    std::fs::write(arq_settings(), novo)
}
pub fn grava_plugin(nome: &str, ligado: bool) -> Result<String, String> {
    let bruto = std::fs::read_to_string(arq_settings()).map_err(|e| e.to_string())?;
    let mut j = parse(&bruto).ok_or("settings.json com erro de JSON")?;
    if !j["enabledPlugins"].get(nome).is_some() { return Err("Plugin não encontrado nas configurações.".into()); }
    let pasta = backup_settings(&bruto);
    obj_em(&mut j, "enabledPlugins").insert(nome.into(), V::Bool(ligado));
    grava_settings(&bruto, &j, false).map_err(|e| e.to_string())?;
    Ok(pasta)
}
const JANELA_ECONOMIA: i64 = 150000;
pub fn le_economia() -> bool { std::fs::read_to_string(arq_settings()).ok().and_then(|t| parse(&t)).map(|j| n(&j["autoCompactWindow"]) > 0.0).unwrap_or(false) }
pub fn grava_economia(ligada: bool) -> Result<(), String> {
    let existe = std::path::Path::new(&arq_settings()).exists();
    let bruto = if existe { std::fs::read_to_string(arq_settings()).map_err(|e| e.to_string())? } else { "{}".into() };
    let mut j = parse(&bruto).ok_or("settings.json com erro de JSON")?;
    if existe { backup_settings(&bruto); }
    if ligada { set(&mut j, "autoCompactWindow", V::from(JANELA_ECONOMIA)); } else { j.as_object_mut().unwrap().shift_remove("autoCompactWindow"); }
    grava_settings(&bruto, &j, !existe).map_err(|e| e.to_string())
}
