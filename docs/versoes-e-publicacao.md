# Versões, novidades e publicação

## Regra

Quando o usuário pede **commit e push**, a entrega é a versão nova completa, sem perguntar de novo:

1. **Versão**: subir o `version` do `package.json` (1.0.9 → 1.0.10). Uma versão por publicação.
2. **Novidades**: acrescentar a versão no topo do `novidades.js` com o que entrou.
3. **Commit**: `git add` só dos arquivos da tarefa (nunca `-A`). Mensagem
   `Versao X.Y.Z: resumo` + lista do que entrou + linha `Co-Authored-By`.
4. **Push** no `main`.
5. **Exe**: `node empacotar.js` → `dist/Red Code/Red Code.exe` e `dist/RedCode-portatil-win64.zip`.
6. **Release**: `node ferramentas/publicar-release.js` (tag `vX.Y.Z`, notas do `novidades.js`, zip
   anexado). No fim o script confere que a versão anterior enxerga a nova.

Sem pedido de push, não publicar: só deixar pronto e perguntar.

## novidades.js

```js
module.exports = [
    { versao: '1.0.9', data: '2026-11-11', itens: [
        'Player com disco: passe o mouse na capa do player e ela vira um vinil girando, com ...',
    ] },
    // ... versões anteriores, a mais nova em cima
];
```

- Um item por novidade, do jeito que a pessoa usa: **"Título curto: o que mudou"** (o título vira
  negrito no modal). Correção também entra, se a pessoa percebia o problema.
- O mesmo texto vira a nota da release no GitHub.
- A tela mostra num modal, na primeira abertura depois de atualizar, as versões entre a que estava
  instalada (`painelPref_novidadesVistas`) e a atual. Fica "vista" só ao fechar o modal (a página
  recarrega quando o servidor sobe). Na primeira vez com o recurso, mostra só a atual.
- **Configurações › Sistema › Ver novidades** mostra de novo só a última atualização baixada
  (`painelPref_novidadesDesde`), não o histórico inteiro.
- Rota: `GET /api/novidades` → `{ versaoApp, versoes }` (relê o arquivo a cada pedido).

## Como o app se atualiza

- **Exe**: 8 s depois de abrir e de 6 em 6 h, a casca (`rust/app/src/atualizacao.rs`; na 2.0.x era
  `desktop/atualizacao.js`) consulta a última release; achando versão maior com um asset
  `/portatil.*\.zip$/`, mostra o cartão acima do player. Baixa e, ao reiniciar, troca o próprio exe
  (o antigo vira `Red Code.old.exe`, apagado na abertura seguinte). Os dados em `%APPDATA%\Red Code`
  não são tocados. Da 2.0.x para a 3.0 a migração está em [migracao-rust.md](migracao-rust.md).
- **Configurações › Sistema › Buscar atualizações** confere na hora (e traz de volta uma versão
  dispensada).
- **Pelo código (clone)**: ao abrir, `git fetch` + `pull --ff-only` se a pasta estiver limpa. O
  `package-lock.json` alterado sozinho é restaurado antes; outras alterações locais travam o pull e o
  log diz quais arquivos. Mudou `package.json` → `npm install`; mudou `desktop/` → o app reabre.

## Empacotar

Desde a 3.0.0 o exe é o Red Code em Rust (pasta `rust/`, Tauri + WebView2; ver
[migracao-rust.md](migracao-rust.md)). `empacotar.js` roda `cargo build --release -p red-code` e monta
`dist/Red Code/Red Code.exe` (~14 MB) e o zip (~10 MB). A página (index.html, editor, Monaco, xterm,
`vendor/`, `extensao/`) vai **embutida no exe**: arquivo novo da raiz precisa entrar na lista
`RAIZ_ARQUIVOS` de `rust/servidor/build.rs`. O `claude.exe` não vai no zip (o app reaproveita o da
instalação anterior ou baixa do npm, uma cópia em `%LOCALAPPDATA%\Red Code\claude`).

- A versão tem de bater em três lugares: `package.json`, `rust/Cargo.toml` e `rust/app/tauri.conf.json`
  (o `empacotar.js` recusa se não baterem).
- O zip mantém `Red Code\Red Code.exe`: é o que o atualizador da 2.0.x (Electron) espera.
- Rodar pelo código continua com Electron + `server.js`; rota nova do servidor Rust que a página usa
  precisa de uma resposta no `server.js` também (nem que seja explicando que é só da 3.0).
