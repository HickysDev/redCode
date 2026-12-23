// Ponte com a casca do app (o window.painelDesktop do preload do Electron): a página chama /api/desktop e o app,
// que roda no mesmo processo, atende. Rodando só o servidor (--servidor), não há casca e tudo responde null.
use crate::http::*;
use serde_json::{json, Value as V};

// (janela que pediu, ação, dados) -> valor
pub static PONTE: once_cell::sync::OnceCell<Box<dyn Fn(&str, &str, &V) -> V + Send + Sync>> = once_cell::sync::OnceCell::new();

pub fn rota(p: &Pedido) -> Resposta {
    if !p.post() { return Resposta::erro(405, "use POST"); }
    if !confiavel(p) { return recusado(); }
    let corpo = match p.json(100_000) { Ok(v) => v, Err(e) => return Resposta::erro(400, &e) };
    let janela = p.h("x-janela").unwrap_or("principal").to_string();
    let acao = crate::js::gs(&corpo, &["acao"]);
    let valor = match PONTE.get() { Some(f) => f(&janela, &acao, &corpo), None => V::Null };
    ok(json!({ "valor": valor }))
}
