// Arquivos para o editor do painel (editor-arquivos.js): árvore, ler e salvar preservando codificação
// (Windows-1252 no Royal, UTF-8 no resto), BOM e fim de linha; sempre preso dentro da pasta do projeto
use crate::js::*;
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Value as V};

const OCULTAS: &[&str] = &[".git", "node_modules", "vendor"];
const LIMITE_BYTES: u64 = 3 * 1024 * 1024;

#[derive(Debug)]
pub struct Erro { pub status: u16, pub msg: String }
pub fn erro(status: u16, msg: &str) -> Erro { Erro { status, msg: msg.into() } }

// realpath sem o prefixo \\?\ do Windows
pub fn realpath(p: &str) -> std::io::Result<String> {
    let r = std::fs::canonicalize(p)?.to_string_lossy().to_string();
    Ok(if let Some(x) = r.strip_prefix(r"\\?\UNC\") { format!(r"\\{}", x) } else if let Some(x) = r.strip_prefix(r"\\?\") { x.to_string() } else { r })
}
pub fn relativo(raiz: &str, alvo: &str) -> String {
    let a: Vec<&str> = raiz.split('\\').filter(|x| !x.is_empty()).collect();
    let b: Vec<&str> = alvo.split('\\').filter(|x| !x.is_empty()).collect();
    if a.first().map(|x| x.to_lowercase()) != b.first().map(|x| x.to_lowercase()) { return alvo.to_string(); }
    let mut i = 0;
    while i < a.len() && i < b.len() && a[i].to_lowercase() == b[i].to_lowercase() { i += 1; }
    let mut partes: Vec<String> = std::iter::repeat("..".to_string()).take(a.len() - i).collect();
    partes.extend(b[i..].iter().map(|x| x.to_string()));
    partes.join("\\")
}

pub struct Dentro { pub raiz: String, pub real: String, pub rel: String }
pub fn dentro_da_pasta(cwd: &str, caminho: &str, precisa_existir: bool) -> Result<Dentro, Erro> {
    let nao = |e: std::io::Error| if e.kind() == std::io::ErrorKind::NotFound { erro(404, "Arquivo ou pasta não encontrado.") } else { erro(500, &e.to_string()) };
    let raiz = realpath(cwd).map_err(nao)?;
    let alvo = resolve(&raiz, if caminho.is_empty() { "." } else { caminho });
    let real = if precisa_existir { realpath(&alvo).map_err(nao)? } else { join(&realpath(&crate::perfis::dirname(&alvo)).map_err(nao)?, &basename(&alvo)) };
    let rel = relativo(&raiz, &real);
    if rel.starts_with("..") || std::path::Path::new(&rel).is_absolute() { return Err(erro(403, "Fora da pasta do projeto.")); }
    Ok(Dentro { raiz, rel: rel.replace('\\', "/"), real })
}

// localeCompare aproximado: sem acento e sem caixa primeiro
pub fn chave_locale(t: &str) -> String {
    t.chars().map(|c| match c { 'á'|'à'|'â'|'ã'|'ä'|'Á'|'À'|'Â'|'Ã'|'Ä' => 'a', 'é'|'è'|'ê'|'ë'|'É'|'È'|'Ê'|'Ë' => 'e', 'í'|'ì'|'î'|'ï'|'Í'|'Ì'|'Î'|'Ï' => 'i', 'ó'|'ò'|'ô'|'õ'|'ö'|'Ó'|'Ò'|'Ô'|'Õ'|'Ö' => 'o', 'ú'|'ù'|'û'|'ü'|'Ú'|'Ù'|'Û'|'Ü' => 'u', 'ç'|'Ç' => 'c', x => x }).flat_map(|c| c.to_lowercase()).collect()
}
pub fn compara_locale(a: &str, b: &str) -> std::cmp::Ordering {
    const PONTUACAO: &str = "_-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
    // Peso primário de cada caractere: espaço, pontuação (ordem do CLDR), dígitos, letras (sem acento e sem caixa)
    fn peso(c: char) -> (u32, u32) {
        if c.is_whitespace() { return (0, 0); }
        if let Some(i) = PONTUACAO.find(c) { return (1, i as u32); }
        if c.is_ascii_digit() { return (2, c as u32); }
        let base = chave_locale(&c.to_string()).chars().next().unwrap_or(c);
        if base.is_alphabetic() { return (3, base as u32); }
        (4, c as u32)
    }
    let pa: Vec<(u32, u32)> = a.chars().map(peso).collect();
    let pb: Vec<(u32, u32)> = b.chars().map(peso).collect();
    pa.cmp(&pb)
        .then_with(|| chave_locale(a).cmp(&chave_locale(b)))
        // Mesmo texto sem caixa: minúscula vem antes (o "b.cmp(a)" põe a minúscula, de código maior, primeiro)
        .then_with(|| b.cmp(a))
}

pub fn arvore(cwd: &str, dir: &str) -> Result<V, Erro> {
    let d = dentro_da_pasta(cwd, if dir.is_empty() { "." } else { dir }, true)?;
    let mut itens: Vec<(String, bool)> = vec![];
    for e in std::fs::read_dir(&d.real).map_err(|e| erro(500, &e.to_string()))?.flatten() {
        let nome = e.file_name().to_string_lossy().to_string();
        if OCULTAS.contains(&nome.as_str()) { continue; }
        if itens.len() >= 2000 { break; }
        itens.push((nome, e.file_type().map(|t| t.is_dir()).unwrap_or(false)));
    }
    itens.sort_by(|a, b| if a.1 == b.1 { compara_locale(&a.0, &b.0) } else if a.1 { std::cmp::Ordering::Less } else { std::cmp::Ordering::Greater });
    Ok(V::Array(itens.into_iter().map(|(nome, pasta)| json!({ "nome": nome, "tipo": if pasta { "pasta" } else { "arquivo" }, "tamanho": 0 })).collect()))
}

pub fn utf8_valido(buf: &[u8]) -> bool { std::str::from_utf8(buf).is_ok() }
const CP1252: [(u8, u32); 27] = [(0x80, 0x20AC), (0x82, 0x201A), (0x83, 0x0192), (0x84, 0x201E), (0x85, 0x2026), (0x86, 0x2020), (0x87, 0x2021), (0x88, 0x02C6), (0x89, 0x2030), (0x8A, 0x0160), (0x8B, 0x2039), (0x8C, 0x0152), (0x8E, 0x017D), (0x91, 0x2018), (0x92, 0x2019), (0x93, 0x201C), (0x94, 0x201D), (0x95, 0x2022), (0x96, 0x2013), (0x97, 0x2014), (0x98, 0x02DC), (0x99, 0x2122), (0x9A, 0x0161), (0x9B, 0x203A), (0x9C, 0x0153), (0x9E, 0x017E), (0x9F, 0x0178)];
// Os 5 bytes que a tabela não define (81, 8D, 8F, 90, 9D) passam intactos nos dois sentidos
pub fn decodifica_1252(buf: &[u8]) -> String {
    buf.iter().map(|&b| CP1252.iter().find(|(x, _)| *x == b).and_then(|(_, u)| char::from_u32(*u)).unwrap_or(b as char)).collect()
}
pub fn codifica_1252(texto: &str) -> Result<Vec<u8>, Erro> {
    let mut bytes = vec![];
    for (i, linha) in texto.split('\n').enumerate() {
        if i > 0 { bytes.push(0x0A); }
        for ch in linha.chars() {
            let u = ch as u32;
            if let Some((b, _)) = CP1252.iter().find(|(_, x)| *x == u) { bytes.push(*b); }
            else if u <= 0xFF { bytes.push(u as u8); }
            else { return Err(erro(400, &format!("A linha {} tem \"{}\", que não existe na codificação do arquivo (Windows-1252). Troque esse caractere.", i + 1, ch))); }
        }
    }
    Ok(bytes)
}
fn padrao_da_pasta(real: &str) -> &'static str {
    static R1: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)\\royal(\\|$)").unwrap());
    static R2: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)\\royal-worktrees\\").unwrap());
    let ext = extensao(real);
    if (R1.is_match(real) || R2.is_match(real)) && [".php", ".html", ".htm", ".txt", ".js", ".css", ".inc"].contains(&ext.as_str()) { "windows-1252" } else { "utf8" }
}
pub fn extensao(p: &str) -> String { let b = basename(p); match b.rfind('.') { Some(i) if i > 0 => b[i..].to_lowercase(), _ => String::new() } }

