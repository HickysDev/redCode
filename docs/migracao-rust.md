# Migração do Red Code para Rust

Branch `migracao-rust` (worktree `C:\ProjetosGit\redcode-rust`). A `main` continua soltando versões
em Node/Electron até a versão Rust passar na bateria de paridade.

## Objetivo

1. Trocar Electron + servidor Node por **um executável Rust** (Tauri 2 + WebView2 do Windows),
   com as mesmas funções, as mesmas rotas e os mesmos dados.
2. App mais leve: pacote de ~525 MB → alvo **< 25 MB** de zip; memória do servidor estável.
3. Parar de encher o disco (app e `%APPDATA%\Red Code`).
4. Quem tem o Red Code 2.0.x recebe a versão Rust **pela atualização normal**, sem perder nada.

## Decisões

| Ponto | Decisão | Por quê |
|---|---|---|
| Interface | A página atual (`index.html`, `editor.html`, `clipe.html`, Monaco, xterm) é mantida e roda no WebView2. | Reescrever 13,8 mil linhas de tela em UI nativa quebraria a paridade. O peso estava no Electron, não na página. |
| Servidor | `axum` em `127.0.0.1:4317`, com as **mesmas rotas, os mesmos parâmetros e o mesmo JSON**. Roda **dentro do mesmo processo** do app (thread tokio), sem filho. Mantém `requisicaoConfiavel` (`X-Painel` + Origin local, preflight sem CORS), a checagem de Host (421) e a de host/origin/token do WebSocket. | A página não muda. Fim do processo filho Node, do `ELECTRON_RUN_AS_NODE` e do `taskkill` de árvore. |
| Perfil (conta + identidade Git) | Na partida, **antes de subir o tokio**, o exe lê `perfis.json` e aplica o `envDoPerfil` no próprio ambiente (`CLAUDE_CONFIG_DIR`, `GIT_CONFIG_GLOBAL`, `GH_CONFIG_DIR`, `PAINEL_PERFIL`, `DISABLE_AUTOUPDATER=1`); todo filho (claude, git, gh, ssh, pty, powershell) herda. Trocar de perfil = o exe **se reabre** (mesmo fluxo do código 75 de hoje: espera conversas e terminais fecharem; o prazo só **avisa**, nunca mata conversa viva). Conversa de outra conta continua recebendo o env dela por spawn, como hoje. | Mesmo comportamento do Electron, sem mexer em env com threads rodando. |
| Modo só servidor | `Red Code.exe --servidor` sobe só o HTTP (sem janela). | Testes de paridade e uso pelo navegador. |
| Claude Code | O Rust fala o **protocolo stream-json do `claude.exe`** direto (o mesmo que o SDK JS usa): `--input-format stream-json --output-format stream-json`, `control_request`/`control_response` (initialize, interrupt, set_model, set_permission_mode, apply_flag_settings, stop_task, cancel_async_message, get_usage, supported models/commands via initialize, rewind_files, mcp_status, mcp_reconnect, mcp_toggle, can_use_tool, mcp_message). | Não existe SDK em Rust. O protocolo é capturado do SDK atual por um **espião** (grava stdin/stdout reais) e vira teste de paridade. |
| MCP "painel" (diagnosticos, vscode_*, navegador_*) | Servidor MCP **in-process** pelo `mcp_message` do protocolo (igual ao `createSdkMcpServer`). | Mesmo comportamento, sem processo extra. |
| `forkSession` | Reimplementado em Rust: copia o `.jsonl` até o `uuid` numa sessão nova, trocando `sessionId`. | No SDK JS é só leitura e escrita de arquivo. |
| `claude.exe` (260 MB) | **Não vai no zip.** Uma cópia só em `%LOCALAPPDATA%\Red Code\claude\<versão fixada>\claude.exe` (pacote `@anthropic-ai/claude-agent-sdk-win32-x64` 0.3.296, o mesmo do SDK de hoje). Ordem na abertura: (1) já existe a da versão fixada → usa; (2) a da instalação Electron (`resources\app\node_modules\@anthropic-ai\claude-agent-sdk-win32-x64\`) **da mesma versão** (lida do `package.json` ao lado) → **copia** (não move) e confere rodando `--version`; (3) baixa o tarball dessa versão do registry do npm e confere o `integrity` (sha512); (4) nada deu → usa `claude.exe` do PATH (como o `login.js` hoje) e avisa na tela. `DISABLE_AUTOUPDATER=1` sempre no env (senão o exe compartilhado se renomeia para `.old` e todos os perfis ficam sem chat). `.old.*` e versões antigas só são apagados **depois** que a cópia da versão fixada respondeu ao `--version`. | 520 MB eram duas cópias `.old` que o auto-update do Claude deixa. O zip cai de centenas de MB para poucos. |
| Formatação (prettier, plugin-php `phpVersion 5.3`, sql-formatter) | Passa a rodar **na página**: builds standalone de navegador das versões **exatas instaladas hoje** (fixadas no package.json, sem `^`), com os plugins de todos os parsers de `editor-arquivos.js:157` (babel/estree, typescript, html/vue, markdown, yaml, postcss, graphql, php) e as mesmas opções. **Muda na página:** `editor-recursos.js:132` chama a função local em vez de `/api/editor/formatar`, com o mesmo limite de 2e6 e as mesmas mensagens dos erros 413/415/422. | Mesma saída que hoje, sem Node. Teste byte a byte com os mesmos arquivos nas duas versões. |
| Diagnóstico JS (`node --check`, também no MCP `diagnosticos`) | Usa o `node.exe` do sistema (ou o portátil, se já baixado); sem Node, devolve `verificado:false` com aviso. `php -l` igual. | Hoje usa o `process.execPath` (Node do Electron); no Rust o exe é o próprio app. |
| Host de extensões do VS Code | Mantido, mas precisa de JS: usa o `node.exe` do sistema se houver; senão baixa o Node portátil oficial (zip de nodejs.org, conferindo o SHASUMS256) quando a pessoa liga a primeira extensão **ou já na 1ª abertura, se ela já tem extensão ligada**. Os scripts `extensoes-host.js`/`extensoes-vscode.js` continuam em JS, embutidos no exe. O `fork()` com canal IPC vira **JSON por linha no stdio** (adaptador no host troca `process.send`/`on('message')` por stdout/stdin). | É a única parte que precisa de runtime JS; quem não usa extensão não paga. |
| Terminal | `portable-pty` (ConPTY) + WebSocket do axum, mesmo protocolo de mensagens do `terminal.js`. | |
| SSH (remotos) | `ssh.exe` do Windows (já usado em boa parte do `remoto.js`); o login por senha do `ssh2` vira `russh`. | |
| Mídia, vídeo, voz | Os scripts PowerShell atuais (`midia.ps1`, `video-navegador.ps1`) são **mantidos** e embutidos no exe; o Rust só os sobe e lê a saída, como hoje. `yt-dlp` igual. | Paridade direta; a parte cara já era o PowerShell. |
| Navegador embutido do Claude | Janela WebView2 separada (perfil próprio), controlada por **CDP do WebView2** (`CallDevToolsProtocolMethod`): `Page.createIsolatedWorld` + `Runtime.evaluate` (mundo isolado), `Input.dispatchMouseEvent/KeyEvent/insertText`, `Page.captureScreenshot`. Segurança igual à de hoje: `PermissionRequested` sempre negado, `DownloadStarting` cancelado, `WebResourceRequested` bloqueia **todo tipo de recurso** para as portas do painel e do controle e só deixa página/iframe da lista branca; redirect para proibido para a página. Mesmo servidor de controle HTTP com token, Host exato e POST JSON ≤ 1 MB. | Equivalente às APIs do Electron usadas hoje. |
| Ponte `window.painelDesktop` | Script de inicialização do WebView que cria o mesmo objeto, falando com o Rust pelo IPC do Tauri (capability liberada só para `http://127.0.0.1:<porta>`). | A página não muda. |
| Dados | Mesmos lugares e formatos: `%APPDATA%\Red Code\` (`dados.json`, `perfis\`, `janela.json`, `atalhos.json`...), `localStorage` do WebView2 migrado (ver Atualização). Pasta de dados do WebView2: `%APPDATA%\Red Code\WebView2\` (com Cache/Code Cache/GPUCache dele, que entram no "Espaço em disco"). | |
| Casca | Mantém o AUMID `RedCode.App`, o argumento `--oculto` e **o mesmo valor** na chave Run do Windows (não duplica o "iniciar com o Windows"), o atalho `Red Code.lnk` do Menu Iniciar, a instância única (`--sair`, `--assumir-servidor`), bandeja, atalho global e janelas extras como no `desktop/main.js`. | Atalho fixado, notificações e autostart continuam valendo. |
| WebView2 ausente | Antes de criar a janela, o exe confere o runtime. Sem ele: MessageBox nativo explicando e oferecendo baixar o instalador oficial da Microsoft (Evergreen bootstrapper) e reabrir. `WebView2Loader` estático (sem DLL ao lado). | O Electron não dependia dele; sem isso a máquina ficaria sem app. |

## Atualização da 2.0.x (Electron) para a 3.0.0 (Rust)

O atualizador da 2.0.3 aceita: release "latest", tag `vX.Y.Z` maior, asset `*portatil*.zip`, zip com
`Red Code\Red Code.exe`. Ele copia por cima com `robocopy` sem `/PURGE` e abre o exe.

1. Release `v3.0.0` com `RedCode-portatil-win64.zip` = pasta `Red Code\` com o `Red Code.exe` do Rust
   (só ele: o loader do WebView2 é estático). O Electron 2.0.x baixa, troca e abre o exe novo normalmente.
2. Na 1ª abertura, o exe Rust faz a **migração**:
   - pega o `claude.exe` da instalação antiga, se for da versão fixada (ver Decisões);
   - copia o `localStorage` da página (preferências `painelPref_*`: tema, atalhos, vídeo, novidades vistas)
     do perfil do Electron (`%APPDATA%\Red Code\Local Storage\leveldb`) para o WebView2 (leitura do leveldb
     em Rust, gravação pela página via script no 1º carregamento);
   - **só depois** que (a) a 1ª janela abriu com a página carregada e (b) há `claude.exe` da versão fixada funcionando:
     apaga as sobras do Electron na pasta do programa (`resources\`, `locales\`, `*.pak`, `*.dll` do Chromium,
     `LICENSES.chromium.html`, `snapshot_blob.bin` etc. — **lista fechada**, nunca "tudo que não conheço").
     Se (a) ou (b) falhar, nada é apagado e a migração tenta de novo na abertura seguinte;
   - apaga caches do Chromium em `%APPDATA%\Red Code` (`Cache`, `Code Cache`, `GPUCache`, `Dawn*Cache`) depois de migrar
     o `localStorage`. **`Partitions\` não é apagada**: tem os cookies do navegador embutido, cifrados com a chave do
     Electron. Os logins feitos nele precisam ser refeitos uma vez no navegador novo (avisado nas novidades); a pasta
     aparece no "Espaço em disco" para a pessoa apagar se quiser.
3. A partir da 3.0.0 o atualizador Rust usa **o mesmo critério** (mesmo asset, mesma estrutura), mas troca
   o próprio exe com rename (`Red Code.exe` → `Red Code.old.exe`, novo no lugar, reabre; o `.old` é apagado na
   abertura seguinte). Sem PowerShell, sem esperar 2 min.
4. Quem roda pelo clone (git): o `pull` traz a pasta `rust/`; o `npm run desktop` antigo continua funcionando até a
   pessoa trocar para `cargo run` (documentado). O clone não é migrado à força.

5. **Mudança consciente (revisão Fable):** a 2.0.x empacotada baixava e instalava a versão nova na própria abertura
   (com tela de espera). A 3.0.x confere 8 s depois de abrir e a cada 6 h, e mostra o cartão "Atualizar"; instalar é
   sempre por clique (nada troca o programa sem a pessoa ver).
6. Só o `Red Code.exe` instalado (sem `PAINEL_FONTE`/`PAINEL_DADOS`) grava "Iniciar com o Windows" e o atalho do Menu
   Iniciar. Um build de teste ou rodando pelo código nunca toma o lugar do app que a pessoa usa.

## Disco: o que muda

| Onde | Hoje | Depois |
|---|---|---|
| Pasta do programa | ~1,1 GB (Electron 330 MB + node_modules 750 MB, sendo 520 MB de `claude.exe.old.*`) | exe ~15 MB |
| `claude.exe` | 1 cópia por instalação + `.old` | 1 cópia compartilhada; `.old` e versões antigas apagadas na abertura |
| `perfis\backups\<ts>` | sem poda (3,2 GB aqui) | **sem poda automática** (é a única cópia da conta ou identidade apagada, com as conversas dela). Só listado no "Espaço em disco", item por item, com tamanho, se tem conversas e botão Apagar com confirmação |
| `~\.claude\backups\<ts>` | sem poda | **sem poda automática** (guarda agente apagado e backups manuais do usuário). As cópias de `settings.json` que o app cria passam para a subpasta `redcode-settings\<ts>` e só essas são podadas (mantém 20) |
| `anexos\AAAA-MM-DD` | sem poda | **sem poda automática**: o que fica em `anexos\` é justamente o que não foi para o transcript (a 6ª imagem em diante, formatos fora da lista, outros arquivos), então é a única cópia. Só no "Espaço em disco", com apagar manual por pasta de dia |
| `avatars\` | sem poda | apaga com mais de 30 dias (é só cache, volta sozinho) |
| espelho de transcripts remotos | sem poda | apaga o que o servidor deixou de listar por **30 dias de listagens bem-sucedidas** (servidor fora do ar não conta) |
| `redcode-movidas` | sem poda | apaga o original com mais de 30 dias **só se** a cópia existe na conta de destino com tamanho igual ou maior |
| caches do Chromium (Electron) | ~420 MB | apagados na migração; os do WebView2 aparecem no "Espaço em disco" com "Limpar cache" |
| Configurações › Sistema | — | novo item "Espaço em disco": tamanho de cada item acima, o que é automático e o que é manual. Nunca apaga transcript |

Transcripts (`projects\*.jsonl`) são do Claude Code e **não** são apagados pelo app.

## Bugs que entram corrigidos

Do inventário (arquivo:linha do JS atual):

- `dados.json` gravado sem atomicidade e zerado se o JSON corromper (server.js:1734) → grava em tmp + rename; JSON inválido vira `dados.json.corrompido-<ts>` e o app avisa, em vez de apagar tudo.
- caches sem limite em memória (server.js:70, 75–99, 871–897, 1176–1205, 1258, 1444, 1521) → LRU com teto por quantidade **e** por bytes.
- `createReadStream` sem tratamento de erro pode derrubar o servidor (server.js:1620, 1691, 3494) → erro vira 404.
- long-poll do chat serializa o estado a cada 400 ms (server.js:2669) → notificação por versão (`tokio::sync::watch`).
- `agendaReinicio` sem prazo segura a automação (server.js:2363) → prazo de 30 min e aviso.
- `/api/voz` não mata o PowerShell quando a página desiste (server.js:3331) → mata ao desconectar e prazo de 5 min.
- timers de `Promise.race` nunca cancelados (chat.js:579…652; vscode-ponte.js:36) → `tokio::time::timeout`.
- watcher recursivo deixa timers vivos ao fechar (server.js:1220) → corrigido.
- porta ocupada por outro programa: retry infinito silencioso (desktop/main.js:195) → aviso na bandeja.
- "Continuar editando" fecha o navegador antes de perguntar (main.js:627) → pergunta antes.
- `reabrirAposAtualizar` marcado antes de confirmar (main.js:884) → marca depois.
- `atalhoJanela(null)` vira "null" (preload.js:18) → trata como ausente.
- robocopy sem `/PURGE` deixa sobras (atualizacao.js:136) → atualizador novo troca só o exe.
- erro interno (`e.message`) devolvido ao cliente em rotas sensíveis → mensagem amigável; detalhe só no log.

## Estrutura

```text
rust/
  Cargo.toml                 workspace
  servidor/                  crate lib: axum, rotas, estado, módulos (um arquivo por módulo do JS: chat.rs, perfis.rs, git_scm.rs...)
  app/                       crate bin Tauri: janelas, bandeja, atalho, instância única, navegador, atualização, migração
  paridade/                  testes: sobe o server.js (porta A) e o Rust (porta B) com cópias da mesma pasta de dados e compara as respostas
ferramentas/espiao-claude.js grava o protocolo real SDK ↔ claude.exe para os testes do chat
```

Os arquivos de página (`index.html`, `editor.html`, `clipe.*`, `formatador.*`, `tasks.js`, `editor*.js`), as libs de
`/vendor/` (monaco-editor/min, xterm, addon-fit, popper, tippy, marked, dompurify, prettier standalone), a pasta
`extensao/` (copiada para os dados ao subir), os `.ps1` e os scripts do host de extensões são embutidos no exe com `include_bytes!` (build de release) ou lidos da pasta (debug).

## Fases e critério de pronto de cada uma

| Fase | Entrega | Pronto quando |
|---|---|---|
| 0 | Esqueleto: Tauri + axum + estáticos + `/api/versao` + `--servidor`; empacotamento e zip no layout do atualizador | a página abre no exe Rust e mostra a lista vazia |
| 1 | Leitura dos transcripts: sessões, sessão, projetos, tasks, busca, exportar, imagem, arquivo, dados e escrita do `dados.json` (renomear, arquivar, favorito, grupos, pastas...) | paridade 100% nas GETs com os transcripts reais (cópia) |
| 2 | Chat: protocolo do `claude.exe`, permissões, perguntas, plano, modos, parar, tarefas em 2º plano, comentários, MCP painel, uso, modelos, comandos, voltar, ramificar, MCP status/ação, conta reserva | os roteiros gravados pelo espião se repetem com o Rust; conversa real de teste funciona na tela |
| 3 | Git, worktrees, editor (ler/salvar cp1252, árvore, busca, diagnósticos, retratos), terminal, perfis, login | paridade das GETs + roteiro manual na tela |
| 4 | Mídia, vídeo no canto, voz, yt-dlp, players externos, YT Music Desktop | roteiro manual |
| 5 | Automação (fila, agendadas), plugins, agentes, regras, hooks, GitHub, Trello, remotos, credenciais, extensões VS Code | paridade + roteiro manual |
| 6 | Casca: bandeja, atalho global, instância única, janelas extras, splash, iniciar com o Windows, navegador embutido, notificações | roteiro manual |
| 7 | Atualização + migração da 2.0.x + limpeza de disco | instalação 2.0.3 de teste (pasta separada, `PAINEL_DADOS` separado) atualiza para o zip 3.0.0 local e: lista de conversas igual; `painelPref_*` migrados; contas ainda logadas; extensões ligadas funcionando; um único autostart; conversa real respondendo; tamanho em disco medido antes e depois. Cenários de falha: sem WebView2; só `claude.exe.old`; registry do npm bloqueado. Em todos, nada é apagado e o app explica |

Revisão: a cada fase, um revisor (modelo Fable; pedido do Henrique em 23/12/2026: "deixe um revisor no modelo fable para ir vendo se as funcionalidades estão iguais e funcionando") recebe o inventário da fase, o código JS de referência e o Rust novo,
roda a bateria de paridade e devolve divergências. Fase só fecha com ele sem divergência aberta.

## Riscos

- **Protocolo do `claude.exe` muda entre versões** → versão do `claude.exe` fixada junto com o app (como hoje com o SDK); o espião roda de novo a cada troca de versão.
- **localStorage do Electron** não migrar → o app abre com as preferências padrão (sem perder conversa nem dado do servidor). Teste dedicado na fase 7.
- **Navegador embutido por CDP** com comportamento diferente do `sendInputEvent` → testar clique/digitação no programador7.
- **Formatador na página** com saída diferente → teste com os mesmos arquivos nas duas versões (precisa dar byte a byte igual).
- **Teste nunca no Red Code aberto do usuário** (porta 4317 e `%APPDATA%\Red Code` reais): sempre porta própria e `PAINEL_DADOS`/`CLAUDE_CONFIG_DIR` temporários.
- **Testes de recusa** na bateria: sem `X-Painel`, Origin de fora, Host errado (421), token do WS errado. O Rust tem de recusar igual.
- Release 3.0.0 só sai com pedido do Henrique, depois da fase 7.
