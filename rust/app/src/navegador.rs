// Navegador embutido controlado pelo Claude (porte do desktop/navegador.js).
// Janela isolada (pasta de dados própria, sem a ponte do painel nem o token) que o Claude das conversas usa para
// abrir páginas, ler, clicar, digitar e tirar print enquanto o usuário assiste. O controle é pelo protocolo
// DevTools (CDP) do WebView2, chamado direto pelo servidor (servidor::chat_processo::NAVEGADOR), sem HTTP.
use servidor::js::*;
use once_cell::sync::{Lazy, OnceCell};
use parking_lot::Mutex;
use serde_json::{json, Value as V};
use std::time::Duration;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{CallDevToolsProtocolMethodCompletedHandler, PermissionRequestedEventHandler, WebResourceRequestedEventHandler};
use windows::core::{Interface, HSTRING};

const ROTULO: &str = "navegador";
const LIBERA_DONO_MS: f64 = 2.0 * 60.0 * 1000.0;
// Conversa que está usando o navegador agora e quando usou por último
static DONO: Lazy<Mutex<(Option<String>, f64)>> = Lazy::new(Default::default);
// Porta do painel (e a 4317 do app instalado): o navegador nunca chega nelas
static PORTAS_PROIBIDAS: Lazy<Mutex<Vec<u16>>> = Lazy::new(Default::default);
static APP: OnceCell<AppHandle> = OnceCell::new();
// Avisa a casca que o navegador abriu ou fechou (o item da bandeja)
pub static AO_MUDAR: OnceCell<Box<dyn Fn() + Send + Sync>> = OnceCell::new();
fn muda() { if let Some(f) = AO_MUDAR.get() { f(); } }

// Endereços que o Claude pode abrir (ambientes de teste). Produção fica de fora.
// Configurável em navegador.json (pasta de dados): { "permitidos": ["127.0.0.1", "localhost", "10.150.2.254:8800"] }
fn permitidos() -> Vec<String> {
    let arq = join(&servidor::config::pasta_dados(), "navegador.json");
    std::fs::read_to_string(arq).ok().and_then(|t| parse(&t)).and_then(|c| c["permitidos"].as_array().map(|a| a.iter().map(|x| match x { V::String(t) => t.clone(), o => o.to_string() }).collect()))
        .unwrap_or_else(|| vec!["127.0.0.1".into(), "localhost".into(), "10.150.2.254:8800".into()])
}
fn eh_local(host: &str) -> bool { ["127.0.0.1", "localhost", "[::1]", "::1"].contains(&host.to_lowercase().as_str()) }
fn partes(url: &str) -> Option<(String, String, u16)> {
    let u = tauri::Url::parse(url).ok()?;
    Some((u.scheme().to_string(), u.host_str()?.to_string(), u.port_or_known_default()?))
}
fn eh_web(url: &str) -> bool { let l = url.to_lowercase(); l.starts_with("http://") || l.starts_with("https://") }
fn endereco_permitido(url: &str) -> bool {
    let Some((esquema, host, porta)) = partes(url) else { return false };
    if esquema != "http" && esquema != "https" { return false; }
    if eh_local(&host) && PORTAS_PROIBIDAS.lock().contains(&porta) { return false; }
    permitidos().iter().any(|p| if p.contains(':') && !p.starts_with('[') { p.to_lowercase() == format!("{}:{}", host, porta).to_lowercase() } else { p.to_lowercase() == host.to_lowercase() })
}
// Qualquer requisição (página, iframe, fetch, imagem) às portas locais do painel
fn proibido(url: &str) -> bool { partes(url).map(|(_, h, p)| eh_local(&h) && PORTAS_PROIBIDAS.lock().contains(&p)).unwrap_or(false) }

pub fn registra(app: &AppHandle) {
    let _ = APP.set(app.clone());
    let mut portas = vec![servidor::config::porta(), 4317];
    portas.dedup();
    *PORTAS_PROIBIDAS.lock() = portas;
    let _ = servidor::chat_processo::NAVEGADOR.set(Box::new(|m| executa(&m)));
}
fn janela() -> Option<WebviewWindow> { APP.get()?.get_webview_window(ROTULO) }
pub fn aberto() -> bool { janela().is_some() }
pub fn mostra() { if let Some(j) = janela() { let _ = j.unminimize(); let _ = j.show(); let _ = j.set_focus(); } }
// Na saída do app: fecha sem dar chance de um site segurar com "deseja sair desta página?"
pub fn destroi() { if let Some(j) = janela() { let _ = j.destroy(); } }

