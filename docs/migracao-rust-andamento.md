# Andamento da migração para Rust (para retomar depois de /compact)

Spec: [migracao-rust.md](migracao-rust.md) (revisada pelo spec-reviewer; 12 pontos corrigidos).
Worktree: `C:\ProjetosGit\redcode-rust`, branch `migracao-rust`. `node_modules` é junction para o do clone principal.
Rust: `~/.cargo/bin` (stable MSVC). Compilar: `cd rust && cargo build -p servidor` (PATH com `$HOME/.cargo/bin`).

## Protocolo do claude.exe
Gravado em `C:\tmp\espiao\protocolo.jsonl` por `ferramentas/espiao-claude.js`. Pontos-chave:
- args: `--output-format stream-json --verbose --input-format stream-json --model=X --permission-prompt-tool=stdio --allowedTools=a,b --setting-sources=user,project,local --permission-mode=default` (+ `--resume`, `--effort`, `--tools`, `--mcp-config`, `--strict-mcp-config`, `--allow-dangerously-skip-permissions`)
- env: `CLAUDE_CODE_ENTRYPOINT=sdk-ts`, `CLAUDE_AGENT_SDK_VERSION=0.3.296`, `CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING=true`, `CLAUDE_CODE_SDK_READS_SESSION_STATE`, sem `NODE_OPTIONS`/`DEBUG`
- 1º envio: control_request `initialize` com `sdkMcpServers`, `sdkMcpServerManifests` {initializeResult, toolsListResult}, `appendSystemPrompt`/`systemPrompt`; resposta traz commands, agents, models, account...
- ferramenta MCP in-process: control_request `mcp_message` {server_name, message jsonrpc} → control_response {mcp_response}
- controles: get_usage{skip_behaviors}, mcp_status, set_model, apply_flag_settings{settings}, set_permission_mode{mode}, mcp_toggle{serverName,enabled}, rewind_files{user_message_id,dry_run}, interrupt
- falta capturar: can_use_tool (pedido de permissão), stop_task, cancel_async_message, mcp_reconnect

## Feito
- [x] esqueleto Tauri + axum (`rust/app`, `rust/servidor`) compila
- [x] `servidor/src/js.rs` (ajudas de JS) e `transcript.rs` (server.js 60–1000: processaRegistro, leIncremental, subagentes, situacao)

- [x] `perfis.rs` (básico: le/grava/env), `remoto.rs` (inteiro; preparar via ssh-keyscan + SSH_ASKPASS = exe com REDCODE_ASKPASS=1 → falta tratar no main do app), `processo.rs`, `editor.rs` (editor-arquivos.js menos formatar), `config.rs`
- [x] `nucleo.rs`: server.js 833–1880 (dados.json atômico, lista_sessoes, tasks, vigia notify, por-comando, detalhe, ícones, anexos, config_modelos). `chat_processo.rs` é stub.

- [x] `agentes.rs`, `projetos.rs` (regras, comandos, @arquivos, exportar, assuntos, listaProjetos), `conversas.rs` (mover conta, reserva, diffs, plugins/economia; backups de settings em backups\redcode-settings podados a 20)
- [x] `chat_processo.rs` COMPLETO (protocolo, permissões, MCP painel in-process, consultas sem tokens, ramificar portado do forkSession do SDK), `claude_bin.rs` (versão fixada + download npm sha512 + limpeza .old), `vscode_ponte.rs`, `disco.rs`
- Navegador embutido: `chat_processo::NAVEGADOR` (OnceCell) é preenchido pelo app crate (sem HTTP/token)
- Heredoc grande no Bash falha neste ambiente: gravar arquivos com Write

- [x] `http.rs` (Pedido/Resposta/confiavel/host), `rotas.rs` (GETs + estáticos + rotaChat), `rotas_post.rs` (todos os POSTs, enviar, grupos, voz, visual-pets). Long-poll do chat por Condvar (`chat_processo::VERSAO`, muda só quando o JSON do estado muda)
- Ainda NÃO compila: faltam os módulos citados pelas rotas (lista abaixo)

- [x] escritos (ainda sem compilar juntos): reinicio, manutencao, log, novidades (novidades.json gerado do .js), git_scm, worktrees, automacao, alem, integracoes, login, plugins, perfis_acoes (completo), credenciais, estaticos (+ build.rs que embute página/monaco/vendor no release e extrai em %LOCALAPPDATA%\Red Code\ativos\<versão>), terminal (portable-pty), ps_vivo, midia, video (navegador+nativo+yt-dlp), players_externos (ytm)
- Prettier na página: bundles em `vendor/prettier/*.js` (pasta do repo, NÃO em node_modules que é junction) servidos em /vendor/prettier/ — falta criar e mudar editor-recursos.js:132