pub fn ler(cwd: &str, caminho: &str, forcada: Option<&str>) -> Result<V, Erro> {
    let d = dentro_da_pasta(cwd, caminho, true)?;
    let meta = std::fs::metadata(&d.real).map_err(|e| erro(500, &e.to_string()))?;
    if !meta.is_file() { return Err(erro(400, "Não é um arquivo.")); }
    if meta.len() > LIMITE_BYTES { return Err(erro(413, "Arquivo grande demais para o editor (mais de 3 MB).")); }
    let mut buf = std::fs::read(&d.real).map_err(|e| erro(500, &e.to_string()))?;
    if buf.contains(&0) { return Err(erro(415, "Arquivo binário: o editor só abre texto.")); }
    let bom = buf.starts_with(&[0xEF, 0xBB, 0xBF]);
    if bom { buf.drain(0..3); }
    let so_ascii = !buf.iter().any(|&b| b > 0x7F);
    let mut codificacao = if so_ascii { padrao_da_pasta(&d.real) } else if utf8_valido(&buf) { "utf8" } else { "windows-1252" };
    if let Some(f) = forcada { if f == "utf8" { codificacao = "utf8"; } else if f == "windows-1252" { codificacao = "windows-1252"; } }
    let texto = if codificacao == "windows-1252" { decodifica_1252(&buf) } else { String::from_utf8_lossy(&buf).to_string() };
    let crlf = texto.matches("\r\n").count();
    static LF: Lazy<Regex> = Lazy::new(|| Regex::new(r"(^|[^\r])\n").unwrap());
    let lf = LF.find_iter(&texto).count();
    let eol = if crlf > 0 && lf > 0 { "misto" } else if crlf > 0 { "crlf" } else { "lf" };
    Ok(json!({ "caminho": d.real, "rel": d.rel, "conteudo": texto.replace("\r\n", "\n"), "codificacao": codificacao, "soAscii": so_ascii, "bom": bom, "eol": eol, "mtime": num_f_ms(mtime_ms(&meta)) }))
}
pub fn num_f_ms(m: f64) -> V { serde_json::Number::from_f64(m).map(V::Number).unwrap_or(V::from(0)) }
pub fn conteudo(cwd: &str, caminho: &str) -> Option<String> { ler(cwd, caminho, None).ok().map(|v| s(&v["conteudo"])) }