fn garante_janela(url: &str) -> Result<(WebviewWindow, bool), String> {
    if let Some(j) = janela() { return Ok((j, false)); }
    let app = APP.get().ok_or("app não iniciado")?;
    let _ = url;
    let app2 = app.clone();
    // Nasce em branco: as proteções entram antes de qualquer página (e dos iframes dela) carregar
    let j = WebviewWindowBuilder::new(app, ROTULO, WebviewUrl::External("about:blank".parse().unwrap()))
        .title("Navegador · Red Code").inner_size(1280.0, 860.0)
        // Sessão própria: logins do navegador do Claude não se misturam com a janela do painel
        .data_directory(std::path::PathBuf::from(join(&servidor::config::pasta_dados(), "WebView2-navegador")))
        .on_navigation(|u| u.as_str() == "about:blank" || endereco_permitido(u.as_str()))
        // Popups abrem na própria janela (uma só aba para o Claude acompanhar)
        .on_new_window(move |u, _| {
            if eh_web(u.as_str()) && endereco_permitido(u.as_str()) { if let Some(j) = app2.get_webview_window(ROTULO) { let _ = j.navigate(u); } }
            tauri::webview::NewWindowResponse::Deny
        })
        .on_download(|_, _| false)
        .build().map_err(|e| format!("não abriu a janela: {}", e))?;
    j.on_window_event(|e| { if let tauri::WindowEvent::Destroyed = e { muda(); } });
    protege(&j);
    muda();
    Ok((j, true))
}
// Permissões (câmera, microfone, notificações...) negadas; rede: painel sempre bloqueado, página/iframe só na lista
fn protege(j: &WebviewWindow) {
    let _ = j.with_webview(|w| unsafe {
        let r = (|| -> windows::core::Result<()> {
            let core = w.controller().CoreWebView2()?;
            let ambiente = w.environment();
            let mut ficha = 0i64;
            core.add_PermissionRequested(&PermissionRequestedEventHandler::create(Box::new(|_, args| {
                if let Some(a) = args { a.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?; }
                Ok(())
            })), &mut ficha)?;
            // Pedidos de iframes só entram no filtro com as "source kinds" (WebView2 mais novo); senão, o filtro comum
            match core.cast::<ICoreWebView2_22>() {
                Ok(c22) => c22.AddWebResourceRequestedFilterWithRequestSourceKinds(&HSTRING::from("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL)?,
                Err(_) => core.AddWebResourceRequestedFilter(&HSTRING::from("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?,
            }
            core.add_WebResourceRequested(&WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(a) = args else { return Ok(()) };
                let mut uri = windows::core::PWSTR::null();
                a.Request()?.Uri(&mut uri)?;
                let uri = webview2_com::take_pwstr(uri);
                let mut contexto = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
                a.ResourceContext(&mut contexto)?;
                let documento = contexto == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT && eh_web(&uri) && !endereco_permitido(&uri);
                if proibido(&uri) || documento {
                    let resposta = ambiente.CreateWebResourceResponse(None, 403, &HSTRING::from("Forbidden"), &HSTRING::from(""))?;
                    a.SetResponse(&resposta)?;
                }
                Ok(())
            })), &mut ficha)?;
            Ok(())
        })();
        if let Err(e) = r { crate::sistema::registra(&format!("navegador: proteções: {}", e)); }
    });
}

// Um método do DevTools na janela do navegador (roda na thread da janela; aqui só espera a resposta)
fn cdp(j: &WebviewWindow, metodo: &str, params: V) -> Result<V, String> {
    let (tx, rx) = std::sync::mpsc::channel::<Result<String, String>>();
    let metodo = metodo.to_string();
    let p = params.to_string();
    j.with_webview(move |w| unsafe {
        let tx2 = tx.clone();
        let r = (|| -> windows::core::Result<()> {
            let core = w.controller().CoreWebView2()?;
            let h = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |hr, texto| {
                let _ = tx2.send(match hr { Ok(()) => Ok(texto), Err(e) => Err(parse(&texto).map(|v| gs(&v, &["message"])).filter(|m| !m.is_empty()).unwrap_or_else(|| e.message().to_string())) });
                Ok(())
            }));
            core.CallDevToolsProtocolMethod(&HSTRING::from(metodo.as_str()), &HSTRING::from(p.as_str()), &h)
        })();
        if let Err(e) = r { let _ = tx.send(Err(e.message().to_string())); }
    }).map_err(|e| e.to_string())?;
    let texto = rx.recv_timeout(Duration::from_secs(30)).map_err(|_| "o navegador não respondeu a tempo".to_string())??;
    Ok(parse(&texto).unwrap_or(V::Null))
}
// Script num mundo isolado: a página não enxerga nem altera o que roda aqui
fn no_isolado(j: &WebviewWindow, codigo: &str) -> Result<V, String> {
    let arvore = cdp(j, "Page.getFrameTree", json!({}))?;
    let quadro = gs(&arvore, &["frameTree", "frame", "id"]);
    let mundo = cdp(j, "Page.createIsolatedWorld", json!({ "frameId": quadro, "worldName": "painel" }))?;
    let r = cdp(j, "Runtime.evaluate", json!({ "expression": codigo, "contextId": mundo["executionContextId"], "returnByValue": true, "awaitPromise": true }))?;
    if let Some(ex) = r.get("exceptionDetails") {
        let msg = gs(ex, &["exception", "description"]);
        return Err(if msg.is_empty() { gs(ex, &["text"]) } else { msg });
    }
    Ok(r["result"]["value"].clone())
}
fn onde(j: &WebviewWindow) -> V {
    match no_isolado(j, "({ titulo: document.title, url: location.href })") {
        Ok(v) if v.is_object() => v,
        _ => json!({ "titulo": "", "url": j.url().map(|u| u.to_string()).unwrap_or_default() }),
    }
}
// Espera a página terminar de carregar (até 30 s; erros no meio da navegação são normais)
fn espera_carregar(j: &WebviewWindow) {
    let inicio = agora_ms();
    std::thread::sleep(Duration::from_millis(150));
    while agora_ms() - inicio < 30000.0 {
        // Janela recém-criada começa em about:blank (já "complete"): espera a página pedida
        if let Ok(V::String(e)) = no_isolado(j, "location.href === 'about:blank' ? 'vazia' : document.readyState") { if e == "complete" { return; } }
        std::thread::sleep(Duration::from_millis(200));
    }
}
fn espera(ms: u64) { std::thread::sleep(Duration::from_millis(ms)); }

