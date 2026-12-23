// Recursos de editor "de verdade" por cima do Monaco: codificação, fim de linha, linguagem, indentação,
// formatar documento (PHP, SQL, Markdown, YAML...), autocompletar de PHP e SQL, configurações, salvar
// automático, buscar em arquivos. Tudo aparece na paleta de comandos (F1) e no menu de contexto.
// Roda depois do editor.js: usa as mesmas variáveis (editor, atual, abas, monaco, pede, recado...).
'use strict';
(async () => {
    await monacoPronto;

    // ---------- Configurações (guardadas só o que a pessoa mudou) ----------
    const CHAVE = 'painelEditorRecursos';
    let cfg = {};
    try { cfg = JSON.parse(localStorage.getItem(CHAVE) || '{}') || {}; } catch (e) { cfg = {}; }
    const guarda = () => { try { localStorage.setItem(CHAVE, JSON.stringify(cfg)); } catch (e) { /* sem armazenamento */ } };
    const padrao = { quebra: false, minimapa: !EMBUTIDO, invisiveis: false, formatarAoSalvar: false, aparar: false, novaLinhaFinal: false, autoSalvar: false, sticky: true, tamanhoTab: null, fonte: null };
    const valor = (k) => (cfg[k] === undefined ? padrao[k] : cfg[k]);

    function aplicaConfig() {
        const o = {
            wordWrap: valor('quebra') ? 'on' : 'off',
            minimap: { enabled: valor('minimapa') },
            renderWhitespace: valor('invisiveis') ? 'all' : 'selection',
            stickyScroll: { enabled: valor('sticky') },
        };
        if (valor('fonte')) o.fontSize = valor('fonte');
        editor.updateOptions(o);
    }
    // Comportamento de editor padrão (o Monaco já traz o resto: multi-cursor, achar e substituir, dobrar, comentar, mover linha...)
    editor.updateOptions({
        mouseWheelZoom: true, linkedEditing: true, bracketPairColorization: { enabled: true }, guides: { bracketPairs: true, indentation: true },
        autoClosingBrackets: 'languageDefined', autoClosingQuotes: 'languageDefined', autoSurround: 'languageDefined', autoIndent: 'full',
        formatOnPaste: false, suggestOnTriggerCharacters: true, quickSuggestions: { other: true, comments: false, strings: true },
        wordBasedSuggestions: 'allDocuments', snippetSuggestions: 'inline', tabCompletion: 'on', parameterHints: { enabled: true },
        smoothScrolling: true, cursorSmoothCaretAnimation: 'on', cursorBlinking: 'smooth', folding: true, showFoldingControls: 'mouseover',
        occurrencesHighlight: 'singleFile', selectionHighlight: true, matchBrackets: 'always', dragAndDrop: true, contextmenu: true,
        columnSelection: false, multiCursorModifier: 'alt', rulers: [], renderLineHighlight: 'all', lineNumbers: 'on', glyphMargin: false,
    });
    aplicaConfig();
    // Zoom com Ctrl + roda do mouse: guarda o tamanho novo
    editor.onDidChangeConfiguration((e) => { if (e.hasChanged(monaco.editor.EditorOption.fontSize)) { const t = editor.getOption(monaco.editor.EditorOption.fontSize); if (t !== (valor('fonte') || (EMBUTIDO ? 14 : 13))) { cfg.fonte = t; guarda(); } } });

    // ---------- Escolha numa lista (a paleta de escolha: Monaco avulso não traz a do VS Code) ----------
    let fechaEscolha = null;
    function escolhe(titulo, itens, atualValor) {
        return new Promise((resolve) => {
            if (fechaEscolha) fechaEscolha(undefined);
            const caixa = document.createElement('div');
            caixa.className = 'pk';
            caixa.innerHTML = `<input class="pk-campo" placeholder="${esc(titulo)}" autocomplete="off"><div class="pk-lista" role="listbox"></div>`;
            document.body.appendChild(caixa);
            const campo = caixa.querySelector('input'), lista = caixa.querySelector('.pk-lista');
            let visiveis = itens, marcado = Math.max(0, itens.findIndex(i => i.valor === atualValor));
            const desenha = () => {
                lista.innerHTML = visiveis.map((i, n) => `<button class="pk-item" role="option" data-n="${n}" aria-selected="${n === marcado}"><span>${esc(i.rotulo)}${i.valor === atualValor ? ' ✓' : ''}</span>${i.detalhe ? `<small>${esc(i.detalhe)}</small>` : ''}</button>`).join('') || '<div class="pk-vazio">Nada encontrado</div>';
                lista.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' });
            };
            const fecha = (v) => { fechaEscolha = null; caixa.remove(); editor.focus(); resolve(v); };
            fechaEscolha = fecha;
            campo.addEventListener('input', () => { const t = campo.value.toLowerCase(); visiveis = itens.filter(i => (i.rotulo + ' ' + (i.detalhe || '')).toLowerCase().includes(t)); marcado = 0; desenha(); });
            campo.addEventListener('keydown', (e) => {
                if (e.key === 'Escape') { e.preventDefault(); fecha(undefined); }
                else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); if (visiveis.length) { marcado = (marcado + (e.key === 'ArrowDown' ? 1 : -1) + visiveis.length) % visiveis.length; desenha(); } }
                else if (e.key === 'Enter') { e.preventDefault(); if (visiveis[marcado]) fecha(visiveis[marcado].valor); }
            });
            lista.addEventListener('click', (e) => { const b = e.target.closest('[data-n]'); if (b) fecha(visiveis[Number(b.dataset.n)].valor); });
            campo.addEventListener('blur', () => setTimeout(() => { if (fechaEscolha === fecha) fecha(undefined); }, 150));
            desenha(); campo.focus();
        });
    }

    // ---------- Codificação, fim de linha, linguagem, indentação ----------
    const CODIFICACOES = [
        { rotulo: 'UTF-8', valor: 'utf8', detalhe: 'padrão da web' },
        { rotulo: 'UTF-8 com BOM', valor: 'utf8bom', detalhe: 'UTF-8 com marca no início do arquivo' },
        { rotulo: 'Windows-1252 (Latin-1)', valor: 'windows-1252', detalhe: 'legado em português (ISO-8859-1 + aspas e travessões)' },
    ];
    const codificacaoAtual = () => (atual.codificacao === 'utf8' && atual.bom ? 'utf8bom' : atual.codificacao);
    async function reabrirComCodificacao() {
        if (!atual) return;
        const v = await escolhe('Reabrir com codificação (relê o arquivo do disco)', CODIFICACOES.filter(c => c.valor !== 'utf8bom'), atual.codificacao);
        if (!v) return;
        if (sujo(atual) && !confirm('As alterações não salvas deste arquivo serão perdidas. Reabrir mesmo assim?')) return;
        try { await recarrega(atual, v); recado('Reaberto como ' + (v === 'utf8' ? 'UTF-8' : 'Windows-1252')); } catch (e) { recado(e.message); }
    }
    async function salvarComCodificacao() {
        if (!atual) return;
        const v = await escolhe('Salvar com codificação', CODIFICACOES, codificacaoAtual());
        if (!v) return;
        atual.codificacao = v === 'utf8bom' ? 'utf8' : v;
        atual.bom = v === 'utf8bom';
        await salvaAba(atual);
        avisaPagina(); atualizaBarra();
    }
    function fimDeLinha() {
        if (!atual) return;
        escolhe('Fim de linha', [{ rotulo: 'LF', valor: 'lf', detalhe: 'Linux/Mac' }, { rotulo: 'CRLF', valor: 'crlf', detalhe: 'Windows' }], atual.eol).then((v) => {
            if (!v) return;
            atual.modelo.pushEOL(v === 'crlf' ? monaco.editor.EndOfLineSequence.CRLF : monaco.editor.EndOfLineSequence.LF);
            atual.eol = v; $('stEol').textContent = v.toUpperCase(); avisaPagina(); atualizaBarra();
            recado('Fim de linha: ' + v.toUpperCase() + ' (vale ao salvar)');
        });
    }
    function mudarLinguagem() {
        if (!atual) return;
        const langs = monaco.languages.getLanguages().map(l => ({ rotulo: (l.aliases && l.aliases[0]) || l.id, valor: l.id, detalhe: l.id })).sort((a, b) => a.rotulo.localeCompare(b.rotulo));
        escolhe('Linguagem do arquivo', langs, atual.modelo.getLanguageId()).then((v) => { if (v) { monaco.editor.setModelLanguage(atual.modelo, v); avisaPagina(); atualizaBarra(); } });
    }
    function indentacao() {
        if (!atual) return;
        const o = atual.modelo.getOptions();
        escolhe('Indentação', [
            { rotulo: 'Indentar com espaços', valor: 'espacos' }, { rotulo: 'Indentar com tabs', valor: 'tabs' },
            { rotulo: 'Tamanho: 2', valor: 't2' }, { rotulo: 'Tamanho: 4', valor: 't4' }, { rotulo: 'Tamanho: 8', valor: 't8' },
            { rotulo: 'Converter indentação em espaços', valor: 'paraEspacos' }, { rotulo: 'Converter indentação em tabs', valor: 'paraTabs' },
            { rotulo: 'Detectar indentação pelo conteúdo', valor: 'detectar' },
        ], o.insertSpaces ? 'espacos' : 'tabs').then((v) => {
            if (!v) return;
            const m = atual.modelo;
            if (v === 'espacos') m.updateOptions({ insertSpaces: true });
            else if (v === 'tabs') m.updateOptions({ insertSpaces: false });
            else if (v[0] === 't') m.updateOptions({ tabSize: Number(v.slice(1)), indentSize: Number(v.slice(1)) });
            else if (v === 'paraEspacos') editor.getAction('editor.action.indentationToSpaces').run();
            else if (v === 'paraTabs') editor.getAction('editor.action.indentationToTabs').run();
            else m.detectIndentation(true, 4);
            avisaPagina(); atualizaBarra();
        });
    }

    // ---------- Formatar documento ----------
    // Monaco já formata JS, TS, CSS, SCSS, LESS, HTML e JSON. O resto (PHP, SQL, Markdown, YAML) roda aqui na página,
    // com Prettier (plugin de PHP no modo 5.3: mantém array() e sem sintaxe nova) e sql-formatter, carregados só na 1ª vez
    const carregados = {};
    // Os pacotes são UMD: sem esconder o define do Monaco eles virariam módulos AMD em vez de globais
    const carrega = (arq) => carregados[arq] || (carregados[arq] = new Promise((ok, falha) => {
        const amd = window.define;
        window.define = undefined;
        const s = document.createElement('script');
        s.src = '/vendor/prettier/' + arq;
        s.onload = () => { window.define = amd; ok(); };
        s.onerror = () => { window.define = amd; delete carregados[arq]; falha(new Error('Não consegui carregar o formatador (' + arq + ').')); };
        document.head.appendChild(s);
    }));
    const PARSERS = { php: 'php', md: 'markdown', markdown: 'markdown', yml: 'yaml', yaml: 'yaml' };
    async function formataNoServidor(modelo, texto) {
        const o = modelo.getOptions();
        const tabWidth = Math.min(8, Math.max(1, Number(o.tabSize) || 4)), useTabs = !o.insertSpaces;
        const ext = (modelo.uri.path.match(/\.([^./]+)$/) || [, ''])[1].toLowerCase();
        if (texto.length > 2e6) throw new Error('Arquivo grande demais para formatar.');
        if (ext === 'sql') { await carrega('sql-formatter.js'); return window.sqlFormatter.format(texto, { language: 'mysql', tabWidth, useTabs, keywordCase: 'upper' }); }
        const parser = PARSERS[ext];
        if (!parser) throw new Error('Não há formatador para arquivos .' + (ext || 'sem extensão') + '.');
        await carrega('prettier.js');
        await carrega(parser + '.js');
        const opcoes = { parser, tabWidth, useTabs, singleQuote: true, printWidth: 120, endOfLine: 'lf', plugins: [window.prettierPlugins[parser]] };
        if (parser === 'php') opcoes.phpVersion = '5.3';
        try { return await window.prettier.format(texto, opcoes); } catch (e) { throw new Error('Não consegui formatar: ' + String(e.message).split(/\r?\n/)[0]); }
    }
    const COM_FORMATADOR_DO_SERVIDOR = ['php', 'sql', 'markdown', 'yaml'];
    for (const lang of COM_FORMATADOR_DO_SERVIDOR) {
        monaco.languages.registerDocumentFormattingEditProvider(lang, {
            displayName: 'Red Code (Prettier / sql-formatter)',
            async provideDocumentFormattingEdits(modelo) {
                try {
                    const texto = await formataNoServidor(modelo, modelo.getValue());
                    return texto === modelo.getValue() ? [] : [{ range: modelo.getFullModelRange(), text: texto }];
                } catch (e) { recado(e.message); return []; }
            },
        });
    }

    // ---------- Autocompletar de PHP e SQL ----------
    const FUNCOES_PHP = 'array array_chunk array_combine array_count_values array_diff array_diff_key array_fill array_filter array_flip array_intersect array_key_exists array_keys array_map array_merge array_pop array_push array_reverse array_search array_shift array_slice array_splice array_sum array_unique array_unshift array_values array_walk arsort asort base64_decode base64_encode basename ceil chr count date date_default_timezone_set define defined dirname empty end error_log exit explode extract file_exists file_get_contents file_put_contents floor fopen fclose fputs fwrite function_exists header htmlspecialchars html_entity_decode implode in_array intval is_array is_dir is_file is_null is_numeric is_string isset json_decode json_encode krsort ksort max mb_strlen mb_strtoupper mb_strtolower mb_substr md5 microtime min mkdir mktime mysql_affected_rows mysql_close mysql_connect mysql_error mysql_fetch_array mysql_fetch_assoc mysql_fetch_object mysql_fetch_row mysql_insert_id mysql_num_rows mysql_query mysql_real_escape_string mysql_select_db mysqli_close mysqli_connect mysqli_error mysqli_fetch_all mysqli_fetch_assoc mysqli_insert_id mysqli_num_rows mysqli_prepare mysqli_query mysqli_real_escape_string mysqli_set_charset mysqli_stmt_bind_param mysqli_stmt_execute number_format ob_end_clean ob_get_clean ob_start pathinfo preg_match preg_match_all preg_quote preg_replace preg_replace_callback preg_split print_r printf rand realpath rename require require_once round rsort rtrim session_destroy session_start setlocale sort sprintf str_pad str_repeat str_replace strcmp strftime stripos strlen strpos strrev strstr strtolower strtotime strtoupper strval substr substr_count time trim uasort uksort uniqid unlink unset urldecode urlencode usort utf8_decode utf8_encode var_dump var_export'.split(' ');
    const SNIPPETS_PHP = [
        ['if', 'if (${1:condicao}) {\n\t$0\n}'], ['ifelse', 'if (${1:condicao}) {\n\t$2\n} else {\n\t$0\n}'], ['foreach', 'foreach ($${1:lista} as $${2:chave} => $${3:item}) {\n\t$0\n}'],
        ['for', 'for ($${1:i} = 0; $${1:i} < ${2:total}; $${1:i}++) {\n\t$0\n}'], ['while', 'while (${1:condicao}) {\n\t$0\n}'], ['switch', 'switch ($${1:valor}) {\n\tcase ${2:x}:\n\t\t$0\n\t\tbreak;\n\tdefault:\n\t\tbreak;\n}'],
        ['function', 'function ${1:nome}(${2:parametros}) {\n\t$0\n}'], ['class', 'class ${1:Nome} {\n\tpublic function __construct(${2}) {\n\t\t$0\n\t}\n}'], ['try', 'try {\n\t$1\n} catch (Exception $e) {\n\t$0\n}'],
        ['mq', '$${1:consulta} = mysql_query("${2:select * from tabela}", $conexao);'], ['<?php', '<?php\n$0\n?>'], ['<?=', '<?= $0 ?>'],
    ];
    const PALAVRAS_SQL = 'SELECT FROM WHERE AND OR NOT IN IS NULL LIKE BETWEEN GROUP BY ORDER BY HAVING LIMIT OFFSET JOIN INNER JOIN LEFT JOIN RIGHT JOIN ON AS DISTINCT COUNT SUM AVG MIN MAX CASE WHEN THEN ELSE END INSERT INTO VALUES UPDATE SET DELETE CREATE TABLE ALTER TABLE ADD COLUMN DROP INDEX PRIMARY KEY UNIQUE DEFAULT IFNULL COALESCE CONCAT DATE_FORMAT NOW CURDATE UNION ALL EXISTS ASC DESC TRUNCATE SHOW DESCRIBE EXPLAIN'.split(' ');
    const doModelo = (modelo, posicao) => { const p = modelo.getWordUntilPosition(posicao); return new monaco.Range(posicao.lineNumber, p.startColumn, posicao.lineNumber, p.endColumn); };
    // Variáveis e nomes que já aparecem no próprio arquivo ($conexao, minhaFuncao...)
    const doArquivo = (modelo, regex) => [...new Set(modelo.getValue().match(regex) || [])].slice(0, 400);
    monaco.languages.registerCompletionItemProvider('php', {
        triggerCharacters: ['$', '>', ':'],
        provideCompletionItems(modelo, posicao) {
            const range = doModelo(modelo, posicao), K = monaco.languages.CompletionItemKind;
            return { suggestions: [
                ...doArquivo(modelo, /\$[A-Za-z_]\w*/g).map(v => ({ label: v, kind: K.Variable, insertText: v.replace(/^\$/, range.startColumn > 1 && modelo.getValueInRange({ startLineNumber: range.startLineNumber, startColumn: range.startColumn - 1, endLineNumber: range.startLineNumber, endColumn: range.startColumn }) === '$' ? '' : '$'), range })),
                ...FUNCOES_PHP.map(f => ({ label: f, kind: K.Function, insertText: f + '($0)', insertTextRules: monaco.languages.CompletionItemInsertTextRule.InsertAsSnippet, range })),
                ...doArquivo(modelo, /function\s+(\w+)/g).map(f => f.replace(/^function\s+/, '')).map(f => ({ label: f, kind: K.Function, insertText: f + '($0)', insertTextRules: monaco.languages.CompletionItemInsertTextRule.InsertAsSnippet, range })),
                ...SNIPPETS_PHP.map(([nome, texto]) => ({ label: nome, kind: K.Snippet, insertText: texto, insertTextRules: monaco.languages.CompletionItemInsertTextRule.InsertAsSnippet, detail: 'trecho', range })),
            ] };
        },
    });
    monaco.languages.registerCompletionItemProvider('sql', {
        provideCompletionItems(modelo, posicao) {
            const range = doModelo(modelo, posicao), K = monaco.languages.CompletionItemKind;
            return { suggestions: [
                ...PALAVRAS_SQL.map(p => ({ label: p, kind: K.Keyword, insertText: p, range })),
                ...doArquivo(modelo, /\b[a-z_][a-z0-9_]{2,}\b/gi).map(p => ({ label: p, kind: K.Text, insertText: p, range })),
            ] };
        },
    });

    // ---------- Salvar: aparar espaços, linha final, formatar, salvar automático ----------
    window.antesDeSalvar = async (aba) => {
        const m = aba.modelo, edicoes = [];
        if (valor('formatarAoSalvar') && aba === atual) {
            const lang = m.getLanguageId();
            try {
                if (COM_FORMATADOR_DO_SERVIDOR.includes(lang)) { const t = await formataNoServidor(m, m.getValue()); if (t !== m.getValue()) m.pushEditOperations([], [{ range: m.getFullModelRange(), text: t }], () => null); }
                else await editor.getAction('editor.action.formatDocument')?.run();
            } catch (e) { /* salva mesmo assim */ }
        }
        if (valor('aparar')) {
            for (let l = 1; l <= m.getLineCount(); l++) { const c = m.getLineContent(l), fim = c.replace(/[ \t]+$/, ''); if (fim.length !== c.length) edicoes.push({ range: new monaco.Range(l, fim.length + 1, l, c.length + 1), text: '' }); }
        }
        if (valor('novaLinhaFinal')) { const l = m.getLineCount(); if (m.getLineContent(l) !== '') edicoes.push({ range: new monaco.Range(l, m.getLineMaxColumn(l), l, m.getLineMaxColumn(l)), text: m.getEOL() }); }
        if (edicoes.length) m.pushEditOperations([], edicoes, () => null);
    };
    let esperaAuto;
    editor.onDidChangeModelContent(() => {
        if (!valor('autoSalvar') || !atual || atual.travada || atual.animando) return;
        const alvo = atual; clearTimeout(esperaAuto);
        esperaAuto = setTimeout(() => { if (sujo(alvo) && !alvo.travada && !alvo.animando) salvaAba(alvo); }, 1200);
    });

    // ---------- Buscar em arquivos (Ctrl+Shift+F) ----------
    async function buscarEmArquivos() {
        const sel = atual && editor.getSelection() && !editor.getSelection().isEmpty() ? atual.modelo.getValueInRange(editor.getSelection()) : '';
        const painel = document.createElement('div');
        painel.className = 'pk pk-busca';
        painel.innerHTML = `<input class="pk-campo" placeholder="Buscar nos arquivos da pasta (Enter)" autocomplete="off" value="${esc(sel.split('\n')[0])}"><div class="pk-opcoes"><label><input type="checkbox" id="pkCaso"> Maiúsc./minúsc.</label><label><input type="checkbox" id="pkRegex"> Expressão regular</label><span id="pkConta"></span></div><div class="pk-lista"></div>`;
        document.body.appendChild(painel);
        const campo = painel.querySelector('.pk-campo'), lista = painel.querySelector('.pk-lista'), conta = painel.querySelector('#pkConta');
        const fecha = () => { painel.remove(); editor.focus(); };
        const roda = async () => {
            if (!campo.value) return;
            conta.textContent = 'Buscando…';
            try {
                const r = await pede('/api/editor/buscar?' + q({ cwd: CWD, q: campo.value, caso: painel.querySelector('#pkCaso').checked ? 1 : 0, regex: painel.querySelector('#pkRegex').checked ? 1 : 0 }));
                conta.textContent = `${r.total} resultado(s) em ${r.arquivos} arquivo(s)${r.cortado ? ' (lista cortada)' : ''}`;
                lista.innerHTML = r.itens.map(i => `<button class="pk-item" data-arq="${esc(i.arquivo)}" data-lin="${i.linha}"><span>${esc(i.texto)}</span><small>${esc(i.arquivo)}:${i.linha}</small></button>`).join('') || '<div class="pk-vazio">Nada encontrado</div>';
            } catch (e) { conta.textContent = e.message; lista.innerHTML = ''; }
        };
        campo.addEventListener('keydown', (e) => { if (e.key === 'Escape') fecha(); else if (e.key === 'Enter') { e.preventDefault(); roda(); } });
        lista.addEventListener('click', (e) => { const b = e.target.closest('[data-arq]'); if (!b) return; fecha(); const f = window.abreArquivoEditor; if (EMBUTIDO && window.parent.abreNoEditorVivo) window.parent.abreNoEditorVivo(b.dataset.arq, Number(b.dataset.lin)); else f(b.dataset.arq, Number(b.dataset.lin)); });
        campo.focus(); campo.select(); if (campo.value) roda();
    }

    // ---------- Ações: paleta (F1), menu de contexto e atalhos ----------
    const M = monaco.KeyMod, C = monaco.KeyCode;
    const acao = (id, rotulo, run, teclas, menu) => editor.addAction({ id: 'rc-' + id, label: rotulo, keybindings: teclas, contextMenuGroupId: menu, contextMenuOrder: 9, run });
    const alterna = (chave, rotulo, texto) => acao('alterna-' + chave, rotulo, () => { cfg[chave] = !valor(chave); guarda(); aplicaConfig(); recado(`${texto}: ${valor(chave) ? 'ligado' : 'desligado'}`); }, undefined);
    acao('reabrir-codificacao', 'Arquivo: Reabrir com codificação…', reabrirComCodificacao);
    acao('salvar-codificacao', 'Arquivo: Salvar com codificação…', salvarComCodificacao);
    acao('fim-de-linha', 'Arquivo: Alterar fim de linha (CRLF/LF)…', fimDeLinha);
    acao('linguagem', 'Arquivo: Alterar linguagem…', mudarLinguagem);
    acao('indentacao', 'Arquivo: Indentação (espaços/tabs, tamanho, converter)…', indentacao);
    acao('formatar', 'Formatar documento', () => editor.getAction('editor.action.formatDocument').run(), [M.Shift | M.Alt | C.KeyF], '1_modification');
    acao('buscar-arquivos', 'Buscar em arquivos…', buscarEmArquivos, [M.CtrlCmd | M.Shift | C.KeyF], 'navigation');
    acao('salvar-todos', 'Arquivo: Salvar todos', async () => { for (const a of abas.filter(sujo)) await salvaAba(a); }, [M.CtrlCmd | M.Alt | C.KeyS]);
    acao('fonte-mais', 'Visual: Aumentar fonte', () => zoom(1), [M.CtrlCmd | C.Equal]);
    acao('fonte-menos', 'Visual: Diminuir fonte', () => zoom(-1), [M.CtrlCmd | C.Minus]);
    acao('fonte-padrao', 'Visual: Fonte no tamanho padrão', () => { cfg.fonte = null; guarda(); editor.updateOptions({ fontSize: EMBUTIDO ? 14 : 13 }); }, [M.CtrlCmd | C.Digit0]);
    acao('aba-proxima', 'Arquivo: Próxima aba', () => trocaAba(1), [M.CtrlCmd | C.PageDown]);
    acao('aba-anterior', 'Arquivo: Aba anterior', () => trocaAba(-1), [M.CtrlCmd | C.PageUp]);
    alterna('quebra', 'Visual: Alternar quebra de linha', 'Quebra de linha');
    alterna('minimapa', 'Visual: Alternar minimapa', 'Minimapa');
    alterna('invisiveis', 'Visual: Alternar espaços e tabs visíveis', 'Espaços visíveis');
    alterna('sticky', 'Visual: Alternar cabeçalho fixo (sticky scroll)', 'Cabeçalho fixo');
    alterna('formatarAoSalvar', 'Salvar: Formatar ao salvar', 'Formatar ao salvar');
    alterna('aparar', 'Salvar: Remover espaços no fim das linhas ao salvar', 'Remover espaços no fim ao salvar');
    alterna('novaLinhaFinal', 'Salvar: Garantir uma linha em branco no fim ao salvar', 'Linha final ao salvar');
    alterna('autoSalvar', 'Salvar: Salvar automaticamente', 'Salvar automaticamente');
    editor.addCommand(M.Alt | C.KeyZ, () => { cfg.quebra = !valor('quebra'); guarda(); aplicaConfig(); });
    function zoom(passo) { const t = Math.min(32, Math.max(8, editor.getOption(monaco.editor.EditorOption.fontSize) + passo)); cfg.fonte = t; guarda(); editor.updateOptions({ fontSize: t }); }
    function trocaAba(passo) { if (abas.length < 2 || !atual) return; if (EMBUTIDO) return recado('As abas estão na barra de cima'); ativa(abas[(abas.indexOf(atual) + passo + abas.length) % abas.length]); }

    // ---------- Barra de status: indentação, linguagem, fim de linha, codificação (clicáveis) ----------
    const LUGAR = { espacos: 'Espaços', tabs: 'Tabs' };
    window.infoExtraEditor = () => {
        if (!atual) return {};
        const o = atual.modelo.getOptions();
        return { indent: `${o.insertSpaces ? LUGAR.espacos : LUGAR.tabs}: ${o.tabSize}`, linguagem: atual.modelo.getLanguageId(), bomUtf8: !!atual.bom };
    };
    function atualizaBarra() {
        const i = window.infoExtraEditor();
        if (EMBUTIDO) return;
        const set = (id, texto, acaoId) => { let b = document.getElementById(id); if (!b) { b = document.createElement('button'); b.id = id; b.className = 'st-btn'; b.addEventListener('click', () => editor.getAction('rc-' + acaoId).run()); $('stEol').before(b); } b.textContent = texto; };
        set('stIndent', i.indent || '', 'indentacao'); set('stLing', i.linguagem || '', 'linguagem');
        const eol = $('stEol'); if (!eol.dataset.pronto) { eol.dataset.pronto = '1'; eol.classList.add('st-btn'); eol.addEventListener('click', fimDeLinha); }
        const sel = $('stCodificacao'); if (atual) sel.title = 'Trocar a codificação salva o arquivo agora. Para reler o arquivo com outra, use F1 → Reabrir com codificação';
    }
    // Clique numa codificação da barra: salvar com codificação (escolha na lista)
    $('stCodificacao').addEventListener('mousedown', (e) => { e.preventDefault(); salvarComCodificacao(); });
    editor.onDidChangeModel(atualizaBarra); editor.onDidChangeModelLanguage(atualizaBarra); editor.onDidChangeModelOptions(() => { atualizaBarra(); avisaPagina(); });
    atualizaBarra();

    // A página principal (barra de status do ao vivo) pede por nome
    window.editorRecursos = {
        executa(id) { const a = editor.getAction('rc-' + id); if (a) a.run(); },
        paleta() { editor.focus(); editor.trigger('painel', 'editor.action.quickCommand', null); },
    };
})();
