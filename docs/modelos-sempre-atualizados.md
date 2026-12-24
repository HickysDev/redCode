# Modelos sempre atualizados (spec)

## Objetivo
Modelo novo da Anthropic (hoje: Opus 5.6 e Sonnet 5.6) aparece no Red Code sozinho, sem editar código nem
publicar versão. Hoje a lista já vem do Claude Code (`/api/modelos-claude` → `supportedModels`, cache de 6 h),
mas o Claude Code está **fixado** em 0.3.296 / 2.1.296 (que só conhece até Opus 5.5) e a página e o
servidor têm ids fixos (`claude-opus-5-5` etc.).

Medido em 24/12/2026: npm `@anthropic-ai/claude-agent-sdk-win32-x64` latest = 0.3.358 (CLI 2.1.358);
`supportedModels` dele: `opus` → Opus 5.6, `sonnet` → Sonnet 5.6, `fable` → Fable 5.2, mais as anteriores.

## A. Claude Code que se atualiza sozinho (`rust/servidor/src/claude_bin.rs`)
- **Raiz das versões**: `%LOCALAPPDATA%\Red Code\claude\` (como hoje). Instância de teste (`PAINEL_DADOS`)
  só lê essa raiz e nunca a atualiza; com `REDCODE_CLAUDE_ATUALIZA=1` ela usa uma raiz própria,
  `<PAINEL_DADOS>\claude\`, e aí pode se atualizar (o real não é tocado).
- **Cada versão** fica em `claude\<versão do pacote>\claude.exe` + `cli.txt` com a 1ª palavra da saída do
  `claude.exe --version` gravada na instalação (ex.: `2.1.358`). Ninguém monta esse número na mão. A versão
  embutida (`VERSAO_PACOTE` 0.3.296) sem `cli.txt` vale `remoto::VERSAO_CLAUDE`, como hoje.
  `fixado_responde(versão)` confere o exe daquela pasta contra o `cli.txt` dela.
- **Qual usar** (`versao_atual()`): `atual.json` = `{ versao, anterior, recusada }`. Usa `versao` se o exe
  dela responder; senão `anterior`; senão a embutida. Ao cair para outra, corrige o `atual.json` e registra.
  `pasta()`/`fixado()`/`caminho()` usam a versão escolhida. `baixa()` (download da embutida, migração e
  `explica_ausente`) e `de_instalacao_antiga()` gravam **sempre** na pasta da embutida, como hoje.
- **`verifica_atualizacao()`**: 2 min depois de abrir e a cada 6 h; desligada com `REDCODE_CLAUDE_FIXO=1`;
  mesma trava (`TRAVA`) do `baixa`. Pasta temporária com nome por processo (`claude-baixando-<pid>`), nos
  dois downloads.
  1. `GET https://registry.npmjs.org/@anthropic-ai/claude-agent-sdk-win32-x64/latest` → `version`,
     `dist.tarball` (tem de começar por `https://registry.npmjs.org/`), `dist.integrity` (`sha512-...`).
     Segue só se `version` > atual e `version` != `recusada`.
  2. Baixa, confere o sha512 com o `integrity`, extrai só o `claude.exe` para `claude\<versão>\`
     (temporária + rename).
  3. Confere: `--version` responde (vira o `cli.txt`) e o **teste do protocolo** (handshake `initialize` das
     sondas, igual ao `modelos_disponiveis`, com o exe novo) devolve lista de modelos não vazia.
  4. Passou: grava `atual.json` (`anterior` = a que estava, escrita atômica), limpa o `CACHE_MODELOS` e roda
     o `limpa_antigos` (mantém atual e anterior; pasta em uso por conversa aberta não sai e fica para o
     próximo ciclo). Conversas abertas seguem no exe antigo; as novas usam o novo.
  5. Falhou em 2 ou 3: apaga a pasta da versão, grava `recusada` = essa versão (o ciclo não tenta de novo até
     sair outra mais nova) e registra. Falha de rede (1): só registra.
- **Lista de modelos**: `modelos_disponiveis()` sempre sobe um processo novo com o exe da versão escolhida
  (não reaproveita conversa viva, que pode estar no exe antigo). O teste A.3 usa a mesma função, recebendo o
  exe e a versão do pacote para o `CLAUDE_AGENT_SDK_VERSION`.
- Exe da versão atual que some ou para de responder: cai para a anterior (ou a embutida) e a que falhou vira
  `recusada` (o ciclo não a baixa de novo). No teste com raiz própria, a embutida é copiada da raiz real.
  A partir da 2ª atualização a embutida sai do disco; se um dia faltarem todas, o `baixa()` a traz de volta.
- **Sem volta automática** em tempo de conversa (sair antes do `init` também acontece sem login, com
  `--resume` de sessão que sumiu ou cwd inválido; daria falso positivo). A anterior fica no disco.
- `CLAUDE_AGENT_SDK_VERSION`: conversa local usa a versão escolhida; **conversa remota continua com o
  `VERSAO_SDK` fixo** (o remoto segue no CLI fixado do `remoto.rs`).
- Fora do escopo: servidores remotos; o Red Code pelo clone (Electron + SDK do `package.json`).

## B. Sem ids fixos de modelo
- `index.html`: função `modeloMaisNovo(familia)` = o `principal` da família em `OPCOES_MODELO` (lista do
  Claude Code); sem lista, o valor de hoje. Usada em: sugestão de modelo (`sugereModelo`, com o nome da lista),
  padrão quando a pessoa nunca escolheu (`lePref('padraoModelo', ...)` nos 4 lugares: linhas 6331, 8810, 9628
  e 11791), "continuar em nova" (aceita qualquer id de opus/sonnet/haiku que esteja na lista) e os `<select id="agModelo">` das tarefas agendadas (montados com o
  principal de haiku/sonnet/opus).
- Padrão salvo que era o mais novo da família: quando chega um mais novo da mesma família, o padrão sobe junto
  e um recado avisa ("Modelo padrão agora é Opus 5.6"). Guardado em `painelPref_modelosPrincipais`
  `{ familia: id }` da leitura anterior. Escolha de versão antiga (não-principal) não é mexida.
- `automacao.rs`: `MODELOS_OK` vira "id `claude-(opus|sonnet|haiku)-<versão>`" (o Fable continua fora das
  automáticas, como hoje); o padrão sem modelo vira o Opus mais novo da lista em cache, senão `claude-opus-5-5`.
- As `<option>` fixas do HTML (3718-3721) ficam só como lista inicial sem rede.

## Riscos
- Claude Code novo que mude o protocolo stream-json além do handshake: o teste não pega. A anterior fica no
  disco; voltar é apagar a pasta da nova (o `versao_atual()` cai para a anterior sozinho).
- Disco: atual + anterior (~330 MB cada), mantido pelo `limpa_antigos` a cada atualização.
- npm bloqueado: nada muda, o log explica.

## Pronto quando
- Instância de teste com `REDCODE_CLAUDE_ATUALIZA=1` parte da 0.3.296, sobe sozinha para a 0.3.358, mostra
  Opus 5.6 e Sonnet 5.6 na Nova conversa, sugestão e tarefas agendadas sem editar código, e uma conversa
  real (Haiku) responde pelo exe novo.
- Com o npm bloqueado, nada muda e o log explica. Paridade das rotas sem regressão.
