// Onde ficam as coisas (o que o server.js lia de process.env e __dirname)
use crate::js::join;
use once_cell::sync::Lazy;

pub fn porta() -> u16 { std::env::var("PAINEL_PORTA").ok().and_then(|p| p.parse().ok()).unwrap_or(4317) }
// %APPDATA%\Red Code (ou PAINEL_DADOS): dados do app, iguais aos do Electron
pub fn pasta_dados() -> String {
    static P: Lazy<String> = Lazy::new(|| std::env::var("PAINEL_DADOS").ok().filter(|x| !x.is_empty()).unwrap_or_else(|| join(&crate::perfis::appdata(), "Red Code")));
    P.clone()
}
// %LOCALAPPDATA%\Red Code: binários baixados (claude.exe, node portátil), que não precisam ir no perfil móvel
pub fn pasta_local() -> String {
    join(&std::env::var("LOCALAPPDATA").unwrap_or_else(|_| crate::perfis::appdata()), "Red Code")
}
// Pasta das conversas "Chat" (sem ferramentas): sempre a mesma, calculada do APPDATA
pub fn chat_dir() -> String { join(&join(&std::env::var("APPDATA").unwrap_or_else(|_| crate::perfis::home()), "Red Code"), "chat") }
pub fn pasta_sonda() -> String { join(&join(&std::env::var("APPDATA").unwrap_or_else(|_| crate::perfis::home()), "Red Code"), "sonda") }
pub fn versao() -> &'static str { env!("CARGO_PKG_VERSION") }
// Rodando de um clone (cargo run): os arquivos da página vêm da pasta do repositório; no exe, embutidos
pub fn pasta_fonte() -> Option<String> { std::env::var("PAINEL_FONTE").ok().filter(|x| !x.is_empty()) }
