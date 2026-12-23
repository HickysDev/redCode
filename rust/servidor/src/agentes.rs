// Agentes (Configurações › Regras e agentes): ler, editar, ativar/desativar, criar e apagar (server.js 1881–2160)
use crate::js::*;
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Value as V};

static NOME_AGENTE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[a-z0-9][a-z0-9-]{0,63}$").unwrap());
static ARQ_AGENTE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[a-z0-9][a-z0-9-]{0,63}\.md(\.desativado)?$").unwrap());
static FRONT: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\x{FEFF}?---[ \t]*\r?\n([\s\S]*?)\r?\n---[ \t]*(?:\r?\n|$)").unwrap());
const LIMITE_AGENTE: u64 = 200000;
const ORDEM_ESFORCO: &[&str] = &["low", "medium", "high", "xhigh", "max"];

pub fn pasta_agentes_sua() -> String { join(&crate::perfis::pasta_claude(), "agents") }
pub struct ErroAgente(pub String);
fn erro(m: &str) -> ErroAgente { ErroAgente(m.into()) }

struct Entrada { chave: String, linhas: Vec<String> }
fn separa_frontmatter(texto: &str) -> (Vec<Entrada>, String) {
    static CHAVE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z_][\w-]*:").unwrap());
    let Some(m) = FRONT.captures(texto) else { return (vec![], texto.to_string()) };
    let mut entradas: Vec<Entrada> = vec![];
    for l in m[1].split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)) {
        if CHAVE.is_match(l) { entradas.push(Entrada { chave: l.split(':').next().unwrap().to_string(), linhas: vec![l.to_string()] }); }
        else if let Some(u) = entradas.last_mut() { u.linhas.push(l.to_string()); }
        else { entradas.push(Entrada { chave: String::new(), linhas: vec![l.to_string()] }); }
    }
    (entradas, texto[m.get(0).unwrap().end()..].to_string())
}
fn recuo(l: &str) -> usize { l.len() - l.trim_start().len() }
fn valor_entrada(e: &Entrada) -> String {
    static BLOCO: Lazy<Regex> = Lazy::new(|| Regex::new(r"^([|>])([+-]?)$").unwrap());
    let primeira = &e.linhas[0];
    let resto = &e.linhas[1..];
    let mut v = primeira[primeira.find(':').unwrap() + 1..].trim().to_string();
    let copia = v.clone();
    let Some(b) = BLOCO.captures(&copia) else {
        let ch: Vec<char> = v.chars().collect();
        if ch.len() >= 2 && (ch[0] == '"' || ch[0] == '\'') && ch[ch.len() - 1] == ch[0] { v = ch[1..ch.len() - 1].iter().collect(); }
        let extra: Vec<String> = resto.iter().map(|l| l.trim().to_string()).filter(|x| !x.is_empty()).collect();
        return if extra.is_empty() { v } else { std::iter::once(v).chain(extra).collect::<Vec<_>>().join(" ") };
    };
    let rec = resto.iter().find(|l| !l.trim().is_empty()).map(|l| recuo(l)).unwrap_or(0);
    let mut ls: Vec<String> = resto.iter().map(|l| if l.trim().is_empty() { String::new() } else { l[rec.min(recuo(l))..].to_string() }).collect();
    while ls.last().map(|x| x.is_empty()).unwrap_or(false) { ls.pop(); }
    if &b[1] == "|" { return ls.join("\n"); }
    let mut out = String::new();
    for l in ls { if l.is_empty() { out.push('\n'); continue; } if !out.is_empty() && !out.ends_with('\n') { out.push(' '); } out.push_str(&l); }
    out
}
fn linhas_descricao(desc: &str) -> Vec<String> {
    static A: Lazy<Regex> = Lazy::new(|| Regex::new(r": | #").unwrap());
    static B: Lazy<Regex> = Lazy::new(|| Regex::new(r#"^[-?:,\[\]{}#&*!|>'"%@`]"#).unwrap());
    let d = desc.replace("\r\n", "\n").trim().to_string();
    let segura = !d.contains('\n') && !A.is_match(&d) && !B.is_match(&d) && !d.ends_with(':');
    if segura { vec![format!("description: {}", d)] } else { let mut v = vec!["description: |-".to_string()]; v.extend(d.split('\n').map(|l| if l.is_empty() { String::new() } else { format!("  {}", l) })); v }
}
fn le_agente(arquivo: &str, escopo: &str, pasta: &V) -> Option<V> {
    let meta = std::fs::metadata(arquivo).ok()?;
    let texto = std::fs::read_to_string(arquivo).ok()?;
    let (entradas, corpo) = separa_frontmatter(&texto);
    let val = |k: &str| entradas.iter().find(|x| x.chave == k).map(valor_entrada).unwrap_or_default();
    let base = basename(arquivo);
    let ferramentas = val("tools");
    static VIRG: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s*,\s*").unwrap());
    static SUF: Lazy<Regex> = Lazy::new(|| Regex::new(r"\.md(\.desativado)?$").unwrap());
    let grande = meta.len() > LIMITE_AGENTE;
    let ativo = !base.ends_with(".desativado");
    let editavel = ARQ_AGENTE.is_match(&base) && !grande;
    let nome = { let x = val("name"); if x.is_empty() { SUF.replace(&base, "").to_string() } else { x } };
    let modelo = { let x = val("model"); if x.is_empty() { "inherit".to_string() } else { x } };
    let lista: Vec<String> = if ferramentas.is_empty() { vec![] } else { VIRG.split(&ferramentas).filter(|x| !x.is_empty()).map(|x| x.to_string()).collect() };
    let corpo = if grande { fatia(&corpo, LIMITE_AGENTE as usize) } else { corpo };
    Some(json!({
        "arquivo": arquivo, "escopo": escopo, "pasta": pasta, "ativo": ativo, "editavel": editavel,
        "nome": nome, "descricao": val("description"), "modelo": modelo,
        "esforco": val("effort"), "ferramentas": lista, "corpo": corpo, "cortado": grande,
    }))
}
fn pastas_de_agentes(projetos: &[V]) -> Vec<V> {
    let sua = pasta_agentes_sua();
    let mut lista = vec![json!({ "dir": sua, "escopo": "seu", "pasta": null, "titulo": "Seus (valem em todos os projetos)" })];
    let mut vistos: std::collections::HashSet<String> = [sua.to_lowercase()].into_iter().collect();
    for p in projetos {
        if gt(p, &["semProjeto"]) || !gt(p, &["cwd"]) { continue; }
        let dir = join(&join(&gs(p, &["cwd"]), ".claude"), "agents");
        if !vistos.insert(dir.to_lowercase()) { continue; }
        let titulo = format!("Projeto {}", if gt(p, &["nome"]) { gs(p, &["nome"]) } else { basename(&gs(p, &["cwd"])) });
        lista.push(json!({ "dir": dir, "escopo": "projeto", "pasta": p["cwd"], "titulo": titulo }));
    }
    lista
}
fn arquivo_local_projeto(p: &str) -> String { join(&join(p, ".claude"), "settings.local.json") }
fn bloqueados_no_projeto(p: &str) -> std::collections::HashSet<String> {
    static RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^(?:Agent|Task)\(([^()]+)\)$").unwrap());
    std::fs::read_to_string(arquivo_local_projeto(p)).ok().and_then(|t| parse(&t)).map(|j| j["permissions"]["deny"].as_array().map(|a| a.iter().filter_map(|r| RE.captures(&s(r)).map(|c| c[1].to_string())).collect()).unwrap_or_default()).unwrap_or_default()
}
fn bloqueia_no_projeto(p: &str, nome: &str, bloquear: bool) -> Result<(), ErroAgente> {
    let arq = arquivo_local_projeto(p);
    let mut j = obj();
    if std::path::Path::new(&arq).exists() {
        j = std::fs::read_to_string(&arq).ok().and_then(|t| parse(&t)).filter(|v| v.is_object()).ok_or_else(|| erro("O .claude/settings.local.json deste projeto está com erro de JSON; corrija antes."))?;
        backup_arquivo(&arq);
    }
    let regra = format!("Agent({})", nome);
    let mut deny: Vec<V> = j["permissions"]["deny"].as_array().cloned().unwrap_or_default().into_iter().filter(|r| s(r) != regra && s(r) != format!("Task({})", nome)).collect();
    if bloquear { deny.push(V::String(regra)); }
    let perm = obj_em(&mut j, "permissions");
    if deny.is_empty() { perm.shift_remove("deny"); } else { perm.insert("deny".into(), V::Array(deny)); }
    let _ = std::fs::create_dir_all(crate::perfis::dirname(&arq));
    std::fs::write(&arq, serde_json::to_string_pretty(&j).unwrap() + "\n").map_err(|e| erro(&e.to_string()))
}
pub fn lista_agentes(projetos: &[V]) -> V {
    static MD: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)\.md(\.desativado)?$").unwrap());
    let mut grupos: Vec<V> = vec![];
    for g in pastas_de_agentes(projetos) {
        let Ok(l) = std::fs::read_dir(gs(&g, &["dir"])) else { continue };
        let mut nomes: Vec<String> = l.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|x| MD.is_match(x)).collect();
        nomes.sort();
        let escopo = gs(&g, &["escopo"]);
        let mut agentes: Vec<V> = nomes.iter().filter_map(|x| le_agente(&join(&gs(&g, &["dir"]), x), &escopo, &g["pasta"])).collect();
        if escopo == "projeto" {
            let b = bloqueados_no_projeto(&gs(&g, &["pasta"]));
            for a in agentes.iter_mut() { if b.contains(&gs(a, &["nome"])) { set(a, "ativo", V::Bool(false)); set(a, "soParaVoce", V::Bool(true)); } }
        }
        if !agentes.is_empty() { let mut gg = g.clone(); set(&mut gg, "agentes", V::Array(agentes)); grupos.push(gg); }
    }
    let seus: std::collections::HashSet<String> = grupos.iter().find(|g| gs(g, &["escopo"]) == "seu").map(|g| g["agentes"].as_array().unwrap().iter().filter(|a| gt(a, &["ativo"])).map(|a| gs(a, &["nome"])).collect()).unwrap_or_default();
    for g in grupos.iter_mut() {
        let projeto = gs(g, &["escopo"]) == "projeto";
        for a in arr_em(g, "agentes").iter_mut() { let sob = projeto && gt(a, &["ativo"]) && seus.contains(&gs(a, &["nome"])); set(a, "sobrepoe", V::Bool(sob)); }
    }
    V::Array(grupos)
}
fn valida_arquivo(arq: &str, projetos: &[V]) -> Result<String, ErroAgente> {
    let abs = resolve(".", arq);
    let dir = crate::perfis::dirname(&abs).to_lowercase();
    if !pastas_de_agentes(projetos).iter().any(|g| gs(g, &["dir"]).to_lowercase() == dir) { return Err(erro("Pasta de agentes desconhecida.")); }
    if !ARQ_AGENTE.is_match(&basename(&abs)) { return Err(erro("Nome de arquivo de agente inválido.")); }
    Ok(abs)
}
fn pasta_do_escopo(escopo: &str, projetos: &[V]) -> Result<String, ErroAgente> {
    if escopo == "seu" { return Ok(pasta_agentes_sua()); }
    let alvo = resolve(".", escopo).to_lowercase();
    let p = projetos.iter().find(|x| !gt(x, &["semProjeto"]) && gt(x, &["cwd"]) && resolve(".", &gs(x, &["cwd"])).to_lowercase() == alvo).ok_or_else(|| erro("Projeto desconhecido."))?;
    Ok(join(&join(&gs(p, &["cwd"]), ".claude"), "agents"))
}
struct Campos { nome: String, descricao: String, modelo: String, esforco: String, ferramentas: Vec<String>, corpo: String }
fn valida_campos(c: &V) -> Result<Campos, ErroAgente> {
    static MODELO: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z0-9._\[\]-]+$").unwrap());
    static ESF: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z0-9_-]+$").unwrap());
    static FERR: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[A-Za-z0-9_.*/:-]+(\([^()\r\n,]*\))?$").unwrap());
    let nome = gs(c, &["nome"]).trim().to_string();
    if !NOME_AGENTE.is_match(&nome) { return Err(erro("Nome: só letras minúsculas, números e hífen (até 64).")); }
    let descricao = gs(c, &["descricao"]).replace("\r\n", "\n").trim().to_string();
    if descricao.is_empty() { return Err(erro("A descrição não pode ficar vazia: é ela que diz ao Claude quando chamar o agente.")); }
    if descricao.chars().count() > 4000 { return Err(erro("Descrição longa demais (até 4000 letras).")); }
    let modelo = { let m = gs(c, &["modelo"]); if m.is_empty() { "inherit".to_string() } else { m.trim().to_string() } };
    if !MODELO.is_match(&modelo) { return Err(erro("Modelo inválido.")); }
    let esforco = gs(c, &["esforco"]).trim().to_string();
    if !esforco.is_empty() && !ESF.is_match(&esforco) { return Err(erro("Esforço inválido.")); }
    let ferramentas: Vec<String> = gs(c, &["ferramentas"]).split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
    for f in &ferramentas { if !FERR.is_match(f) { return Err(erro(&format!("Ferramenta inválida: {}", f))); } }
    let corpo = s(&c["corpo"]).replace("\r\n", "\n");
    if corpo.chars().count() > 100000 { return Err(erro("Instruções longas demais (até 100 mil letras).")); }
    Ok(Campos { nome, descricao, modelo, esforco, ferramentas, corpo })
}
fn monta_agente(original: &str, c: &Campos) -> String {
    let entradas = if original.is_empty() { vec![] } else { separa_frontmatter(original).0 };
    let tem = |k: &str| entradas.iter().any(|e| e.chave == k);
    let mut linhas = vec!["---".to_string(), format!("name: {}", c.nome)];
    linhas.extend(linhas_descricao(&c.descricao));
    if !(c.modelo == "inherit" && !tem("model")) { linhas.push(format!("model: {}", c.modelo)); }
    if !c.esforco.is_empty() { linhas.push(format!("effort: {}", c.esforco)); }
    if !c.ferramentas.is_empty() { linhas.push(format!("tools: {}", c.ferramentas.join(", "))); }
    for e in &entradas { if !["name", "description", "model", "effort", "tools"].contains(&e.chave.as_str()) { linhas.extend(e.linhas.clone()); } }
    linhas.push("---".into());
    let texto = format!("{}\n{}", linhas.join("\n"), c.corpo);
    if original.contains("\r\n") { texto.replace('\n', "\r\n") } else { texto }
}
// Backup antes de mexer: ~/.claude/backups/<data>/ (apagar = mover para o backup)
pub fn carimbo() -> String { chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string() }
pub fn backup_arquivo(abs: &str) -> Option<String> {
    let claude = crate::perfis::pasta_claude();
    let pasta = join(&join(&claude, "backups"), &carimbo());
    let rel = if abs.to_lowercase().starts_with(&format!("{}\\", claude.to_lowercase())) { crate::editor::relativo(&claude, abs) }
        else { let mut c = abs.chars(); let l = c.next().unwrap_or('c'); let resto: String = abs.chars().skip(3).collect(); join("projetos", &format!("{}\\{}", l, resto)) };
    let destino = join(&pasta, &rel);
    std::fs::create_dir_all(crate::perfis::dirname(&destino)).ok()?;
    std::fs::copy(abs, &destino).ok()?;
    Some(destino)
}

