// servidor.log na pasta de dados (o console.log do Node ia para lá pelo app desktop); fica com no máximo 2 MB
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use std::io::Write;

static TRAVA: Lazy<Mutex<()>> = Lazy::new(Default::default);
pub fn arquivo() -> String { crate::js::join(&crate::config::pasta_dados(), "servidor.log") }
pub fn linha(texto: &str) {
    let _g = TRAVA.lock();
    let arq = arquivo();
    if std::fs::metadata(&arq).map(|m| m.len() > 2 * 1024 * 1024).unwrap_or(false) { let _ = std::fs::rename(&arq, format!("{}.1", arq)); }
    let _ = std::fs::create_dir_all(crate::config::pasta_dados());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&arq) {
        let _ = writeln!(f, "[{}] {}", crate::projetos::data_pt_br(crate::js::agora_ms()), texto);
    }
}
