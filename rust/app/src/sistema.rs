// Coisas do Windows que a casca usa: iniciar com o Windows, navegador escolhido, atalho no Menu Iniciar, avisos
use servidor::js::*;

pub const AUMID: &str = "RedCode.App";
const CHAVE_RUN: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

fn exe() -> String { std::env::current_exe().map(|p| p.to_string_lossy().to_string()).unwrap_or_default() }
fn reg(args: &[&str]) -> Option<String> { servidor::processo::roda("reg", args, 5000).filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).to_string()) }

// Mesmo nome e mesmo formato que o Electron gravava (não duplica a entrada ao atualizar)
const CHAVE_APROVADO: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
pub fn inicia_com_windows() -> bool {
    let tem = reg(&["query", CHAVE_RUN, "/v", AUMID]).map(|t| t.to_lowercase().contains(&exe().to_lowercase())).unwrap_or(false);
    // Desligado no Gerenciador de Tarefas › Inicializar: o 1º byte do valor fica ímpar (03); conta como desligado
    let desligado = reg(&["query", CHAVE_APROVADO, "/v", AUMID]).and_then(|t| t.split_whitespace().last().and_then(|b| u8::from_str_radix(b.get(..2)?, 16).ok())).map(|b| b % 2 == 1).unwrap_or(false);
    tem && !desligado
}
// Só o Red Code instalado (Red Code.exe, sem PAINEL_FONTE/PAINEL_DADOS) mexe no registro e no Menu Iniciar:
// um build de teste ou rodando pelo código nunca toma o lugar do app que a pessoa usa
pub fn instalado() -> bool {
    let nome = std::env::current_exe().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()));
    nome.as_deref() == Some("Red Code.exe") && servidor::config::pasta_fonte().is_none() && std::env::var("PAINEL_DADOS").is_err()
}
pub fn define_inicia_com_windows(ligar: bool) -> bool {
    if !instalado() { registra("iniciar com o Windows: ignorado fora do Red Code instalado"); return inicia_com_windows(); }
    // Ligar de novo tira a marca de "desligado" do Gerenciador de Tarefas (o Electron fazia o mesmo)
    if ligar { reg(&["add", CHAVE_RUN, "/v", AUMID, "/t", "REG_SZ", "/d", &format!("\"{}\" --oculto", exe()), "/f"]); reg(&["delete", CHAVE_APROVADO, "/v", AUMID, "/f"]); }
    else { reg(&["delete", CHAVE_RUN, "/v", AUMID, "/f"]); }
    inicia_com_windows()
}

// Links web vão para o navegador escolhido em Configurações (dados.json "navegador"); o resto, para o padrão do Windows
pub fn abre_fora(url: &str) {
    let l = url.to_lowercase();
    if l.starts_with("vscode://file/") { abre_padrao(url); return; }
    if !(l.starts_with("http://") || l.starts_with("https://")) { return; }
    let pref = gs(&servidor::nucleo::le_dados(), &["navegador"]);
    let exe = match pref.as_str() { "edge" => Some("msedge.exe"), "chrome" => Some("chrome.exe"), "firefox" => Some("firefox.exe"), _ => None };
    if let Some(e) = exe {
        for h in ["HKCU", "HKLM"] {
            let chave = format!(r"{}\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{}", h, e);
            if let Some(t) = reg(&["query", &chave, "/ve"]) {
                if let Some(c) = t.lines().find_map(|l| l.split_once("REG_SZ").or_else(|| l.split_once("REG_EXPAND_SZ")).map(|(_, v)| v.trim().trim_matches('"').to_string())) {
                    if std::path::Path::new(&c).exists() && std::process::Command::new(&c).arg(url).spawn().is_ok() { return; }
                }
            }
        }
    }
    abre_padrao(url);
}
pub fn abre_padrao(alvo: &str) {
    use std::os::windows::ffi::OsStrExt;
    let w: Vec<u16> = std::ffi::OsStr::new(alvo).encode_wide().chain(Some(0)).collect();
    let abrir: Vec<u16> = std::ffi::OsStr::new("open").encode_wide().chain(Some(0)).collect();
    unsafe { windows_sys::Win32::UI::Shell::ShellExecuteW(std::ptr::null_mut(), abrir.as_ptr(), w.as_ptr(), std::ptr::null(), std::ptr::null(), 1); }
}