// Esforço máximo de cada um dos seus agentes neste computador (o original fica guardado no dados.json)
pub fn aplica_limite_esforco() -> V {
    static LINHA: Lazy<Regex> = Lazy::new(|| Regex::new(r#"(?m)^effort:[ \t]*["']?([A-Za-z]+)["']?[ \t]*$"#).unwrap());
    static TROCA: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?m)^effort:.*$").unwrap());
    let dados = crate::nucleo::le_dados();
    let limites = dados.get("limiteEsforcoPorAgente").cloned().unwrap_or(obj());
    let guardados = dados.get("esforcoOriginalAgentes").cloned().unwrap_or(obj());
    let mut novos = Obj::new();
    let sua = pasta_agentes_sua();
    let mut nomes: Vec<String> = std::fs::read_dir(&sua).map(|l| l.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| ARQ_AGENTE.is_match(n)).collect()).unwrap_or_default();
    nomes.sort();
    for nome in nomes {
        let abs = join(&sua, &nome);
        let chave = abs.to_lowercase();
        let limite = s(&limites[&chave]);
        let limite = if ORDEM_ESFORCO.contains(&limite.as_str()) { limite } else { String::new() };
        if std::fs::metadata(&abs).map(|m| m.len() > LIMITE_AGENTE).unwrap_or(true) { continue; }
        let Ok(texto) = std::fs::read_to_string(&abs) else { continue };
        let Some(fm) = FRONT.captures(&texto) else { continue };
        let corpo_fm = fm[1].to_string();
        let atual = LINHA.captures(&corpo_fm).map(|c| c[1].to_lowercase()).unwrap_or_default();
        let gd = &guardados[&chave];
        let desejado = if tru(gd) && atual == gs(gd, &["posto"]) { gs(gd, &["original"]) } else { atual.clone() };
        if desejado.is_empty() || !ORDEM_ESFORCO.contains(&desejado.as_str()) { continue; }
        let pos = |x: &str| ORDEM_ESFORCO.iter().position(|e| *e == x).unwrap_or(0);
        let alvo = if !limite.is_empty() && pos(&desejado) > pos(&limite) { limite.clone() } else { desejado.clone() };
        if alvo != atual && LINHA.is_match(&corpo_fm) {
            backup_arquivo(&abs);
            let novo_fm = TROCA.replace(&corpo_fm, format!("effort: {}", alvo).as_str()).to_string();
            let m0 = fm.get(0).unwrap();
            let bloco = m0.as_str().replacen(&corpo_fm, &novo_fm, 1);
            let _ = std::fs::write(&abs, format!("{}{}{}", &texto[..m0.start()], bloco, &texto[m0.end()..]));
        }
        if alvo != desejado { novos.insert(chave, json!({ "original": desejado, "posto": alvo })); }
    }
    let novos = V::Object(novos);
    if novos != guardados { let mut d = crate::nucleo::le_dados(); set(&mut d, "esforcoOriginalAgentes", novos.clone()); crate::nucleo::grava_dados(&d); }
    json!({ "limites": limites, "originais": novos })
}

