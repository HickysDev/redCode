// O que entrou em cada versão (antes novidades.js; agora novidades.json, embutido no exe)
use serde_json::Value as V;

pub fn lista() -> V {
    if let Some(f) = crate::config::pasta_fonte() {
        if let Some(v) = std::fs::read_to_string(crate::js::join(&f, "novidades.json")).ok().and_then(|t| crate::js::parse(&t)) { return v; }
    }
    crate::js::parse(include_str!("../../../novidades.json")).unwrap_or(V::Array(vec![]))
}