pub fn salvar(cwd: &str, corpo: &V) -> Result<V, Erro> {
    static GIT: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?i)(^|/)\.git(/|$)").unwrap());
    let d = dentro_da_pasta(cwd, &gs(corpo, &["caminho"]), true)?;
    if GIT.is_match(&d.rel) { return Err(erro(403, "O editor não grava dentro de .git.")); }
    if !corpo["mtimeLido"].is_null() && corpo.get("mtimeLido").is_some() {
        let atual = std::fs::metadata(&d.real).map(|m| mtime_ms(&m)).unwrap_or(0.0);
        if (atual - n(&corpo["mtimeLido"])).abs() > 1.0 { return Err(erro(409, "O arquivo mudou no disco depois que você abriu (talvez o Claude editou). Recarregue antes de salvar.")); }
    }
    let codificacao = gs(corpo, &["codificacao"]);
    if codificacao != "utf8" && codificacao != "windows-1252" { return Err(erro(400, "Codificação desconhecida.")); }
    let texto = s(&corpo["conteudo"]).replace("\r\n", "\n");
    let mut buf = if codificacao == "windows-1252" { codifica_1252(&texto)? } else { texto.into_bytes() };
    if gs(corpo, &["eol"]) == "crlf" { let mut b = Vec::with_capacity(buf.len() + 1024); for x in buf { if x == b'\n' { b.push(b'\r'); } b.push(x); } buf = b; }
    if codificacao == "utf8" && tru(&corpo["bom"]) { let mut b = vec![0xEF, 0xBB, 0xBF]; b.extend(buf); buf = b; }
    let tmp = format!("{}.painel-tmp", d.real);
    std::fs::write(&tmp, &buf).map_err(|e| erro(500, &e.to_string()))?;
    // No Windows o antivírus às vezes segura o arquivo: tenta de novo
    let mut tentativa = 0;
    loop {
        match std::fs::rename(&tmp, &d.real) {
            Ok(_) => break,
            Err(e) => {
                let ocupado = e.kind() == std::io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(32) || e.raw_os_error() == Some(5);
                if tentativa >= 4 || !ocupado { let _ = std::fs::remove_file(&tmp); return Err(erro(500, &e.to_string())); }
                std::thread::sleep(std::time::Duration::from_millis(150));
                tentativa += 1;
            }
        }
    }
    Ok(json!({ "mtime": num_f_ms(std::fs::metadata(&d.real).map(|m| mtime_ms(&m)).unwrap_or(0.0)) }))
}