// Documentos da página, incluindo iframes da mesma origem (as telas do Royal usam muitos),
// e a busca de um elemento marcado em qualquer um deles
const PRELUDIO: &str = r#"
    const docs = [];
    const varre = (doc, rotulo, prof) => {
        docs.push({ doc, rotulo });
        if (prof > 4) return;
        for (const f of doc.querySelectorAll('iframe, frame')) {
            let d; try { d = f.contentDocument; } catch (e) { continue; }
            if (!d || !d.documentElement) continue;
            varre(d, (rotulo ? rotulo + ' > ' : '') + 'iframe ' + (f.id || f.name || f.getAttribute('src') || '').slice(0, 40), prof + 1);
        }
    };
    varre(document, '', 0);
    const acha = (ref) => { for (const x of docs) { const el = x.doc.querySelector('[data-painel-ref="' + ref + '"]'); if (el) return el; } return null; };
    // Posição na janela: soma o deslocamento de cada iframe até o topo
    const centro = (el) => {
        let w = el.ownerDocument.defaultView;
        const cadeia = [];
        while (w && w.frameElement) { cadeia.unshift(w.frameElement); w = w.parent; }
        cadeia.forEach(f => f.scrollIntoView({ block: 'center', inline: 'center' }));
        el.scrollIntoView({ block: 'center', inline: 'center' });
        const r = el.getBoundingClientRect();
        let x = r.left + r.width / 2, y = r.top + r.height / 2;
        w = el.ownerDocument.defaultView;
        while (w && w.frameElement) { const fr = w.frameElement.getBoundingClientRect(); x += fr.left + w.frameElement.clientLeft; y += fr.top + w.frameElement.clientTop; w = w.parent; }
        return { x: Math.round(x), y: Math.round(y) };
    };
