// PowerShell que fica ligado enquanto a tela usa (midia.ps1, video-navegador.ps1): uma linha JSON por leitura.
// 60 s sem uso, desliga; caindo sozinho, religa mais tarde (cada falha seguida espera mais, até 5 min)
use crate::js::*;
use parking_lot::Mutex;
use serde_json::Value as V;
use std::io::{BufRead, Write};
use std::sync::Arc;

pub struct Leitor {
    script: &'static str,
    ao_ler: Box<dyn Fn(V) + Send + Sync>,
    ao_desligar: Box<dyn Fn() + Send + Sync>,
    estado: Mutex<Estado>,
}
struct Estado { stdin: Option<std::process::ChildStdin>, pid: u32, geracao: u64, ultimo_uso: f64, falhas: u32, espera_religar: f64 }

impl Leitor {
    pub fn novo(script: &'static str, ao_ler: Box<dyn Fn(V) + Send + Sync>, ao_desligar: Box<dyn Fn() + Send + Sync>) -> Arc<Leitor> {
        let l = Arc::new(Leitor { script, ao_ler, ao_desligar, estado: Mutex::new(Estado { stdin: None, pid: 0, geracao: 0, ultimo_uso: 0.0, falhas: 0, espera_religar: 0.0 }) });
        // Vigia de ociosidade: um timer só para o leitor
        let fraco = Arc::downgrade(&l);
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_secs(5));
            let Some(l) = fraco.upgrade() else { return };
            let ocioso = { let e = l.estado.lock(); e.stdin.is_some() && agora_ms() - e.ultimo_uso > 60000.0 };
            if ocioso { l.desliga(); }
        });
        l
    }
    pub fn ligado(&self) -> bool { self.estado.lock().stdin.is_some() }
    pub fn usado(self: &Arc<Self>) { self.estado.lock().ultimo_uso = agora_ms(); self.liga(); }
    fn liga(self: &Arc<Self>) {
        let mut e = self.estado.lock();
        if e.stdin.is_some() || agora_ms() < e.espera_religar { return; }
        let Some(script) = crate::estaticos::caminho(self.script) else { return };
        let mut c = std::process::Command::new("powershell.exe");
        c.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", &script]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
        let Ok(mut filho) = crate::processo::sem_janela(&mut c).spawn() else { return };
        e.geracao += 1;
        let geracao = e.geracao;
        e.stdin = filho.stdin.take();
        e.pid = filho.id();
        let saida = filho.stdout.take().unwrap();
        drop(e);
        let eu = self.clone();
        std::thread::spawn(move || {
            for linha in std::io::BufReader::new(saida).lines().map_while(Result::ok) {
                if eu.estado.lock().geracao != geracao { break; }
                let Some(o) = parse(linha.trim()) else { continue };
                eu.estado.lock().falhas = 0;
                (eu.ao_ler)(o);
            }
            let _ = filho.wait();
            let mut e = eu.estado.lock();
            if e.geracao != geracao { return; }
            e.stdin = None;
            if agora_ms() - e.ultimo_uso < 60000.0 { e.falhas += 1; e.espera_religar = agora_ms() + (5000.0 * 2f64.powi(e.falhas as i32 - 1)).min(300000.0); }
            drop(e);
            (eu.ao_desligar)();
        });
    }
    pub fn desliga(&self) {
        let (stdin, pid) = { let mut e = self.estado.lock(); if e.stdin.is_none() { return; } e.geracao += 1; (e.stdin.take(), e.pid) };
        drop(stdin);
        std::thread::spawn(move || { std::thread::sleep(std::time::Duration::from_secs(3)); crate::processo::mata_arvore(pid); });
        (self.ao_desligar)();
    }
    pub fn escreve(&self, linha: &str) -> bool {
        let mut e = self.estado.lock();
        match e.stdin.as_mut() { Some(s) => s.write_all(format!("{}\n", linha).as_bytes()).and_then(|_| s.flush()).is_ok(), None => false }
    }
}