// Node para o "node --check": o do sistema ou o portátil baixado pelo app (o exe do Red Code não é Node)
pub fn node_exe() -> Option<String> {
    let portatil = join(&join(&crate::config::pasta_local(), "node"), "node.exe");
    if std::path::Path::new(&portatil).exists() { return Some(portatil); }
    for p in std::env::var("PATH").unwrap_or_default().split(';') {
        if p.is_empty() { continue; }
        let c = join(p, "node.exe");
        if std::path::Path::new(&c).is_file() { return Some(c); }
    }
    let padrao = r"C:\Program Files\nodejs\node.exe";
    if std::path::Path::new(padrao).exists() { Some(padrao.into()) } else { None }
}
fn php_do_sistema() -> String { if std::path::Path::new(r"C:\xampp\php\php.exe").exists() { r"C:\xampp\php\php.exe".into() } else { "php".into() } }

pub fn diagnosticos(cwd: &str, caminho: &str) -> Result<V, Erro> {
    let d = dentro_da_pasta(cwd, caminho, true)?;
    let ext = extensao(&d.real);
    let (cmd, args): (String, Vec<String>) = if ext == ".php" { (php_do_sistema(), vec!["-l".into(), "-d".into(), "display_errors=1".into(), d.real.clone()]) }
        else if [".js", ".cjs", ".mjs"].contains(&ext.as_str()) {
            match node_exe() { Some(n) => (n, vec!["--check".into(), d.real.clone()]), None => return Ok(json!({ "verificado": false, "erros": [], "aviso": "Sem Node instalado neste computador: a verificação de JS não está disponível." })) }
        } else { return Ok(json!({ "verificado": false, "erros": [] })) };
    let mut c = std::process::Command::new(&cmd);
    c.args(&args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    let filho = match crate::processo::sem_janela(&mut c).spawn() { Ok(f) => f, Err(_) => return Ok(json!({ "verificado": false, "erros": [], "aviso": format!("Não achei {}.", cmd) })) };
    let Some((saida, _)) = crate::processo::espera_com_prazo_parcial(filho, 10000) else { return Ok(json!({ "verificado": false, "erros": [] })) };
    let texto = format!("{}\n{}", String::from_utf8_lossy(&saida.stdout), String::from_utf8_lossy(&saida.stderr));
    let falha = !saida.status.success();
    let mut erros: Vec<V> = vec![];
    if ext == ".php" {
        static RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?:PHP )?(Parse error|Fatal error|Warning|Deprecated):\s*(.+?) in .+? on line (\d+)").unwrap());
        for m in RE.captures_iter(&texto) {
            let msg = format!("{}: {}", &m[1], &m[2]);
            let linha: i64 = m[3].parse().unwrap_or(0);
            if !erros.iter().any(|e| n(&e["linha"]) as i64 == linha && s(&e["mensagem"]) == msg) { erros.push(json!({ "linha": linha, "mensagem": msg })); }
        }
    } else if falha {
        static L: Lazy<Regex> = Lazy::new(|| Regex::new(r":(\d+)\s*\r?\n").unwrap());
        static M: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?m)^(SyntaxError|ReferenceError|TypeError)[^\r\n]*").unwrap());
        let linha: i64 = L.captures(&texto).and_then(|c| c[1].parse().ok()).unwrap_or(1);
        let msg = M.find(&texto).map(|m| m.as_str().to_string()).unwrap_or_else(|| texto.trim().lines().last().unwrap_or("").to_string());
        erros.push(json!({ "linha": if linha == 0 { 1 } else { linha }, "mensagem": msg }));
    }
    Ok(json!({ "verificado": true, "erros": erros }))
}

