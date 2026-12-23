// Arquivos da página e das bibliotecas. No exe vêm embutidos (comprimidos) e são extraídos uma vez para
// %LOCALAPPDATA%\Red Code\ativos\<versão>\ (a memória fica leve); rodando pelo clone, vêm da pasta do repositório.
use crate::http::Resposta;
use crate::js::*;
use once_cell::sync::Lazy;
use std::io::Read;

static EMBUTIDO: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ativos.bin"));
fn pasta_ativos() -> String { join(&join(&crate::config::pasta_local(), "ativos"), crate::config::versao()) }

// Extrai o pacote (se ainda não foi) e apaga o de versões antigas. Devolve a pasta de onde servir
static RAIZ: Lazy<Option<String>> = Lazy::new(|| {
    if let Some(f) = crate::config::pasta_fonte() { return Some(f); }
    let pasta = pasta_ativos();
    let pronto = join(&pasta, ".pronto");
    if !std::path::Path::new(&pronto).exists() {
        let mut cru = vec![];
        if flate2::read::DeflateDecoder::new(EMBUTIDO).read_to_end(&mut cru).is_err() || cru.is_empty() { return None; }
        let tmp = format!("{}.parcial", pasta);
        let _ = std::fs::remove_dir_all(&tmp);
        let mut i = 0usize;
        let le_u32 = |b: &[u8], i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize;
        while i + 4 <= cru.len() {
            let tn = le_u32(&cru, i); i += 4;
            let nome = String::from_utf8_lossy(&cru[i..i + tn]).to_string(); i += tn;
            let tb = le_u32(&cru, i); i += 4;
            let destino = join(&tmp, &nome.replace('/', "\\"));
            let _ = std::fs::create_dir_all(crate::perfis::dirname(&destino));
            let _ = std::fs::write(&destino, &cru[i..i + tb]);
            i += tb;
        }
        let _ = std::fs::remove_dir_all(&pasta);
        if std::fs::rename(&tmp, &pasta).is_err() { return None; }
        let _ = std::fs::write(&pronto, "");
    }
    // Versões antigas do pacote: só ocupam espaço
    if let Ok(l) = std::fs::read_dir(join(&crate::config::pasta_local(), "ativos")) {
        for e in l.flatten() { if e.file_name().to_string_lossy() != crate::config::versao() { let _ = std::fs::remove_dir_all(e.path()); } }
    }
    Some(pasta)
});
pub fn raiz() -> Option<String> { RAIZ.clone() }
fn le(rel: &str) -> Option<Vec<u8>> {
    if rel.split('/').any(|p| p == ".." || p.is_empty()) { return None; }
    std::fs::read(join(&raiz()?, &rel.replace('/', "\\"))).ok()
}
// Arquivo da raiz do app (index.html, editor.js, .ps1...)
pub fn arquivo(nome: &str) -> Option<Vec<u8>> { le(nome) }
pub fn caminho(nome: &str) -> Option<String> { let c = join(&raiz()?, &nome.replace('/', "\\")); if std::path::Path::new(&c).exists() { Some(c) } else { None } }
// Arquivo de node_modules (Monaco, xterm...)
pub fn modulo(rel: &str) -> Option<Vec<u8>> { le(&format!("node_modules/{}", rel)) }
// Prettier na página (a formatação saiu do servidor): /vendor/prettier/<arquivo>
pub fn vendor_extra(c: &str) -> Option<Resposta> {
    let rel = c.strip_prefix("/vendor/prettier/")?;
    if rel.contains('/') || !rel.ends_with(".js") { return None; }
    let b = arquivo(&format!("vendor/prettier/{}", rel))?;
    Some(Resposta::bytes(200, "text/javascript; charset=utf-8", b, &[("Cache-Control", "max-age=86400"), ("X-Content-Type-Options", "nosniff")]))
}