- [x] TODO o servidor compila (`cargo build -p servidor`). Perfil `--profile teste` (otimizado sem LTO) para testar: `rust/target/teste/red-code.exe --servidor`
- [x] Paridade (testes/paridade.js, 40 GETs): iguais exceto versão e dados ao vivo; corrigidos: clone do estado nos subagentes (100 s → 2 s), mtimeMs, toFixed, ordem do localeCompare (teste em editor.rs)
- Desempenho: /api/sessoes a frio 66 s (JS 39 s), quente 2 s (JS 1–4 s). Dá para melhorar o parse a frio depois
- Revisor Fable (reviewer, model fable) rodando sobre chat_processo/rotas/transcript

- [x] Revisor Fable: 7 achados no chat; corrigidos 1-4,6,7 (toolUseID na resposta do can_use_tool, sem 2º initialize, processo que cai vira erro, agentes sem sessão = false, commands_changed, sondas sem permission-prompt-tool). 5 (fork com rewind/compactação) fica como detalhe
- [x] Chat real pelo Rust funcionou (Haiku: sessão criada, resposta, ociosa) — /c/tmp/teste-chat.js
- [x] Cache em disco do estado dos transcripts (%LOCALAPPDATA%\Red Code\cache-transcripts\*.z, deflate, 29 MB): 2ª abertura 5 s (JS 39 s sempre); sal fixo em sal.bin
- [x] Casca escrita e compila: rust/app/src/{main,janelas,clipe,sistema,atualizacao,migracao}.rs + ponte.js (painelDesktop via /api/desktop + X-Janela; yt por postMessage no quadro)

- [x] Navegador embutido (rust/app/src/navegador.rs): CDP pelo WebView2 (mundo isolado, Input.*, captureScreenshot), pasta WebView2-navegador própria, permissões negadas, rede para a porta do painel bloqueada (WebResourceRequested com source kinds), lista navegador.json, dono por conversa, item na bandeja. Testado por chat real (Haiku): ler com iframe, digitar, selecionar, clicar (inclusive no iframe), senha recusada, fora da lista recusado, painel bloqueado de dentro da página, print
- [x] Formatador na página: vendor/prettier/{prettier,php,markdown,yaml,sql-formatter}.js (cópia dos pacotes; UMD com o define do Monaco escondido no carregamento). Testado no navegador com a CSP do editor
- [x] Espaço em disco: disco.rs (relatorio, acao, poda_avatars, poda_movidas, aplica_agendados) + rotas GET/POST /api/disco + seção em Configurações › Sistema. Podas não rodam em instância de teste (PAINEL_DADOS) salvo REDCODE_PODA_TESTE=1; testadas em ambiente falso C:	mp\poda (monta.js/confere.js). Espelho remoto NÃO é podado: o script só lista os últimos 7 dias, então "não listado" não quer dizer apagado no servidor; fica com apagar manual e aviso

- [x] Empacotar em Rust (empacotar.js: cargo build --release, zip "Red Code\Red Code.exe"): exe 14,4 MB, zip 9,9 MB (2.0.3: zip 293 MB, instalação 706 MB). Versão 3.0.0 em package.json/lock, Cargo e tauri.conf; novidades 3.0.0
- [x] Revisor Fable da casca: 11 achados, todos tratados. Reabrir espera o processo anterior (--apos <pid>) e não herda o env do perfil antigo; editor com alteração não salva pergunta antes de fechar (X da janela e sair/reiniciar), via __rcPodeFechar na ponte; permissões da janela (Notification; clipboard-read só na principal); falha ao instalar volta o cartão com erro; limpeza da migração só com assinatura do Electron; navegador nasce em about:blank com as proteções antes do 1º load e sem grantUniveralAccess; StartupApproved respeitado; vídeo solto preso à área de trabalho. #6 (instalar sozinho na abertura) virou decisão registrada na spec
- INCIDENTE corrigido: builds de teste regravaram o Run "RedCode.App" e o atalho do Menu Iniciar do usuário (que roda pelo clone com Electron). Restaurados com C:	mp
estaura\main.js (mesmas chamadas do Electron 2.0.3). Agora só o exe instalado grava (sistema::instalado); corrige_inicio_antigo removido. Testes com o 2.0.3 isolado ainda regravam o atalho (é o Electron): rodar o restaura depois

