// Red Code: casca Tauri (janela, bandeja, atalho global, atualização) com o servidor no mesmo processo
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod atualizacao;
mod clipe;
mod janelas;
mod migracao;
mod navegador;
mod sistema;

use serde_json::{json, Value as V};
use servidor::js::*;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

pub fn num_f(f: f64) -> V { servidor::transcript::num_f(f) }
const ATALHO_PADRAO: &str = "Control+Shift+Space";
static ATALHO: once_cell::sync::Lazy<parking_lot::Mutex<String>> = once_cell::sync::Lazy::new(Default::default);
fn arq_atalhos() -> String { join(&servidor::config::pasta_dados(), "atalhos.json") }
fn le_atalho() -> String { std::fs::read_to_string(arq_atalhos()).ok().and_then(|t| parse(&t)).and_then(|j| j["janela"].as_str().map(|x| x.to_string())).unwrap_or_else(|| ATALHO_PADRAO.into()) }
// Troca o atalho de mostrar/esconder; se o novo não registrar (em uso por outro programa), volta ao anterior
fn registra_atalho(app: &AppHandle, novo: &str) -> bool {
    let gs_ = app.global_shortcut();
    let antes = ATALHO.lock().clone();
    if !antes.is_empty() { let _ = gs_.unregister(antes.as_str()); }
    *ATALHO.lock() = String::new();
    if novo.is_empty() { return true; }
    if gs_.register(novo).is_ok() { *ATALHO.lock() = novo.into(); return true; }
    sistema::registra(&format!("atalho {} não registrou (em uso por outro programa?)", novo));
    if !antes.is_empty() && antes != novo && gs_.register(antes.as_str()).is_ok() { *ATALHO.lock() = antes; }
    false
}

