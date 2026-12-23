// Janelas do app: a principal (fechar = esconder na bandeja), conversa lado a lado, editor e vídeo solto
use servidor::js::*;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use parking_lot::Mutex;
use once_cell::sync::Lazy;

pub static SAINDO: Lazy<Mutex<bool>> = Lazy::new(Default::default);
static SEQ: Lazy<Mutex<u32>> = Lazy::new(Default::default);
// Onde nasce a próxima janela solta do vídeo (a página manda logo antes de abrir): x, y, largura, altura, quando
pub static POSICAO_CLIPE: Lazy<Mutex<Option<(f64, f64, f64, f64, f64)>>> = Lazy::new(Default::default);

pub fn origem() -> String { format!("http://127.0.0.1:{}", servidor::config::porta()) }
fn dentro(url: &str) -> bool { let o = origem(); let l = format!("http://localhost:{}", servidor::config::porta()); url == o || url.starts_with(&format!("{}/", o)) || url == l || url.starts_with(&format!("{}/", l)) }
fn ponte(rotulo: &str) -> String { include_str!("ponte.js").replace("__PORTA__", &servidor::config::porta().to_string()).replace("__JANELA__", rotulo) }
pub fn pasta_webview() -> std::path::PathBuf { std::path::PathBuf::from(join(&servidor::config::pasta_dados(), "WebView2")) }
fn arq_janela() -> String { join(&servidor::config::pasta_dados(), "janela.json") }
fn le_janela() -> serde_json::Value { std::fs::read_to_string(arq_janela()).ok().and_then(|t| parse(&t)).unwrap_or_else(|| serde_json::json!({ "width": 1440, "height": 900 })) }
pub fn guarda_janela(j: &WebviewWindow) {
    let maximizada = j.is_maximized().unwrap_or(false);
    let minimizada = j.is_minimized().unwrap_or(false);
    let salvo = if maximizada || minimizada { let mut v = le_janela(); set(&mut v, "maximizada", serde_json::Value::Bool(maximizada)); v } else {
        let escala = j.scale_factor().unwrap_or(1.0);
        let (Ok(p), Ok(t)) = (j.outer_position(), j.inner_size()) else { return };
        serde_json::json!({ "x": (p.x as f64 / escala).round(), "y": (p.y as f64 / escala).round(), "width": (t.width as f64 / escala).round(), "height": (t.height as f64 / escala).round(), "maximizada": false })
    };
    let _ = std::fs::write(arq_janela(), salvo.to_string());
}

