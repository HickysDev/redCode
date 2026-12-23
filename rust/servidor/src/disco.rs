// Espaço em disco: tamanho das pastas que o app cria, as podas automáticas (só do que é cache ou tem cópia)
// e o apagar manual (Configurações › Sistema). Transcripts do Claude Code nunca são apagados pelo app.
use crate::js::*;
use serde_json::{json, Value as V};

pub fn tamanho(caminho: &str) -> u64 {
    let Ok(m) = std::fs::symlink_metadata(caminho) else { return 0 };
    if m.is_file() { return m.len(); }
    if !m.is_dir() { return 0; }
    std::fs::read_dir(caminho).map(|l| l.flatten().map(|e| tamanho(&e.path().to_string_lossy())).sum()).unwrap_or(0)
}
fn existe(c: &str) -> bool { std::path::Path::new(c).exists() }
fn velho(m: &std::fs::Metadata, dias: f64) -> bool { agora_ms() - mtime_ms(m) > dias * 86400e3 }
fn apaga(c: &str) -> bool { if std::path::Path::new(c).is_dir() { std::fs::remove_dir_all(c).is_ok() } else { std::fs::remove_file(c).is_ok() } }
// Pasta de configuração de cada conta do Claude (a padrão e as do app)
fn contas() -> Vec<(String, String)> {
    let mut ids = vec!["padrao".to_string()];
    ids.extend(crate::perfis::le_ou_vazio()["contasClaude"].as_array().map(|a| a.iter().map(|c| s(&c["id"])).filter(|x| !x.is_empty()).collect::<Vec<_>>()).unwrap_or_default());
    ids.into_iter().map(|id| { let c = crate::perfis::dirname(&crate::perfis::raiz_da_conta(&id)); (id, c) }).collect()
}
fn nome_conta(id: &str) -> String {
    if id == "padrao" { return "Conta padrão".into(); }
    crate::perfis::le_ou_vazio()["contasClaude"].as_array().and_then(|a| a.iter().find(|c| s(&c["id"]) == id).map(|c| gs(c, &["nome"]))).filter(|x| !x.is_empty()).unwrap_or_else(|| id.to_string())
}

// ---------- Podas automáticas ----------
fn pasta_avatars() -> String { join(&join(&crate::perfis::appdata(), "Red Code"), "avatars") }
// Fotos dos autores do Git: só cache (volta sozinha quando precisa)
pub fn poda_avatars() -> u64 {
    let mut liberado = 0;
    if let Ok(l) = std::fs::read_dir(pasta_avatars()) {
        for e in l.flatten() { if let Ok(m) = e.metadata() { if m.is_file() && velho(&m, 30.0) && std::fs::remove_file(e.path()).is_ok() { liberado += m.len(); } } }
    }
    liberado
}
// Original de conversa movida entre contas: sai com mais de 30 dias e só se a cópia existe numa conta
// (mesmo projeto, tamanho igual ou maior). Sem cópia, fica para sempre
pub fn poda_movidas() -> u64 {
    let contas = contas();
    let raizes: Vec<String> = contas.iter().map(|(id, _)| crate::perfis::raiz_da_conta(id)).collect();
    let mut liberado = 0;
    for (_, config) in &contas {
        let base = join(config, "redcode-movidas");
        let Ok(projetos) = std::fs::read_dir(&base) else { continue };
        for p in projetos.flatten() {
            let projeto = p.file_name().to_string_lossy().to_string();
            let Ok(itens) = std::fs::read_dir(p.path()) else { continue };
            for it in itens.flatten() {
                let nome = it.file_name().to_string_lossy().to_string();
                let Ok(m) = it.metadata() else { continue };
                if !velho(&m, 30.0) || nome.len() < 36 || !nome.is_char_boundary(36) { continue; }
                let sessao = &nome[..36];
                let caminho = it.path().to_string_lossy().to_string();
                let tem_copia = raizes.iter().any(|r| {
                    let jsonl = join(&join(r, &projeto), &format!("{}.jsonl", sessao));
                    let Ok(mj) = std::fs::metadata(&jsonl) else { return false };
                    if m.is_dir() { existe(&join(&join(r, &projeto), sessao)) && mj.len() > 0 } else { mj.len() >= m.len() }
                });
                if !tem_copia { continue; }
                let t = tamanho(&caminho);
                if apaga(&caminho) { liberado += t; }
            }
        }
    }
    if liberado > 0 { crate::log::linha(&format!("conversas movidas antigas (com cópia na outra conta) apagadas: {} MB", liberado / 1048576)); }
    liberado
}