// Busca de texto nos arquivos da pasta (Ctrl+Shift+F)
pub fn buscar(cwd: &str, consulta: &str, caso: bool, regex: bool) -> Result<V, Erro> {
    if consulta.is_empty() { return Ok(json!({ "total": 0, "arquivos": 0, "itens": [], "cortado": false })); }
    let padrao = if regex { consulta.to_string() } else { fancy_regex::escape(consulta).to_string() };
    let er = fancy_regex::RegexBuilder::new(&padrao).case_insensitive(!caso).build().map_err(|_| erro(400, "Expressão regular inválida."))?;
    let raiz = resolve(".", cwd);
    let limite = std::time::Instant::now() + std::time::Duration::from_secs(8);
    struct Busca<'a> { er: &'a fancy_regex::Regex, raiz: String, limite: std::time::Instant, itens: Vec<V>, achados: std::collections::HashSet<String>, cortado: bool, visitados: usize }
    // Profundidade primeiro, entrando na pasta assim que ela aparece (como o JS)
    fn anda(b: &mut Busca, dir: &str) {
        let Ok(entradas) = std::fs::read_dir(dir) else { return };
        if std::time::Instant::now() > b.limite { b.cortado = true; return; }
        for e in entradas.flatten() {
            if b.cortado { return; }
            if std::time::Instant::now() > b.limite { b.cortado = true; return; }
            let nome = e.file_name().to_string_lossy().to_string();
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() { if !OCULTAS.contains(&nome.as_str()) { anda(b, &join(dir, &nome)); } continue; }
            b.visitados += 1;
            if !t.is_file() || b.visitados > 20000 { if b.visitados > 20000 { b.cortado = true; } continue; }
            let abs = join(dir, &nome);
            if e.metadata().map(|m| m.len() > 1_000_000).unwrap_or(true) { continue; }
            let Ok(buf) = std::fs::read(&abs) else { continue };
            if buf[..buf.len().min(4000)].contains(&0) { continue; }
            let texto = if utf8_valido(&buf) { String::from_utf8_lossy(&buf).to_string() } else { decodifica_1252(&buf) };
            for (k, linha) in texto.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).enumerate() {
                if !b.er.is_match(linha).unwrap_or(false) { continue; }
                let rel = relativo(&b.raiz, &abs).replace('\\', "/");
                b.achados.insert(rel.clone());
                if b.itens.len() >= 500 { b.cortado = true; return; }
                b.itens.push(json!({ "arquivo": rel, "linha": k + 1, "texto": fatia(linha.trim(), 200) }));
            }
        }
    }
    let mut b = Busca { er: &er, raiz: raiz.clone(), limite, itens: vec![], achados: Default::default(), cortado: false, visitados: 0 };
    anda(&mut b, &raiz);
    let (itens, achados, cortado) = (b.itens, b.achados, b.cortado);
    Ok(json!({ "total": itens.len(), "arquivos": achados.len(), "itens": itens, "cortado": cortado }))
}

#[cfg(test)]
mod testes {
    // Mesma ordem que o localeCompare do Node dá para esta lista (conferido com node -e)
    #[test]
    fn ordem_igual_ao_locale_compare() {
        let mut l = vec!["login_erro.png", "login.jpg", "Views.sql", "views_tsbox.sql", "a-b", "a_b", "a.b", "A", "a", "Ação", "acao", "b1", "b10", "b2"];
        l.sort_by(|a, b| super::compara_locale(a, b));
        assert_eq!(l, vec!["a", "A", "a_b", "a-b", "a.b", "acao", "Ação", "b1", "b10", "b2", "login_erro.png", "login.jpg", "views_tsbox.sql", "Views.sql"]);
    }
}
