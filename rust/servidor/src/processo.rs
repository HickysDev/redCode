// Processos filhos: sem janela de console (windowsHide do Node) e com prazo (timeout do execFile)
use std::io::Read;
use std::process::{Child, Command, ExitStatus, Output};
use std::time::{Duration, Instant};

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn sem_janela(c: &mut Command) -> &mut Command {
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; c.creation_flags(CREATE_NO_WINDOW); }
    c
}

fn le_tudo<R: Read + Send + 'static>(r: Option<R>) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || { let mut v = vec![]; if let Some(mut r) = r { let _ = r.read_to_end(&mut v); } v })
}

// Espera o filho até o prazo; estourou, mata (com a árvore) e devolve o que veio + true
pub fn espera_com_prazo_parcial(mut filho: Child, prazo_ms: u64) -> Option<(Output, bool)> {
    let out = le_tudo(filho.stdout.take());
    let err = le_tudo(filho.stderr.take());
    let inicio = Instant::now();
    let mut cortado = false;
    let status: ExitStatus = loop {
        match filho.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => {
                if inicio.elapsed() > Duration::from_millis(prazo_ms) {
                    cortado = true;
                    mata_arvore(filho.id());
                    let _ = filho.kill();
                    break filho.wait().ok()?;
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(_) => return None,
        }
    };
    Some((Output { status, stdout: out.join().unwrap_or_default(), stderr: err.join().unwrap_or_default() }, cortado))
}
pub fn espera_com_prazo(filho: Child, prazo_ms: u64) -> Option<Output> {
    match espera_com_prazo_parcial(filho, prazo_ms) { Some((o, false)) => Some(o), _ => None }
}

// execFile(exe, args, { timeout }): saída se terminou bem dentro do prazo
pub fn roda(exe: &str, args: &[&str], prazo_ms: u64) -> Option<Output> {
    let mut c = Command::new(exe);
    c.args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    let filho = sem_janela(&mut c).spawn().ok()?;
    espera_com_prazo(filho, prazo_ms)
}

// taskkill /T /F: o processo e os filhos dele
pub fn mata_arvore(pid: u32) {
    let _ = sem_janela(Command::new("taskkill").args(["/T", "/F", "/PID", &pid.to_string()]))
        .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
}