// ---------- Limpeza que só dá com as janelas fechadas: marcada agora, feita na próxima abertura ----------
fn arq_agendados() -> String { join(&crate::config::pasta_local(), "limpar-na-abertura.json") }
fn pasta_webview(nome: &str) -> String { join(&join(&crate::config::pasta_dados(), nome), r"EBWebView\Default") }
const CACHES_WEBVIEW: &[&str] = &["Cache", "Code Cache", "GPUCache", "DawnGraphiteCache", "DawnWebGPUCache", "Service Worker\\CacheStorage", "Service Worker\\ScriptCache"];
fn agendados() -> Vec<String> { std::fs::read_to_string(arq_agendados()).ok().and_then(|t| parse(&t)).and_then(|v| v.as_array().map(|a| a.iter().map(s).collect())).unwrap_or_default() }
// Chamada antes de qualquer janela abrir
pub fn aplica_agendados() {
    let lista = agendados();
    if lista.is_empty() { return; }
    let mut liberado = 0;
    for id in &lista {
        let pasta = match id.as_str() { "cache-janela" => pasta_webview("WebView2"), "cache-navegador" => pasta_webview("WebView2-navegador"), _ => continue };
        for c in CACHES_WEBVIEW { let x = join(&pasta, c); let t = tamanho(&x); if apaga(&x) { liberado += t; } }
    }
    let _ = std::fs::remove_file(arq_agendados());
    crate::log::linha(&format!("caches do WebView2 limpos na abertura: {} MB", liberado / 1048576));
}