// Proteções e comportamento de toda janela do app: links de fora vão para o navegador; window.open do editor,
// da conversa e do vídeo abre janela do app com a mesma ponte
fn base<'a>(app: &'a AppHandle, rotulo: &str, url: WebviewUrl) -> WebviewWindowBuilder<'a, tauri::Wry, AppHandle> {
    let app2 = app.clone();
    WebviewWindowBuilder::new(app, rotulo, url)
        .initialization_script(ponte(rotulo))
        .initialization_script_for_all_frames(ponte(rotulo))
        .data_directory(pasta_webview())
        .background_color(tauri::window::Color(20, 16, 17, 255))
        .on_navigation(|u| { if dentro(u.as_str()) { true } else { crate::sistema::abre_fora(u.as_str()); false } })
        .on_new_window(move |u, recursos| nova_janela(&app2, u.as_str(), recursos))
        .on_download(|_, _| false)
}
fn nova_janela(app: &AppHandle, url: &str, recursos: tauri::webview::NewWindowFeatures) -> tauri::webview::NewWindowResponse<tauri::Wry> {
    let o = origem();
    let tipo = if url.starts_with(&format!("{}/?sessao=", o)) { "conversa" } else if url.starts_with(&format!("{}/editor.html?", o)) { "editor" } else if url.starts_with(&format!("{}/clipe.html", o)) { "clipe" } else { "" };
    if tipo.is_empty() { crate::sistema::abre_fora(url); return tauri::webview::NewWindowResponse::Deny; }
    let rotulo = { let mut s_ = SEQ.lock(); *s_ += 1; format!("{}-{}", tipo, *s_) };
    let Ok(u) = url.parse() else { return tauri::webview::NewWindowResponse::Deny };
    let mut b = base(app, &rotulo, WebviewUrl::External(u)).window_features(recursos);
    b = match tipo {
        "conversa" => b.title("Red Code").inner_size(1100.0, 860.0),
        "editor" => b.title("Editor · Red Code").inner_size(1300.0, 860.0),
        _ => {
            // Vídeo desanexado: sem moldura, sempre por cima (como o picture-in-picture do navegador)
            let (x, y, w, h) = match POSICAO_CLIPE.lock().take() {
                // Solta perto da borda: a janela nasce inteira dentro da área de trabalho do monitor onde caiu (como no Electron)
                Some((x, y, w, h, em)) if agora_ms() - em < 5000.0 => dentro_da_tela(app, x, y, w, h),
                _ => {
                    let area = app.primary_monitor().ok().flatten().map(|m| { let e = m.scale_factor(); let t = m.size(); (t.width as f64 / e, t.height as f64 / e) }).unwrap_or((1920.0, 1080.0));
                    (area.0 - 480.0 - 24.0, area.1 - 270.0 - 24.0 - 48.0, 480.0, 270.0)
                }
            };
            b.title("Vídeo · Red Code").decorations(false).always_on_top(true).position(x, y).inner_size(w, h).min_inner_size(192.0, 108.0).background_color(tauri::window::Color(0, 0, 0, 255))
        }
    };
    match b.build() {
        Ok(j) => {
            liga_eventos(&j);
            if tipo == "clipe" { crate::clipe::acompanha(&j); } else {
                let j2 = j.clone();
                j.on_window_event(move |e| if let tauri::WindowEvent::CloseRequested { api, .. } = e {
                    if *SAINDO.lock() { return; }
                    api.prevent_close();
                    let j3 = j2.clone();
                    std::thread::spawn(move || { if pode_fechar(&j3) { let _ = j3.destroy(); } });
                });
            }
            tauri::webview::NewWindowResponse::Create { window: j }
        }
        Err(e) => { crate::sistema::registra(&format!("janela nova: {}", e)); tauri::webview::NewWindowResponse::Deny }
    }
}
// Fechar janela filha (editor, conversa): pergunta à página se há alteração não salva (o beforeunload dela) e,
// se houver, confirma como o Electron fazia. Nunca roda na thread principal (espera a resposta da página)
static PEDIDOS_FECHAR: Lazy<Mutex<std::collections::HashMap<String, std::sync::mpsc::Sender<bool>>>> = Lazy::new(Default::default);
pub fn resposta_fechar(rotulo: &str, sujo: bool) { if let Some(tx) = PEDIDOS_FECHAR.lock().get(rotulo) { let _ = tx.send(sujo); } }
pub fn pode_fechar(j: &WebviewWindow) -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    {
        // Já há uma pergunta aberta para esta janela (X clicado duas vezes, ou X e Sair juntos): esta não fecha nada
        let mut pedidos = PEDIDOS_FECHAR.lock();
        if pedidos.contains_key(j.label()) { return false; }
        pedidos.insert(j.label().to_string(), tx);
    }
    let _ = j.eval("window.__rcPodeFechar && window.__rcPodeFechar()");
    // Página travada ou sem a ponte: fecha (como o Electron sem beforeunload)
    let sujo = rx.recv_timeout(std::time::Duration::from_secs(3)).unwrap_or(false);
    let pode = if !sujo { true } else {
        let _ = j.unminimize(); let _ = j.show(); let _ = j.set_focus();
        crate::sistema::pergunta("Red Code", "Há alterações não salvas.

Se sair agora, elas se perdem.", "Sair sem salvar", "Continuar editando")
    };
    PEDIDOS_FECHAR.lock().remove(j.label());
    pode
}
// Antes de sair do app: cada filha com alteração não salva pode segurar a saída
pub fn filhas_podem_fechar(app: &AppHandle) -> bool {
    app.webview_windows().into_iter().filter(|(r, _)| r.starts_with("editor-") || r.starts_with("conversa-")).all(|(_, j)| pode_fechar(&j))
}
// Só as permissões que a página usa (como no Electron): avisos do Windows (Notification) e ler a área de
// transferência na janela principal; o resto é negado
fn permissoes(j: &WebviewWindow) {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    let principal = j.label() == "principal";
    let _ = j.with_webview(move |w| unsafe {
        let r = (|| -> windows::core::Result<()> {
            let mut ficha = 0i64;
            w.controller().CoreWebView2()?.add_PermissionRequested(&webview2_com::PermissionRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(a) = args else { return Ok(()) };
                let mut tipo = COREWEBVIEW2_PERMISSION_KIND_UNKNOWN_PERMISSION;
                a.PermissionKind(&mut tipo)?;
                let ok = tipo == COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS || (principal && tipo == COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ);
                if !ok { crate::sistema::registra(&format!("permissão negada: {}", tipo.0)); }
                a.SetState(if ok { COREWEBVIEW2_PERMISSION_STATE_ALLOW } else { COREWEBVIEW2_PERMISSION_STATE_DENY })
            })), &mut ficha)
        })();
        if let Err(e) = r { crate::sistema::registra(&format!("permissões da janela: {}", e)); }
    });
}
fn dentro_da_tela(app: &AppHandle, x: f64, y: f64, w: f64, h: f64) -> (f64, f64, f64, f64) {
    let areas: Vec<(f64, f64, f64, f64)> = app.available_monitors().unwrap_or_default().iter().map(|m| {
        let e = m.scale_factor(); let a = m.work_area();
        (a.position.x as f64 / e, a.position.y as f64 / e, a.size.width as f64 / e, a.size.height as f64 / e)
    }).collect();
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let Some(&(ax, ay, aw, ah)) = areas.iter().find(|(ax, ay, aw, ah)| cx >= *ax && cx < ax + aw && cy >= *ay && cy < ay + ah).or(areas.first()) else { return (x, y, w, h) };
    let (w, h) = (w.min(aw), h.min(ah));
    (x.clamp(ax, ax + aw - w), y.clamp(ay, ay + ah - h), w, h)
}
// Minimizada/escondida e de volta: a página para timers e animações enquanto ninguém olha
fn liga_eventos(j: &WebviewWindow) {
    permissoes(j);
    let j2 = j.clone();
    std::thread::spawn(move || {
        let mut antes: Option<bool> = None;
        loop {
            std::thread::sleep(std::time::Duration::from_millis(700));
            let Ok(vis) = j2.is_visible() else { return };
            let agora = vis && !j2.is_minimized().unwrap_or(false);
            if antes != Some(agora) { antes = Some(agora); let _ = j2.eval(&format!("window.__rcEvento && window.__rcEvento('visivel', {})", agora)); }
        }
    });
}