pub fn acao_agente(corpo: &V, projetos: &[V]) -> Result<(), ErroAgente> {
    let acao = gs(corpo, &["acao"]);
    let io = |e: std::io::Error| erro(&e.to_string());
    if acao == "limite-esforco" {
        let limite = gs(corpo, &["limite"]);
        if !limite.is_empty() && !ORDEM_ESFORCO.contains(&limite.as_str()) { return Err(erro("Esforço inválido.")); }
        let alvo = valida_arquivo(&gs(corpo, &["arquivo"]), projetos)?;
        if crate::perfis::dirname(&alvo).to_lowercase() != pasta_agentes_sua().to_lowercase() { return Err(erro("O limite de esforço vale só para os seus agentes.")); }
        let mut d = crate::nucleo::le_dados();
        let mapa = obj_em(&mut d, "limiteEsforcoPorAgente");
        if limite.is_empty() { mapa.shift_remove(&alvo.to_lowercase()); } else { mapa.insert(alvo.to_lowercase(), V::String(limite)); }
        d.as_object_mut().unwrap().shift_remove("limiteEsforcoAgentes");
        crate::nucleo::grava_dados(&d);
        return Ok(());
    }
    if acao == "criar" {
        let dir = pasta_do_escopo(&gs(corpo, &["escopo"]), projetos)?;
        let c = valida_campos(corpo)?;
        let abs = join(&dir, &format!("{}.md", c.nome));
        if std::path::Path::new(&abs).exists() || std::path::Path::new(&format!("{}.desativado", abs)).exists() { return Err(erro("Já existe um agente com esse nome nesta pasta.")); }
        std::fs::create_dir_all(&dir).map_err(io)?;
        return std::fs::write(&abs, monta_agente("", &c)).map_err(io);
    }
    let abs = valida_arquivo(&gs(corpo, &["arquivo"]), projetos)?;
    if !std::path::Path::new(&abs).exists() { return Err(erro("Arquivo do agente não encontrado.")); }
    let grupo = pastas_de_agentes(projetos).into_iter().find(|g| gs(g, &["dir"]).to_lowercase() == crate::perfis::dirname(&abs).to_lowercase());
    if (acao == "ativar" || acao == "desativar") && grupo.as_ref().map(|g| gs(g, &["escopo"]) == "projeto").unwrap_or(false) {
        let g = grupo.unwrap();
        let nome = le_agente(&abs, "projeto", &g["pasta"]).map(|a| gs(&a, &["nome"])).unwrap_or_default();
        if !NOME_AGENTE.is_match(&nome) { return Err(erro("Nome de agente inválido.")); }
        bloqueia_no_projeto(&gs(&g, &["pasta"]), &nome, acao == "desativar")?;
        let sem = abs.trim_end_matches(".desativado").to_string();
        if acao == "ativar" && abs.ends_with(".desativado") && !std::path::Path::new(&sem).exists() { backup_arquivo(&abs); std::fs::rename(&abs, &sem).map_err(io)?; }
        return Ok(());
    }
    if acao == "ativar" || acao == "desativar" {
        let destino = if acao == "ativar" { abs.trim_end_matches(".desativado").to_string() } else if abs.ends_with(".desativado") { abs.clone() } else { format!("{}.desativado", abs) };
        if destino == abs { return Ok(()); }
        if std::path::Path::new(&destino).exists() { return Err(erro("Já existe outro arquivo com esse nome.")); }
        backup_arquivo(&abs);
        return std::fs::rename(&abs, &destino).map_err(io);
    }
    if acao == "apagar" { backup_arquivo(&abs); return std::fs::remove_file(&abs).map_err(io); }
    if acao == "salvar" {
        if std::fs::metadata(&abs).map(|m| m.len() > LIMITE_AGENTE).unwrap_or(false) { return Err(erro("Arquivo grande demais para editar aqui: use o VS Code.")); }
        let original = std::fs::read_to_string(&abs).map_err(io)?;
        let c = valida_campos(corpo)?;
        let sufixo = if abs.ends_with(".desativado") { ".md.desativado" } else { ".md" };
        let novo = join(&crate::perfis::dirname(&abs), &format!("{}{}", c.nome, sufixo));
        let trocou = novo.to_lowercase() != abs.to_lowercase();
        if trocou {
            let b = join(&crate::perfis::dirname(&abs), &c.nome);
            if std::path::Path::new(&format!("{}.md", b)).exists() || std::path::Path::new(&format!("{}.md.desativado", b)).exists() { return Err(erro("Já existe um agente com esse nome nesta pasta.")); }
        }
        backup_arquivo(&abs);
        std::fs::write(&novo, monta_agente(&original, &c)).map_err(io)?;
        if trocou {
            std::fs::remove_file(&abs).map_err(io)?;
            let mut d = crate::nucleo::le_dados();
            let (de, para) = (abs.to_lowercase(), novo.to_lowercase());
            for k in ["limiteEsforcoPorAgente", "esforcoOriginalAgentes"] {
                if let Some(m) = d.get_mut(k).and_then(|x| x.as_object_mut()) { if let Some(v) = m.shift_remove(&de) { m.insert(para.clone(), v); } }
            }
            crate::nucleo::grava_dados(&d);
        }
        return Ok(());
    }
    Err(erro("Ação inválida."))
}