// ---------- Relatório (Configurações › Sistema › Espaço em disco) ----------
fn item(id: &str, nome: &str, caminho: &str, regra: &str, detalhe: &str) -> V {
    json!({ "id": id, "nome": nome, "caminho": caminho, "bytes": tamanho(caminho), "regra": regra, "detalhe": detalhe })
}
fn subpastas(c: &str) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = std::fs::read_dir(c).map(|l| l.flatten().filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false)).map(|e| (e.file_name().to_string_lossy().to_string(), e.path().to_string_lossy().to_string())).collect()).unwrap_or_default();
    v.sort();
    v.reverse();
    v
}
fn tem_jsonl(c: &str, nivel: u32) -> bool {
    std::fs::read_dir(c).map(|l| l.flatten().any(|e| { let p = e.path(); if p.is_dir() { nivel < 4 && tem_jsonl(&p.to_string_lossy(), nivel + 1) } else { p.extension().map(|x| x == "jsonl").unwrap_or(false) } })).unwrap_or(false)
}
pub fn relatorio() -> V {
    let local = crate::config::pasta_local();
    let dados = crate::config::pasta_dados();
    let agendado = agendados();
    let mut itens = vec![];
    if let Some(prog) = std::env::current_exe().ok().and_then(|p| p.parent().map(|x| x.to_string_lossy().to_string())) {
        if crate::config::pasta_fonte().is_none() { itens.push(item("programa", "Programa", &prog, "info", "O Red Code em si.")); }
    }
    itens.push(item("claude", "Claude Code (claude.exe)", &join(&local, "claude"), "automatico", "Uma cópia só, da versão que o app usa; as antigas saem sozinhas."));
    itens.push(item("ativos", "Arquivos da página", &join(&local, "ativos"), "automatico", "Os da versão anterior saem sozinhos depois de atualizar."));
    let mut cache = item("cache-transcripts", "Cache das conversas", &join(&local, "cache-transcripts"), "automatico", "Acelera a abertura do app. Sai sozinho depois de 30 dias sem uso; apagar só deixa a próxima abertura mais lenta.");
    set(&mut cache, "apagar", json!("Limpar"));
    itens.push(cache);
    for (id, nome, pasta) in [("cache-janela", "Cache da janela do app (WebView2)", "WebView2"), ("cache-navegador", "Cache do navegador do Claude", "WebView2-navegador")] {
        let base = pasta_webview(pasta);
        if !existe(&base) { continue; }
        let bytes: u64 = CACHES_WEBVIEW.iter().map(|c| tamanho(&join(&base, c))).sum();
        let marcado = agendado.contains(&id.to_string());
        itens.push(json!({ "id": id, "nome": nome, "caminho": base, "bytes": bytes, "regra": "manual", "apagar": if marcado { V::Null } else { json!("Limpar") },
            "detalhe": if marcado { "Marcado: limpa na próxima vez que o Red Code abrir." } else { "Imagens e scripts guardados pela janela. Limpar não apaga logins nem preferências (é feito na próxima abertura do app)." } }));
    }
    let particoes = join(&dados, "Partitions");
    if existe(&particoes) {
        let mut x = item("partitions", "Navegador da versão antiga (Electron)", &particoes, "manual", "Logins do navegador do Claude da versão 2.x. A versão nova não usa mais (os logins são refeitos uma vez).");
        set(&mut x, "apagar", json!("Apagar")); set(&mut x, "confirmar", json!("Apagar os dados do navegador da versão antiga? Os logins feitos nele não voltam."));
        itens.push(x);
    }
    itens.push(item("avatars", "Fotos dos autores do Git", &pasta_avatars(), "automatico", "Cache: sai sozinho com mais de 30 dias."));
    let movidas: Vec<String> = contas().iter().map(|(_, c)| join(c, "redcode-movidas")).filter(|c| existe(c)).collect();
    itens.push(json!({ "id": "movidas", "nome": "Conversas movidas entre contas (originais)", "caminho": movidas.join("; "), "bytes": movidas.iter().map(|c| tamanho(c)).sum::<u64>(), "regra": "automatico",
        "detalhe": "O original fica guardado depois de mover uma conversa de conta. Sai sozinho com mais de 30 dias, só se a cópia estiver na outra conta." }));
    // Espelho de cada servidor remoto
    for r in crate::remoto::lista(&crate::nucleo::le_dados()) {
        let id = s(&r["id"]);
        let pasta = crate::perfis::dirname(&crate::remoto::dir_espelho(&id));
        if !existe(&pasta) { continue; }
        let mut x = item(&format!("espelho:{}", id), &format!("Espelho do servidor {}", gs(&r, &["nome"])), &pasta, "manual", "Cópia local das conversas feitas no servidor remoto. Ao apagar, o app só busca de novo as dos últimos 7 dias; as mais antigas somem da lista (no servidor elas continuam).");
        set(&mut x, "apagar", json!("Apagar")); set(&mut x, "confirmar", json!("Apagar o espelho deste servidor? Conversas remotas com mais de 7 dias somem da lista do app (no servidor continuam)."));
        itens.push(x);
    }
    // Anexos e backups de contas: única cópia, só manual
    let anexos = join(&dados, "anexos");
    let dias: Vec<V> = subpastas(&anexos).into_iter().filter(|(n, _)| n.len() == 10).map(|(n, c)| json!({ "id": format!("anexos:{}", n), "nome": n, "bytes": tamanho(&c), "apagar": "Apagar", "confirmar": format!("Apagar os anexos de {}? Eles são a única cópia (não foram para a conversa).", n) })).collect();
    itens.push(json!({ "id": "anexos", "nome": "Anexos que não couberam na conversa", "caminho": anexos, "bytes": dias.iter().map(|d| n(&d["bytes"]) as u64).sum::<u64>(), "regra": "manual", "detalhe": "Arquivos e imagens anexados que não foram para o transcript: são a única cópia. Apague por dia, se não precisar mais.", "itens": dias }));
    let backups = join(&crate::perfis::pasta_perfis(), "backups");
    let copias: Vec<V> = subpastas(&backups).into_iter().map(|(n, c)| {
        let conversas = tem_jsonl(&c, 0);
        let rotulos: Vec<String> = subpastas(&c).into_iter().map(|(r, _)| r).collect();
        json!({ "id": format!("backup:{}", n), "nome": format!("{}{}", n, if rotulos.is_empty() { String::new() } else { format!(" ({})", rotulos.join(", ")) }), "bytes": tamanho(&c), "conversas": conversas, "apagar": "Apagar",
            "confirmar": if conversas { format!("Esta cópia ({}) tem conversas de uma conta apagada e é a única cópia delas. Apagar mesmo?", n) } else { format!("Apagar a cópia {}?", n) } })
    }).collect();
    itens.push(json!({ "id": "backups", "nome": "Cópias de contas e identidades apagadas", "caminho": backups, "bytes": copias.iter().map(|d| n(&d["bytes"]) as u64).sum::<u64>(), "regra": "manual", "detalhe": "Quando você apaga uma conta ou identidade, o app guarda uma cópia aqui (com as conversas dela). Não sai sozinha.", "itens": copias }));
    itens.push(item("backups-claude", "Backups do Claude Code (~\\.claude\\backups)", &join(&crate::perfis::pasta_claude_padrao(), "backups"), "info", "Agentes apagados e seus backups manuais ficam. Só as cópias do settings.json feitas pelo app (redcode-settings) são podadas, mantendo 20."));
    for (id, _) in contas() {
        let raiz = crate::perfis::raiz_da_conta(&id);
        if existe(&raiz) { itens.push(item(&format!("transcripts:{}", id), &format!("Conversas · {}", nome_conta(&id)), &raiz, "info", "Os transcripts do Claude Code. O app nunca apaga.")); }
    }
    let logs = [crate::log::arquivo(), join(&dados, "app.log")];
    itens.push(json!({ "id": "logs", "nome": "Logs", "caminho": logs.join("; "), "bytes": logs.iter().map(|c| tamanho(c)).sum::<u64>(), "regra": "automatico", "detalhe": "Cada log tem no máximo 2 MB (o antigo é trocado)." }));
    let total: u64 = itens.iter().map(|i| n(&i["bytes"]) as u64).sum();
    json!({ "itens": itens, "total": total })
}

