// Tarefas de fundo do servidor (server.js): arquivamento automático, sobras temp_git_* dos plugins, vigias paradas
use crate::js::*;
use crate::nucleo::{self, NUCLEO};
use serde_json::{json, Value as V};

// Conversa parada há dados.arquivarDias dias vai para o Arquivo; a cadeia de continuações conta como uma só.
// Nunca arquiva fixada, em grupo, trabalhando, com pergunta ou agente.
pub fn arquiva_paradas() -> usize {
    let mut dados = nucleo::le_dados();
    let dias = n(&dados["arquivarDias"]);
    if dias <= 0.0 { return 0; }
    let limite = agora_ms() - dias * 24.0 * 3600.0 * 1000.0;
    let vinculos = dados["vinculos"].clone();
    let desarq = dados["desarquivadasEm"].clone();
    let em_grupo: std::collections::HashSet<String> = dados["grupos"].as_array().map(|g| g.iter().flat_map(|x| x["conversas"].as_array().cloned().unwrap_or_default()).map(|c| s(&c)).collect()).unwrap_or_default();
    let favoritos: Vec<String> = dados["favoritos"].as_array().map(|a| a.iter().map(s).collect()).unwrap_or_default();
    let raiz_de = |mut c: String| { for _ in 0..20 { let p = s(&vinculos[&c]); if p.is_empty() { break; } c = p; } c };
    let mut cadeias: indexmap::IndexMap<String, Vec<(V, String)>> = indexmap::IndexMap::new();
    for sv in nucleo::lista_sessoes(&mut NUCLEO.lock(), false, false) {
        let chave = format!("{}/{}", s(&sv["projeto"]), s(&sv["id"]));
        cadeias.entry(raiz_de(chave.clone())).or_default().push((sv, chave));
    }
    let mut arquivadas: indexmap::IndexSet<String> = dados["arquivadas"].as_array().map(|a| a.iter().map(s).collect()).unwrap_or_default();
    let mut novas = 0;
    for membros in cadeias.values() {
        let protegida = membros.iter().any(|(sv, ch)| favoritos.contains(ch) || em_grupo.contains(ch) || gt(sv, &["ativa"]) || gt(sv, &["pergunta"]) || gt(sv, &["agentesRodando"]) || n_o(sv.get("atualizado")).max(n(&desarq[ch])) >= limite);
        if protegida { continue; }
        for (_, ch) in membros { if arquivadas.insert(ch.clone()) { novas += 1; } }
    }
    if novas > 0 { set(&mut dados, "arquivadas", json!(arquivadas.into_iter().collect::<Vec<_>>())); nucleo::grava_dados(&dados); }
    novas
}
// Sobras da atualização de marketplaces de plugin (temp_git_*) com mais de 10 min, em todas as contas
pub fn limpa_sobras_git() {
    let mut contas = vec!["padrao".to_string()];
    contas.extend(crate::perfis::le_ou_vazio()["contasClaude"].as_array().map(|a| a.iter().map(|c| s(&c["id"])).collect::<Vec<_>>()).unwrap_or_default());
    let mut apagadas = 0;
    fn varre(dir: &str, nivel: u32, apagadas: &mut u32) {
        let Ok(l) = std::fs::read_dir(dir) else { return };
        for e in l.flatten() {
            if !e.file_type().map(|t| t.is_dir()).unwrap_or(false) { continue; }
            let nome = e.file_name().to_string_lossy().to_string();
            let caminho = e.path().to_string_lossy().to_string();
            if nome.starts_with("temp_git_") {
                if e.metadata().map(|m| agora_ms() - mtime_ms(&m) > 10.0 * 60.0 * 1000.0).unwrap_or(false) && std::fs::remove_dir_all(&caminho).is_ok() { *apagadas += 1; }
            } else if nivel < 2 { varre(&caminho, nivel + 1, apagadas); }
        }
    }
    for id in contas { varre(&join(&crate::perfis::dirname(&crate::perfis::raiz_da_conta(&id)), "plugins"), 0, &mut apagadas); }
    if apagadas > 0 { crate::log::linha(&format!("sobras de atualização de plugin apagadas: {}", apagadas)); }
}
pub fn inicia() {
    std::thread::spawn(|| { std::thread::sleep(std::time::Duration::from_secs(3)); crate::agentes::aplica_limite_esforco(); crate::transcript::limpa_cache_disco(); });
    // Podas de disco (só cache ou o que tem cópia): na abertura e uma vez por dia. Instância de teste (PAINEL_DADOS)
    // usa as contas reais do usuário: não poda, salvo pedido explícito do teste
    let teste = std::env::var("PAINEL_DADOS").is_ok() && std::env::var("REDCODE_PODA_TESTE").ok().as_deref() != Some("1");
    if !teste { std::thread::spawn(|| loop { std::thread::sleep(std::time::Duration::from_secs(std::env::var("REDCODE_PODA_TESTE").map(|_| 5).unwrap_or(90))); crate::disco::poda_avatars(); crate::disco::poda_movidas(); std::thread::sleep(std::time::Duration::from_secs(86400)); }); }
    std::thread::spawn(|| { std::thread::sleep(std::time::Duration::from_secs(30)); limpa_sobras_git(); loop { std::thread::sleep(std::time::Duration::from_secs(3600)); limpa_sobras_git(); } });
    std::thread::spawn(|| { std::thread::sleep(std::time::Duration::from_secs(60)); arquiva_paradas(); loop { std::thread::sleep(std::time::Duration::from_secs(3600)); arquiva_paradas(); } });
    std::thread::spawn(|| loop { std::thread::sleep(std::time::Duration::from_secs(60)); nucleo::fecha_vigias_paradas(&mut NUCLEO.lock()); });
    // Espelho dos servidores remotos com conversa viva: a cada 2 s (no máximo 1 ciclo por 1,5 s por servidor)
    std::thread::spawn(|| loop {
        std::thread::sleep(std::time::Duration::from_secs(2));
        let vivos: std::collections::HashSet<String> = crate::chat::estado().iter().filter(|c| gt(c, &["vivo"]) && gt(c, &["remoto"])).map(|c| gs(c, &["remoto"])).collect();
        if vivos.is_empty() { continue; }
        let lista: Vec<V> = crate::remoto::lista(&nucleo::le_dados()).into_iter().filter(|r| vivos.contains(&s(&r["id"]))).collect();
        nucleo::espelha_remotos(&mut NUCLEO.lock(), &lista, 1500.0);
    });
}