// Menu da bandeja (refeito quando o navegador do Claude abre ou fecha)
fn menu_bandeja(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let abrir = MenuItem::with_id(app, "abrir", "Abrir o Red Code", true, None::<&str>)?;
    let nav = MenuItem::with_id(app, "navegador", "Mostrar o navegador do Claude", true, None::<&str>)?;
    let inicio = CheckMenuItem::with_id(app, "inicio", "Iniciar com o Windows", true, sistema::inicia_com_windows(), None::<&str>)?;
    let sair = MenuItem::with_id(app, "sair", "Sair", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let mut itens: Vec<&dyn tauri::menu::IsMenuItem<tauri::Wry>> = vec![&abrir];
    if navegador::aberto() { itens.push(&nav); }
    itens.extend([&sep1 as &dyn tauri::menu::IsMenuItem<tauri::Wry>, &inicio, &sep2, &sair]);
    Menu::with_items(app, &itens)
}
fn atualiza_bandeja(app: &AppHandle) {
    if let (Some(t), Ok(m)) = (app.tray_by_id("bandeja"), menu_bandeja(app)) { let _ = t.set_menu(Some(m)); }
}
fn monta_bandeja(app: &AppHandle) -> tauri::Result<()> {
    TrayIconBuilder::with_id("bandeja").icon(app.default_window_icon().unwrap().clone()).tooltip("Red Code").menu(&menu_bandeja(app)?).show_menu_on_left_click(false)
        .on_menu_event(move |app, ev| match ev.id().as_ref() {
            "abrir" => janelas::mostra(app),
            "navegador" => navegador::mostra(),
            "inicio" => { sistema::define_inicia_com_windows(!sistema::inicia_com_windows()); atualiza_bandeja(app); }
            "sair" => { let a = app.clone(); std::thread::spawn(move || sai_com_confirmacao(&a)); }
            _ => {}
        })
        .on_tray_icon_event(|t, ev| { if let TrayIconEvent::Click { button: MouseButton::Left, .. } = ev { janelas::mostra(t.app_handle()); } })
        .build(app)?;
    Ok(())
}

// Sair encerra o servidor, as conversas e os terminais: pergunta antes se há algo vivo
fn sai_com_confirmacao(app: &AppHandle) {
    let vivas = servidor::chat::estado().iter().filter(|c| gt(c, &["vivo"]) || ["rodando", "parando"].contains(&gs(c, &["status"]).as_str())).count();
    let terminais = servidor::terminal::quantos();
    if vivas > 0 || terminais > 0 {
        janelas::mostra(app);
        let partes: Vec<String> = [if vivas > 0 { format!("{} conversa(s) com processo do Claude aberto", vivas) } else { String::new() }, if terminais > 0 { format!("{} terminal(is) aberto(s)", terminais) } else { String::new() }].into_iter().filter(|x| !x.is_empty()).collect();
        if !sistema::pergunta("Red Code", &format!("{}.\n\nSair encerra esses processos e o que estiver rodando nos terminais. Para só esconder a janela, feche-a pelo X.", partes.join(" e ")), "Sair mesmo assim", "Cancelar") { return; }
    }
    sai(app, false);
}
fn sai(app: &AppHandle, reabrir: bool) {
    // Editor com alteração não salva: "Continuar editando" cancela a saída (e a reabertura)
    if !janelas::filhas_podem_fechar(app) { return; }
    *janelas::SAINDO.lock() = true;
    navegador::destroi();
    if let Some(j) = janelas::principal(app) { janelas::guarda_janela(&j); }
    servidor::extensoes::encerra_todas();
    let instalou = atualizacao::aplica();
    if reabrir || instalou {
        // O novo espera este processo sair (senão bate na instância única e na porta) e lê o perfil de novo
        if let Ok(exe) = std::env::current_exe() {
            let mut cmd = std::process::Command::new(exe);
            cmd.args(["--apos", &std::process::id().to_string()]);
            for k in ENV_DO_PERFIL.lock().iter() { cmd.env_remove(k); }
            let _ = cmd.spawn();
        }
    }
    app.exit(0);
}

// A ponte da página (window.painelDesktop)
fn ponte(app: AppHandle) -> Box<dyn Fn(&str, &str, &V) -> V + Send + Sync> {
    Box::new(move |janela, acao, c| {
        let principal = janela == "principal";
        match acao {
            "mostrar" => { if principal { janelas::mostra(&app); } V::Null }
            "pode-fechar" => { janelas::resposta_fechar(janela, gt(c, &["sujo"])); V::Null }
            "carregou" => { if principal { migracao::pagina_carregou(&app); } V::Null }
            "escolher-pasta" => if principal { sistema::escolhe_pasta().map(V::String).unwrap_or(V::Null) } else { V::Null },
            "inicio-windows" => V::Bool(principal && sistema::inicia_com_windows()),
            "define-inicio-windows" => V::Bool(if principal { sistema::define_inicia_com_windows(gt(c, &["ligar"])) } else { sistema::inicia_com_windows() }),
            "abrir-logs" => { if principal { sistema::abre_padrao(&servidor::config::pasta_dados()); } V::Bool(principal) }
            "atalho-janela" => {
                if !principal { return V::Null; }
                if c.get("novo").is_none() { let a = ATALHO.lock().clone(); return json!({ "atalho": if a.is_empty() { le_atalho() } else { a }, "padrao": ATALHO_PADRAO }); }
                let pedido = gs(c, &["novo"]);
                let ok_ = registra_atalho(&app, &pedido);
                if ok_ { let _ = std::fs::write(arq_atalhos(), json!({ "janela": pedido }).to_string()); }
                json!({ "ok": ok_, "atalho": ATALHO.lock().clone(), "padrao": ATALHO_PADRAO })
            }
            "atualizacao-estado" => if principal { atualizacao::estado() } else { V::Null },
            "atualizacao-acao" => {
                if !principal { return V::Null; }
                match gs(c, &["a"]).as_str() {
                    "versoes" => atualizacao::versoes(),
                    "verificar" => { let r = atualizacao::verifica(); let mut e = atualizacao::estado(); for (k, v) in r.as_object().unwrap() { set(&mut e, k, v.clone()); } set(&mut e, "versaoApp", json!(atualizacao::versao())); e }
                    "baixar" => { atualizacao::baixa(); atualizacao::estado() }
                    "dispensar" => { atualizacao::dispensa(); atualizacao::estado() }
                    "reiniciar" => { let a = app.clone(); std::thread::spawn(move || { sai_com_confirmacao_reabrindo(&a); }); atualizacao::estado() }
                    _ => atualizacao::estado(),
                }
            }
            "clipe-solta-em" => {
                if !principal { return V::Bool(false); }
                let b = &c["b"];
                let (x, y, w, h) = (n(&b["x"]).round(), n(&b["y"]).round(), n(&b["width"]).round().clamp(192.0, 1600.0), n(&b["height"]).round().clamp(108.0, 1200.0));
                *janelas::POSICAO_CLIPE.lock() = Some((x, y, w, h, agora_ms()));
                V::Bool(true)
            }
            "clipe-proporcao" => match app.get_webview_window(janela) { Some(j) if janela.starts_with("clipe-") => V::Bool(clipe::proporcao(&j, n(&c["r"]))), _ => V::Bool(false) },
            _ => V::Null,
        }
    })
}
fn sai_com_confirmacao_reabrindo(app: &AppHandle) {
    let vivas = servidor::chat::estado().iter().filter(|c| gt(c, &["vivo"])).count();
    if (vivas > 0 || servidor::terminal::quantos() > 0) && !sistema::pergunta("Red Code", "Há conversas ou terminais abertos. Reiniciar agora encerra esses processos.", "Reiniciar", "Cancelar") { return; }
    sai(app, true);
}

// Variáveis que vieram do perfil ativo (não do ambiente do Windows): a reabertura não as herda
static ENV_DO_PERFIL: once_cell::sync::Lazy<parking_lot::Mutex<Vec<String>>> = once_cell::sync::Lazy::new(Default::default);
fn espera_processo(pid: u32, ms: u32) {
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
    unsafe {
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if h.is_null() { return; }
        WaitForSingleObject(h, ms);
        windows_sys::Win32::Foundation::CloseHandle(h);
    }
}

fn main() {
    // SSH_ASKPASS do "preparar servidor remoto": o próprio exe entrega a senha que o servidor passou ao filho
    if std::env::var("REDCODE_ASKPASS").ok().as_deref() == Some("1") { print!("{}", std::env::var("REDCODE_SENHA_SSH").unwrap_or_default()); return; }
    // Perfil ativo (conta do Claude + identidade do Git): entra no ambiente antes de qualquer thread
    let ativo = servidor::perfis::le_ou_vazio()["ativo"].as_str().unwrap_or("padrao").to_string();
    // Reabertura pelo próprio app (atualização, troca de perfil): espera o processo anterior terminar
    let args: Vec<String> = std::env::args().collect();
    if let Some(pid) = args.iter().position(|a| a == "--apos").and_then(|i| args.get(i + 1)).and_then(|p| p.parse::<u32>().ok()) { espera_processo(pid, 30000); }
    for (k, v) in servidor::perfis::env_do_perfil(&ativo) { if std::env::var(&k).is_err() || k == "PAINEL_PERFIL" || k == "DISABLE_AUTOUPDATER" { ENV_DO_PERFIL.lock().push(k.clone()); std::env::set_var(k, v); } }
    std::env::remove_var("ELECTRON_RUN_AS_NODE");
    let porta = servidor::config::porta();
    if args.iter().any(|a| a == "--servidor") {
        servidor::prepara();
        let rt = tokio::runtime::Runtime::new().expect("tokio");
        if let Err(e) = rt.block_on(servidor::sobe(porta)) { eprintln!("servidor: {}", e); std::process::exit(1); }
        return;
    }
    sistema::marca_aumid();
    if !sistema::confere_webview2() { return; }
    let oculto = args.iter().any(|a| a == "--oculto");
    atualizacao::limpa_exe_antigo();
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, argv, _| {
            // Abrir de novo traz a janela; "--sair" pede ao app aberto para sair (com a mesma confirmação da bandeja)
            if argv.iter().any(|a| a == "--sair") { let a = app.clone(); std::thread::spawn(move || sai_com_confirmacao(&a)); } else { janelas::mostra(app); }
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().with_handler(|app, _atalho, ev| { if ev.state() == ShortcutState::Pressed { janelas::alterna(app); } }).build())
        .setup(move |app| {
            let h = app.handle().clone();
            let _ = servidor::desktop::PONTE.set(ponte(h.clone()));
            let h2 = h.clone();
            let _ = atualizacao::AO_MUDAR.set(Box::new(move |e| janelas::avisa(&h2, "principal", "atualizacao", e)));
            let h3 = h.clone();
            let _ = servidor::reinicio::AO_REINICIAR.set(Box::new(move |encerrar| sai(&h3, !encerrar)));
            navegador::registra(&h);
            let h4 = h.clone();
            let _ = navegador::AO_MUDAR.set(Box::new(move || { let a = h4.clone(); let _ = h4.run_on_main_thread(move || atualiza_bandeja(&a)); }));
            // O servidor sobe antes da janela: a página já encontra a API pronta. A porta pode estar sendo liberada pelo
            // Red Code anterior (atualização, troca de versão): espera até 20 s antes de desistir
            let (tx, rx) = std::sync::mpsc::channel();
            tauri::async_runtime::spawn(async move {
                let mut ultimo = String::new();
                for _ in 0..40 {
                    match tokio::net::TcpListener::bind(("127.0.0.1", porta)).await {
                        Ok(o) => { drop(o); let _ = tx.send(Ok(())); if let Err(e) = servidor::sobe(porta).await { sistema::registra(&format!("servidor: {}", e)); } return; }
                        Err(e) => { ultimo = e.to_string(); tokio::time::sleep(std::time::Duration::from_millis(500)).await; }
                    }
                }
                let _ = tx.send(Err(ultimo));
            });
            if let Ok(Err(e)) = rx.recv_timeout(std::time::Duration::from_secs(30)) {
                // Outro Red Code na porta (ex.: o antigo aberto pelo atalho): diz qual, para a pessoa fechar o certo
                let outro = ureq::get(&format!("http://127.0.0.1:{}/api/versao", porta)).set("X-Painel", "1").timeout(std::time::Duration::from_secs(3)).call().ok()
                    .and_then(|r| r.into_json::<V>().ok()).map(|v| gs(&v, &["versaoApp"])).filter(|v| !v.is_empty());
                let texto = match outro {
                    Some(v) => format!("Outro Red Code (versão {}) está aberto e usando a porta {}. Feche-o pela bandeja (Sair) e abra este de novo.", v, porta),
                    None => format!("A porta {} já está em uso por outro programa ({}). Feche-o e abra o Red Code de novo.", porta, e),
                };
                sistema::registra(&texto);
                sistema::aviso("Red Code", &texto);
                std::process::exit(1);
            }
            // Limpezas e atualização do Claude Code só no Red Code que ficou com a porta
            servidor::prepara();
            migracao::antes_da_janela();
            janelas::cria_principal(&h, oculto)?;
            monta_bandeja(&h)?;
            registra_atalho(&h, &le_atalho());
            std::thread::spawn(sistema::garante_atalho_menu_iniciar);
            atualizacao::inicia_vigia();
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("tauri")
        .run(|app, ev| {
            // Janela escondida não fecha o app (fica na bandeja)
            if let tauri::RunEvent::ExitRequested { api, code, .. } = ev { if code.is_none() && !*janelas::SAINDO.lock() { api.prevent_exit(); } }
            let _ = app;
        });
}