"#;
// Marca os elementos interativos com data-painel-ref e devolve o texto + a lista numerada
const SCRIPT_LER: &str = r#"
    const visivel = (el) => { const r = el.getBoundingClientRect(); const s = el.ownerDocument.defaultView.getComputedStyle(el); return r.width > 0 && r.height > 0 && s.visibility !== 'hidden' && s.display !== 'none'; };
    const itens = [];
    const textos = [];
    let n = 0;
    for (const { doc, rotulo } of docs) {
        doc.querySelectorAll('[data-painel-ref]').forEach(e => e.removeAttribute('data-painel-ref'));
        const alvos = [...doc.querySelectorAll('a[href], button, input, select, textarea, [role="button"], [role="link"], [onclick], [contenteditable="true"]')].filter(visivel);
        for (const el of alvos) {
            if (n >= 200) break;
            n++;
            el.setAttribute('data-painel-ref', String(n));
            const tipo = el.tagName.toLowerCase() + (el.type ? ':' + el.type : '');
            const nome = (el.getAttribute('aria-label') || el.innerText || el.value || el.placeholder || el.name || el.id || el.title || el.getAttribute('href') || '').replace(/\s+/g, ' ').trim().slice(0, 80);
            const valor = (el.tagName === 'INPUT' && el.type !== 'password') || el.tagName === 'TEXTAREA' || el.tagName === 'SELECT' ? ' = "' + String(el.value || '').slice(0, 60) + '"' : '';
            itens.push('[' + n + '] ' + (rotulo ? '(' + rotulo + ') ' : '') + tipo + ' "' + nome + '"' + valor);
        }
        const t = doc.body ? doc.body.innerText.trim() : '';
        if (t) textos.push((rotulo ? '--- dentro de ' + rotulo + ' ---\n' : '') + t);
    }
    return { titulo: document.title, url: location.href, texto: textos.join('\n\n').slice(0, 20000), elementos: itens };
"#;
fn script(corpo: &str) -> String { format!("(() => {{{}{}}})()", PRELUDIO, corpo) }

