// Chat do painel (chat.js): conversa com o Claude Code falando o protocolo stream-json do claude.exe direto.
// Parte de consulta usada pelo núcleo; o processo e o protocolo ficam em chat_processo.rs
use crate::js::*;
use serde_json::{json, Value as V};

pub fn eh_chat(cwd: &str) -> bool { !cwd.is_empty() && resolve(".", cwd).to_lowercase() == resolve(".", &crate::config::chat_dir()).to_lowercase() }

// Retrato das conversas iniciadas pelo painel (o chat.estado() do JS)
pub fn estado() -> Vec<V> { crate::chat_processo::estado() }

// Mensagens entregues à fila e ainda não vistas no transcript: tira as que já chegaram e devolve o resto
pub fn poda_enfileiradas(sessao: &str, chegou: &dyn Fn(&V) -> bool) -> Option<Vec<V>> { crate::chat_processo::poda_enfileiradas(sessao, chegou) }

pub fn vazio() -> V { json!([]) }