// Pergunta com dois botões (true = o primeiro)
pub fn pergunta(titulo: &str, texto: &str, sim: &str, nao: &str) -> bool {
    rfd::MessageDialog::new().set_title(titulo).set_description(texto).set_buttons(rfd::MessageButtons::OkCancelCustom(sim.into(), nao.into())).set_level(rfd::MessageLevel::Warning).show() == rfd::MessageDialogResult::Custom(sim.into())
}
pub fn aviso(titulo: &str, texto: &str) { rfd::MessageDialog::new().set_title(titulo).set_description(texto).set_level(rfd::MessageLevel::Info).show(); }
pub fn escolhe_pasta() -> Option<String> { rfd::FileDialog::new().set_title("Escolher a pasta do projeto").pick_folder().map(|p| p.to_string_lossy().to_string()) }

// Atalho "Red Code.lnk" no Menu Iniciar apontando para este exe (o do Electron apontava para o exe antigo)
pub fn garante_atalho_menu_iniciar() {
    if !instalado() { return; }
    let Ok(ad) = std::env::var("APPDATA") else { return };
    let destino = join(&ad, r"Microsoft\Windows\Start Menu\Programs\Red Code.lnk");
    let _ = std::fs::remove_file(join(&ad, r"Microsoft\Windows\Start Menu\Programs\Painel Claude.lnk"));
    let alvo = exe();
    let script = format!("$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}'); if ($s.TargetPath -ne '{}') {{ $s.TargetPath='{}'; $s.WorkingDirectory='{}'; $s.Description='Red Code'; $s.IconLocation='{},0'; $s.Save() }}",
        destino.replace('\'', "''"), alvo.replace('\'', "''"), alvo.replace('\'', "''"), servidor::perfis::dirname(&alvo).replace('\'', "''"), alvo.replace('\'', "''"));
    let _ = servidor::processo::roda("powershell.exe", &["-NoProfile", "-NonInteractive", "-Command", &script], 20000);
}
pub fn marca_aumid() {
    use std::os::windows::ffi::OsStrExt;
    let w: Vec<u16> = std::ffi::OsStr::new(AUMID).encode_wide().chain(Some(0)).collect();
    unsafe { windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(w.as_ptr()); }
}

// Sem o runtime do WebView2 a janela não abre: explica e oferece o instalador oficial da Microsoft
pub fn confere_webview2() -> bool {
    // Detecção documentada pela Microsoft: a versão ("pv") do runtime no registro, da máquina ou do usuário
    const ID: &str = "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}";
    let chaves = [format!(r"HKLM\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{}", ID), format!(r"HKLM\SOFTWARE\Microsoft\EdgeUpdate\Clients\{}", ID), format!(r"HKCU\Software\Microsoft\EdgeUpdate\Clients\{}", ID)];
    let tem = chaves.iter().any(|c| reg(&["query", c, "/v", "pv"]).map(|t| t.lines().any(|l| l.contains("pv") && !l.trim_end().ends_with("0.0.0.0"))).unwrap_or(false));
    if tem { return true; }
    if pergunta("Red Code", "Este computador não tem o Microsoft Edge WebView2, que o Red Code usa para mostrar a janela.\n\nÉ um componente gratuito da Microsoft (já vem no Windows 11). Quer abrir a página oficial para instalar? Depois é só abrir o Red Code de novo.", "Abrir a página", "Agora não") {
        abre_padrao("https://go.microsoft.com/fwlink/p/?LinkId=2124703");
    }
    false
}

// Log do app (eventos da janela, erros), ao lado do log do servidor
pub fn registra(texto: &str) {
    use std::io::Write;
    let arq = join(&servidor::config::pasta_dados(), "app.log");
    if std::fs::metadata(&arq).map(|m| m.len() > 2 * 1024 * 1024).unwrap_or(false) { let _ = std::fs::rename(&arq, format!("{}.1", arq)); }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(arq) { let _ = writeln!(f, "{} {}", servidor::projetos::data_pt_br(agora_ms()), texto); }
}
