// window.painelDesktop no Red Code em Rust: o mesmo objeto do preload do Electron, falando com a casca pelo
// servidor local (/api/desktop, mesma proteção das outras rotas). Os eventos chegam por window.__rcEvento.
(() => {
    const ORIGENS = ['http://127.0.0.1:__PORTA__', 'http://localhost:__PORTA__'];
    // Quadro do YouTube incorporado (vídeo no canto): responde ao Red Code com o tempo exato e a velocidade do <video>
    if (/^https:\/\/www\.youtube(-nocookie)?\.com\/embed\//.test(location.href)) {
        window.addEventListener('message', (ev) => {
            if (!ORIGENS.includes(ev.origin) || !ev.data || ev.data.__rcYt === undefined) return;
            const v = document.querySelector('video');
            let r = null;
            if (v) {
                const ritmo = Number(ev.data.__rcYt);
                if (ritmo >= 0.5 && ritmo <= 2 && Math.abs(v.playbackRate - ritmo) > 0.002) v.playbackRate = ritmo;
                r = { t: v.currentTime, r: v.playbackRate, p: v.paused, pronto: v.readyState, anuncio: !!document.querySelector('.ad-showing') };
            }
            ev.source.postMessage({ __rcYtResposta: ev.data.id, valor: r }, ev.origin);
        });
        return;
    }
    if (!ORIGENS.includes(location.origin) || window.top !== window) return;
    const JANELA = '__JANELA__';
    const pede = (acao, dados) => fetch('/api/desktop', {
        method: 'POST', headers: { 'Content-Type': 'application/json', 'X-Painel': '1', 'X-Janela': JANELA },
        body: JSON.stringify({ acao, ...(dados || {}) }),
    }).then(r => r.json()).then(r => r.valor).catch(() => null);
    // A casca pergunta antes de fechar a janela: roda os beforeunload da página (o editor marca alteração não salva)
    window.__rcPodeFechar = () => {
        const ev = new Event('beforeunload', { cancelable: true });
        window.dispatchEvent(ev);
        pede('pode-fechar', { sujo: ev.defaultPrevented });
    };
    const ouvintes = {};
    const ouve = (nome, fn) => { (ouvintes[nome] = ouvintes[nome] || []).push(fn); };
    window.__rcEvento = (nome, valor) => { for (const fn of ouvintes[nome] || []) { try { fn(valor); } catch (e) { /* ouvinte da página */ } } };
    // yt(): pergunta ao quadro do YouTube da própria página (o pedido e a resposta são por postMessage)
    let seqYt = 0;
    const yt = (ritmo) => new Promise((ok) => {
        const quadro = [...document.querySelectorAll('iframe')].find(f => /^https:\/\/www\.youtube(-nocookie)?\.com\/embed\//.test(f.src));
        if (!quadro || !quadro.contentWindow) return ok(null);
        const id = ++seqYt;
        const fim = (v) => { window.removeEventListener('message', ouvir); clearTimeout(prazo); ok(v); };
        const ouvir = (ev) => { if (ev.data && ev.data.__rcYtResposta === id) fim(ev.data.valor); };
        const prazo = setTimeout(() => fim(null), 1500);
        window.addEventListener('message', ouvir);
        quadro.contentWindow.postMessage({ __rcYt: ritmo == null ? null : Number(ritmo), id }, '*');
    });
    window.painelDesktop = {
        desktop: true,
        mostrar: () => { pede('mostrar'); },
        aoVisivel: (fn) => ouve('visivel', (v) => fn(!!v)),
        escolherPasta: () => pede('escolher-pasta'),
        inicioWindows: () => pede('inicio-windows'),
        defineInicioWindows: (ligar) => pede('define-inicio-windows', { ligar: !!ligar }),
        abrirLogs: () => pede('abrir-logs'),
        atalhoJanela: (novo) => pede('atalho-janela', novo === undefined ? {} : { novo: String(novo) }),
        atualizacao: {
            estado: () => pede('atualizacao-estado'),
            acao: (acao) => pede('atualizacao-acao', { a: String(acao) }),
            aoMudar: (fn) => ouve('atualizacao', fn),
        },
        clipe: {
            proporcao: (r) => pede('clipe-proporcao', { r: Number(r) || 0 }),
            soltaEm: (b) => pede('clipe-solta-em', { b }),
            yt,
            aoPairar: (fn) => ouve('pairando', (v) => fn(!!v)),
        },
    };
    // F5 / Ctrl+R recarregam (como no navegador)
    window.addEventListener('keydown', (e) => {
        if (e.key === 'F5' || (e.ctrlKey && !e.shiftKey && e.key.toLowerCase() === 'r')) { e.preventDefault(); location.reload(); }
    }, true);
    // O app sabe que a página carregou (a migração das preferências e a limpeza do Electron esperam isto)
    window.addEventListener('load', () => { pede('carregou'); });
})();