// Apagar manual pedido pela tela (lista fechada; nunca transcript)
pub fn acao(corpo: &V) -> Result<V, String> {
    let id = gs(corpo, &["id"]);
    let (tipo, resto) = id.split_once(':').unwrap_or((id.as_str(), ""));
    let seguro = |x: &str| !x.is_empty() && x.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    let alvo = match tipo {
        "cache-transcripts" => join(&crate::config::pasta_local(), "cache-transcripts"),
        "partitions" => join(&crate::config::pasta_dados(), "Partitions"),
        "anexos" if seguro(resto) && resto.len() == 10 => join(&join(&crate::config::pasta_dados(), "anexos"), resto),
        "backup" if seguro(resto) => join(&join(&crate::perfis::pasta_perfis(), "backups"), resto),
        "espelho" if crate::remoto::RE_ID.is_match(resto) => crate::perfis::dirname(&crate::remoto::dir_espelho(resto)),
        "cache-janela" | "cache-navegador" => {
            let mut lista = agendados();
            if !lista.contains(&id) { lista.push(id.clone()); }
            let _ = std::fs::create_dir_all(crate::config::pasta_local());
            std::fs::write(arq_agendados(), json!(lista).to_string()).map_err(|e| e.to_string())?;
            return Ok(json!({ "ok": true, "agendado": true }));
        }
        _ => return Err("Item desconhecido.".into()),
    };
    if !existe(&alvo) { return Ok(json!({ "ok": true, "liberado": 0 })); }
    let antes = tamanho(&alvo);
    let _ = apaga(&alvo);
    let liberado = antes.saturating_sub(tamanho(&alvo));
    crate::log::linha(&format!("espaço em disco: {} apagado pela tela ({} MB)", id, liberado / 1048576));
    if existe(&alvo) { return Err(format!("Parte não saiu (arquivo em uso?). Liberados {} MB.", liberado / 1048576)); }
    Ok(json!({ "ok": true, "liberado": liberado }))
}