pub fn cria_principal(app: &AppHandle, oculto: bool) -> tauri::Result<WebviewWindow> {
    let salvo = le_janela();
    let url = format!("{}/", origem()).parse().unwrap();
    let mut b = base(app, "principal", WebviewUrl::External(url)).title("Red Code").min_inner_size(900.0, 600.0)
        .inner_size(if gt(&salvo, &["width"]) { n(&salvo["width"]) } else { 1440.0 }, if gt(&salvo, &["height"]) { n(&salvo["height"]) } else { 900.0 })
        .visible(false);
    if salvo["x"].is_number() && salvo["y"].is_number() { b = b.position(n(&salvo["x"]), n(&salvo["y"])); }
    let j = b.build()?;
    let maximizar = gt(&salvo, &["maximizada"]);
    let j2 = j.clone();
    j.on_window_event(move |e| match e {
        tauri::WindowEvent::CloseRequested { api, .. } => { guarda_janela(&j2); if !*SAINDO.lock() { api.prevent_close(); let _ = j2.hide(); } }
        tauri::WindowEvent::Moved(_) | tauri::WindowEvent::Resized(_) => { if j2.is_visible().unwrap_or(false) { guarda_janela(&j2); } }
        _ => {}
    });
    liga_eventos(&j);
    if !oculto { if maximizar { let _ = j.maximize(); } let _ = j.show(); let _ = j.set_focus(); }
    Ok(j)
}
pub fn principal(app: &AppHandle) -> Option<WebviewWindow> { app.get_webview_window("principal") }
pub fn mostra(app: &AppHandle) {
    match principal(app) {
        Some(j) => { if j.is_minimized().unwrap_or(false) { let _ = j.unminimize(); } let _ = j.show(); let _ = j.set_focus(); }
        None => { let _ = cria_principal(app, false); }
    }
}
pub fn alterna(app: &AppHandle) {
    if let Some(j) = principal(app) { if j.is_visible().unwrap_or(false) && j.is_focused().unwrap_or(false) { let _ = j.hide(); return; } }
    mostra(app);
}
pub fn avisa(app: &AppHandle, rotulo: &str, evento: &str, valor: &serde_json::Value) {
    if let Some(j) = app.get_webview_window(rotulo) { let _ = j.eval(&format!("window.__rcEvento && window.__rcEvento({}, {})", serde_json::Value::String(evento.into()), valor)); }
}