fn executa(m: &V) -> Result<V, String> {
    // Uma conversa por vez: quem usou por último é o dono até liberar ou ficar 2 min parado
    let conversa = { let c = gs(m, &["conversa"]); if c.is_empty() { "sem-id".to_string() } else { c } };
    let acao = gs(m, &["acao"]);
    {
        let mut d = DONO.lock();
        if let Some(dono) = &d.0 { if dono != &conversa && agora_ms() - d.1 < LIBERA_DONO_MS { return Err(format!("O navegador está em uso por outra conversa do painel ({}). Tente de novo em alguns minutos.", corta(dono, 8))); } }
        if acao == "liberar" { if d.0.as_deref() == Some(conversa.as_str()) { d.0 = None; } return Ok(json!({ "ok": true })); }
        *d = (Some(conversa.clone()), agora_ms());
    }
    if acao == "abrir" {
        let url = gs(m, &["url"]);
        if !endereco_permitido(&url) { return Err(format!("Endereço fora da lista permitida ({}). O navegador do painel só abre ambientes de teste; produção e outros sites ficam bloqueados. Para liberar outro, o usuário edita navegador.json na pasta de dados do Red Code.", permitidos().join(", "))); }
        let (j, _) = garante_janela(&url)?;
        mostra();
        let r = cdp(&j, "Page.navigate", json!({ "url": url }))?;
        let erro = gs(&r, &["errorText"]);
        if !erro.is_empty() && !erro.contains("ERR_ABORTED") { return Err(format!("Não abriu: {}", erro)); }
        espera_carregar(&j);
        return Ok(onde(&j));
    }
    let Some(j) = janela() else { return Err("O navegador não está aberto. Use navegador_abrir primeiro.".into()) };
    match acao.as_str() {
        "ler" => no_isolado(&j, &script(SCRIPT_LER)),
        "clicar" | "digitar" => {
            let referencia = n(&m["ref"]) as i64;
            let digitar = acao == "digitar";
            let info = no_isolado(&j, &script(&format!(r#"
            const el = acha({r});
            if (!el) return {{ erro: 'Elemento {r} não existe mais (a página mudou). Use navegador_ler de novo.' }};
            const pos = centro(el);
            if ({d}) {{ if (el.type === 'password') return {{ erro: 'Campo de senha: o Claude não digita senhas. Peça ao usuário para entrar (logar) na janela do navegador do painel; a sessão fica guardada e depois você continua.' }}; el.focus(); if ('value' in el && {l}) el.value = ''; }}
            return pos;"#, r = referencia, d = digitar, l = gt(m, &["limpar"]))))?;
            if gt(&info, &["erro"]) { return Err(gs(&info, &["erro"])); }
            if !digitar {
                espera(120);
                let (x, y) = (n(&info["x"]), n(&info["y"]));
                cdp(&j, "Input.dispatchMouseEvent", json!({ "type": "mouseMoved", "x": x, "y": y }))?;
                cdp(&j, "Input.dispatchMouseEvent", json!({ "type": "mousePressed", "x": x, "y": y, "button": "left", "clickCount": 1 }))?;
                cdp(&j, "Input.dispatchMouseEvent", json!({ "type": "mouseReleased", "x": x, "y": y, "button": "left", "clickCount": 1 }))?;
                espera(600);
            } else {
                cdp(&j, "Input.insertText", json!({ "text": gs(m, &["texto"]) }))?;
                if gt(m, &["enviar"]) {
                    let tecla = json!({ "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13, "nativeVirtualKeyCode": 13 });
                    let mut desce = tecla.clone(); set(&mut desce, "type", json!("keyDown")); set(&mut desce, "text", json!("\r"));
                    let mut sobe = tecla; set(&mut sobe, "type", json!("keyUp"));
                    cdp(&j, "Input.dispatchKeyEvent", desce)?;
                    cdp(&j, "Input.dispatchKeyEvent", sobe)?;
                    espera(800);
                }
            }
            Ok(onde(&j))
        }
        "selecionar" => {
            // <select> nativo: o popup não é página, então define o valor e dispara input/change
            let referencia = n(&m["ref"]) as i64;
            let r = no_isolado(&j, &script(&format!(r#"
            const el = acha({r});
            if (!el || el.tagName !== 'SELECT') return {{ erro: 'O elemento {r} não é uma lista de seleção. Use navegador_ler de novo.' }};
            const alvo = {o}.trim().toLowerCase();
            const op = [...el.options].find(o => o.value.toLowerCase() === alvo) || [...el.options].find(o => o.text.trim().toLowerCase() === alvo) || [...el.options].find(o => o.text.trim().toLowerCase().includes(alvo));
            if (!op) return {{ erro: 'Opção não encontrada. Opções: ' + [...el.options].map(o => o.text.trim()).slice(0, 40).join(' | ') }};
            el.value = op.value;
            el.dispatchEvent(new Event('input', {{ bubbles: true }}));
            el.dispatchEvent(new Event('change', {{ bubbles: true }}));
            return {{ escolhida: op.text.trim() }};"#, r = referencia, o = V::String(gs(m, &["opcao"])))))?;
            if gt(&r, &["erro"]) { return Err(gs(&r, &["erro"])); }
            espera(500);
            let mut v = onde(&j);
            set(&mut v, "escolhida", r["escolhida"].clone());
            Ok(v)
        }
        "avaliar" => {
            // Checagem rápida no DOM (mundo isolado: vê a página, não as variáveis do JS dela).
            // Não serve para preencher senha (contornaria a regra do digitar)
            let expr = gs(m, &["expressao"]);
            let sem_comparacao = regex::Regex::new(r"[=!]==?|=>").unwrap().replace_all(&expr, "").to_string();
            if regex::Regex::new(r"(?i)password|passwordd|senha").unwrap().is_match(&expr) && regex::Regex::new(r"=|setAttribute|value\s*\(").unwrap().is_match(&sem_comparacao) {
                return Err("navegador_avaliar não escreve em campos de senha. Peça ao usuário para entrar na janela do navegador.".into());
            }
            let corpo = if expr.is_empty() { "null".to_string() } else { expr };
            let r = no_isolado(&j, &format!("(() => {{ try {{ const v = (function () {{ return ({}); }})(); return {{ valor: JSON.stringify(v === undefined ? null : v).slice(0, 8000) }}; }} catch (e) {{ return {{ erro: String(e.message || e) }}; }} }})()", corpo))?;
            if gt(&r, &["erro"]) { return Err(gs(&r, &["erro"])); }
            Ok(json!({ "valor": r["valor"] }))
        }
        "print" => {
            // No máximo 1280 px de largura, JPEG 70 (como o capturePage do Electron)
            let t = no_isolado(&j, "[innerWidth, innerHeight, devicePixelRatio, scrollX, scrollY]")?;
            let (w, h, dpr) = (n(&t[0]), n(&t[1]), n(&t[2]).max(1.0));
            let mut p = json!({ "format": "jpeg", "quality": 70 });
            if w * dpr > 1280.0 && w > 0.0 { set(&mut p, "clip", json!({ "x": n(&t[3]), "y": n(&t[4]), "width": w, "height": h, "scale": 1280.0 / (w * dpr) })); }
            let r = cdp(&j, "Page.captureScreenshot", p)?;
            Ok(json!({ "imagem": r["data"] }))
        }
        "esperar" => { let ms = match n(&m["ms"]) { x if x.is_nan() || x == 0.0 => 1000.0, x => x }; espera(ms.clamp(0.0, 10000.0) as u64); Ok(json!({ "ok": true })) }
        _ => Err("Ação desconhecida.".into()),
    }
}
