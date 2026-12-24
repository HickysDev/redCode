// Servidor local do Red Code (o que era o server.js): mesmas rotas e mesmo JSON, para a página não mudar
pub mod js;
pub mod transcript;
pub mod perfis;
pub mod remoto;
pub mod processo;
pub mod editor;
pub mod config;
pub mod chat;
pub mod chat_processo;
pub mod nucleo;
pub mod agentes;
pub mod projetos;
pub mod conversas;
pub mod claude_bin;
pub mod vscode_ponte;
pub mod disco;
pub mod perfis_acoes;
pub mod http;
pub mod rotas;
pub mod rotas_post;
pub mod reinicio;
pub mod manutencao;
pub mod log;
pub mod novidades;
pub mod git_scm;
pub mod worktrees;
pub mod automacao;
pub mod alem;
pub mod integracoes;
pub mod login;
pub mod plugins;
pub mod credenciais;
pub mod estaticos;
pub mod terminal;
pub mod ps_vivo;
pub mod midia;
pub mod video;
pub mod players_externos;
pub mod extensoes;
pub mod desktop;

use axum::{body::Body, extract::{ws::WebSocketUpgrade, FromRequestParts, Request}, http::{HeaderName, HeaderValue, Response, StatusCode}, Router};
use std::collections::HashMap;

// Liga as tarefas de fundo (chamado uma vez, antes de aceitar pedidos)
pub fn prepara() {
    reinicio::marca_inicio();
    // Caches do WebView2 marcados para limpar: antes de qualquer janela abrir
    disco::aplica_agendados();
    remoto::configura(&config::pasta_dados());
    let _ = estaticos::raiz();
    let _ = video::pasta_extensao();
    players_externos::configura();
    chat_processo::inicia_limpeza();
    automacao::inicia();
    manutencao::inicia();
    claude_bin::inicia_vigia();
    extensoes::inicia();
}

async fn trata(req: Request) -> Response<Body> {
    let (mut partes, corpo) = req.into_parts();
    let caminho = partes.uri.path().to_string();
    if caminho == "/ws/terminal" {
        let q: HashMap<String, String> = partes.uri.query().map(|q| url_query(q).into_iter().collect()).unwrap_or_default();
        let h = |k: &str| partes.headers.get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        let (host, origem) = (h("host"), h("origin"));
        let plano = tokio::task::spawn_blocking(move || terminal::valida(&q, &host, &origem)).await.unwrap();
        let plano = match plano { Ok(p) => p, Err(motivo) => { log::linha(&format!("terminal recusado: {}", motivo)); return Response::builder().status(403).body(Body::empty()).unwrap(); } };
        return match WebSocketUpgrade::from_request_parts(&mut partes, &()).await {
            Ok(ws) => ws.max_message_size(1024 * 1024).on_upgrade(move |s| terminal::conecta(s, plano)).into_response_body(),
            Err(_) => Response::builder().status(400).body(Body::empty()).unwrap(),
        };
    }
    let bytes = match axum::body::to_bytes(corpo, 60 * 1024 * 1024).await { Ok(b) => b.to_vec(), Err(_) => return Response::builder().status(413).body(Body::from("{\"erro\":\"Mensagem grande demais.\"}")).unwrap() };
    let pedido = http::Pedido {
        metodo: partes.method.as_str().to_string(),
        caminho,
        query: partes.uri.query().map(url_query).unwrap_or_default(),
        cabecalhos: partes.headers.iter().filter_map(|(k, v)| v.to_str().ok().map(|v| (k.as_str().to_lowercase(), v.to_string()))).collect(),
        corpo: bytes,
    };
    // O roteador é síncrono (lê disco, roda git): vai para uma thread de bloqueio, sem segurar o tokio
    let r = tokio::task::spawn_blocking(move || std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| rotas::trata(&pedido)))).await;
    let r = match r { Ok(Ok(r)) => r, _ => http::Resposta::erro(500, "Erro interno do servidor.") };
    let mut b = Response::builder().status(StatusCode::from_u16(r.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR));
    if !r.tipo.is_empty() { b = b.header("Content-Type", r.tipo); }
    for (k, v) in r.extra { if let (Ok(k), Ok(v)) = (HeaderName::try_from(k), HeaderValue::try_from(v)) { b = b.header(k, v); } }
    b.body(Body::from(r.corpo)).unwrap()
}
trait CorpoResposta { fn into_response_body(self) -> Response<Body>; }
impl<T: axum::response::IntoResponse> CorpoResposta for T { fn into_response_body(self) -> Response<Body> { self.into_response() } }
fn url_query(q: &str) -> Vec<(String, String)> {
    q.split('&').filter(|x| !x.is_empty()).map(|par| {
        let (k, v) = par.split_once('=').unwrap_or((par, ""));
        let dec = |t: &str| percent_encoding::percent_decode_str(&t.replace('+', " ")).decode_utf8_lossy().to_string();
        (dec(k), dec(v))
    }).collect()
}

// Sobe o servidor na porta (só 127.0.0.1)
pub async fn sobe(porta: u16) -> std::io::Result<()> {
    let app = Router::new().fallback(trata);
    let ouvinte = tokio::net::TcpListener::bind(("127.0.0.1", porta)).await?;
    log::linha(&format!("Red Code {} em http://localhost:{} (lendo {})", config::versao(), porta, nucleo::raiz_projetos()));
    axum::serve(ouvinte, app).await
}