- [x] TESTE PONTA A PONTA 2.0.3 -> 3.0.0 (C:\tmp\e2e\atualiza.ps1, igual ao aplica.ps1 da 2.0.3): programa 706 MB -> 14 MB (485 MB de sobras do Electron apagadas só depois da janela + claude.exe), claude.exe reaproveitado (1 cópia compartilhada), painelPref_* migrados (tema claro aplicado), novidades 3.0.0 na 1ª abertura, /api/versao 3.0.0, chat real respondeu
- [x] Cenário de falha (falha.ps1): só claude.exe.old + npm bloqueado (REDCODE_CLAUDE_URL) -> nada apagado, sem marca de limpeza, o chat explica e tenta baixar de novo (claude_bin::explica_ausente; download único com trava). Sem WebView2: sistema::confere_webview2 avisa e sai antes de qualquer migração (só revisado, não dá para desinstalar o runtime aqui)
- [x] Revisor Fable 2ª passada: 11/12 ok; corrigidos a corrida do fechar duas vezes (PEDIDOS_FECHAR) e o download duplicado
- [x] Paridade final: 40 rotas, 38 iguais; diferenças esperadas (busca terminou no Rust e parou por tempo no JS; ids salgados por processo)

- [x] Novidades da 3.0.0 no formato da 2.0 (capa + 3 cartões com demos leve/migrou/disco, CSS .nov-peso/.nov-veio/.nov-uso), conferidas no tema escuro e claro
- [x] 2º teste ponta a ponta (C:\tmp\e2e\e2e2.js): 2.0.3 com conversa, nome, favorito, grupo e preferência -> 3.0.0. 15/16 automáticos OK; o 16º (nome na tela) falhou pelo seletor do teste, o print mostra o nome na lista. Continuar a conversa antiga, navegador, disco, Reiniciar (--apos) e --sair OK

## Falta (para a release, quando o Henrique pedir)
- commit da branch migracao-rust, merge no main, push e `node ferramentas/publicar-release.js` (o zip de dist/ já está pronto)
- publicar-release.js usa desktop/atualizacao.js só para conferir a versão anterior (3.0.0 não tem "anterior" pelo cálculo dele: conferir manualmente que uma 2.0.3 vê a release)

## Próximo (antigo)
- TESTAR a casca na tela (porta 4319, PAINEL_DADOS=C:\tmp\rc-app-teste): janela, bandeja, atalho, editor/clipe, F5
- CASCA (rust/app): janela principal (janela.json, fechar=esconder), initialization_script com window.painelDesktop por fetch /api/desktop (o servidor ganha DESKTOP hook), on_new_window (editor/conversa/clipe), on_navigation (fora → navegador escolhido), bandeja, atalho global (atalhos.json), instância única, iniciar com o Windows (Run, --oculto), AUMID, atalho Menu Iniciar, WebView2 ausente → MessageBox, navegador embutido (CDP), atualização (release/zip/self-replace), migração da 2.0.x
- Formatador na página (vendor/prettier), empacotamento (zip), testes na tela

## (antigo) módulos que as rotas chamam
- extensoes.rs (rota) — ler extensoes.js
- lib.rs: registrar todos os mods, axum (fallback→rotas::trata em spawn_blocking; WS /ws/terminal → terminal::valida/conecta), inicia (automacao::inicia, manutencao::inicia, chat_processo::inicia_limpeza, players_externos::configura, remoto::configura, estaticos raiz)
- compilar e corrigir erros
- `reinicio.rs` (agendaReinicio/versaoServidor/cancelaTrocaPerfil/pedido_de_codigo/agendado), `manutencao.rs` (arquivaParadas, limpaSobrasGit, timers), `log.rs` (linha → servidor.log)
- `git_scm.rs` (Contexto, com_contexto, estado, diff, versoes, log, commit, commit_arquivo, branches, a_subir, hooks_com_efeito, avatar, acao, Erro/erro), `worktrees.rs`
- `automacao.rs` (do_perfil, valida_agendamentos, valida_pedido, roda_agendada, ciclo, eventos_desde), `alem.rs` (busca, resumo_dia, modelos, valida_modelos), `integracoes.rs` (hooks, github, valida_trello)
- `login.rs`, `plugins.rs`, `perfis_acoes.rs` (rota_lista, rota_acao), `credenciais.rs`, `novidades.rs` (lista: novidades.js → json)
- `midia.rs`, `video.rs` (video-navegador + video-nativo + ytm), `players_externos.rs`, `terminal.rs` (+ WS), `extensoes.rs` (rota), `estaticos.rs` (arquivo, modulo, vendor_extra; embutido no release)
- depois: `lib.rs` com axum (fallback → rotas::trata em spawn_blocking; WS /ws/terminal), app crate (casca)
- depois: git_scm.rs, worktrees, terminal (portable-pty), login, plugins, mídia/vídeo, automação, alem, integracoes, extensões; app crate (casca)
- depois: dados.json, perfis.rs, chat.rs (protocolo), git, editor, terminal, mídia, automação, casca, atualização
