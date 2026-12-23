<meta charset="utf-8"><link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=IBM+Plex+Mono:wght@400;500&family=IBM+Plex+Sans:wght@400;500;600&display=swap"><script>(() => {
    const pai = window.parent;
    let estado, pego = false;
    window.acquireVsCodeApi = () => {
        if (pego) throw new Error('acquireVsCodeApi só pode ser chamado uma vez');
        pego = true;
        return Object.freeze({
            postMessage: (m) => pai.postMessage({ __redcodeExt: 'mensagem', m }, '*'),
            getState: () => estado,
            setState: (s) => { estado = s; return s; },
        });
    };
    window.addEventListener('message', (ev) => {
        if (ev.source !== pai || !ev.data || !ev.data.__redcodeTema) return;
        ev.stopImmediatePropagation();
        const t = ev.data.__redcodeTema;
        for (const [k, v] of Object.entries(t.vars || {})) if (/^--vscode-[a-zA-Z0-9-]+$/.test(k) && typeof v === 'string' && !/[<>{};]/.test(v)) document.documentElement.style.setProperty(k, v);
        // Esquema no <html>: com ele diferente do body, o navegador pinta um fundo opaco branco por trás do painel
        document.documentElement.style.colorScheme = t.claro ? 'light' : 'dark';
        const corpo = () => { document.body.classList.remove('vscode-dark', 'vscode-light'); document.body.classList.add(t.claro ? 'vscode-light' : 'vscode-dark'); };
        if (document.body) corpo(); else document.addEventListener('DOMContentLoaded', corpo);
    }, true);
    pai.postMessage({ __redcodeExt: 'pronta' }, '*');
})();</script><style>
html { background: var(--vscode-sideBar-background, transparent); }
html { accent-color: var(--vscode-button-background); }
:focus-visible { outline: 1px solid var(--vscode-focusBorder); outline-offset: 1px; }
body { margin: 0; padding: 0 14px 14px; color: var(--vscode-foreground); font-family: var(--vscode-font-family); font-size: var(--vscode-font-size); line-height: 1.4; }
a { color: var(--vscode-textLink-foreground); }
code { font-family: var(--vscode-editor-font-family); }
input, select, textarea { background: var(--vscode-input-background); color: var(--vscode-input-foreground); border: 1px solid var(--vscode-input-border); border-radius: 4px; font: inherit; }
button { font: inherit; }
::-webkit-scrollbar { width: 9px; height: 9px; } ::-webkit-scrollbar-thumb { background: var(--vscode-scrollbarSlider-background); border-radius: 6px; }
</style>