// Paridade server.js × Red Code em Rust: sobe os dois (cópias separadas do dados.json, mesmos transcripts, só leitura),
// faz os mesmos pedidos e compara as respostas. Uso: node testes/paridade.js [saida.json]
// Variáveis: RC_EXE (exe do Rust), RC_ROTAS (lista separada por vírgula para rodar só algumas)
const { spawn, execFileSync } = require('child_process');
const fs = require('fs');
const os = require('os');
const path = require('path');
const http = require('http');

const RAIZ = path.join(__dirname, '..');
const EXE = process.env.RC_EXE || path.join(RAIZ, 'rust', 'target', 'debug', 'red-code.exe');
const PJS = 4398, PRS = 4399;
const BASE = fs.mkdtempSync(path.join(os.tmpdir(), 'rc-paridade-'));
const DADOS_REAIS = path.join(process.env.APPDATA, 'Red Code', 'dados.json');
for (const lado of ['js', 'rs']) {
    fs.mkdirSync(path.join(BASE, lado), { recursive: true });
    if (fs.existsSync(DADOS_REAIS)) fs.copyFileSync(DADOS_REAIS, path.join(BASE, lado, 'dados.json'));
}
const ANDAMENTO = path.join(BASE, 'ANDAMENTO-paridade.txt');
const anota = (t) => { fs.appendFileSync(ANDAMENTO, `[${new Date().toLocaleTimeString('pt-BR')}] ${t}\n`); };
anota('pasta ' + BASE);

const envBase = { ...process.env, PAINEL_LANCADOR: '1', PAINEL_RAIZ_PROJETOS: 'C:\\ProjetosGit' };
const js = spawn(process.execPath, [path.join(RAIZ, 'server.js')], { cwd: RAIZ, env: { ...envBase, PAINEL_PORTA: String(PJS), PAINEL_DADOS: path.join(BASE, 'js') }, stdio: ['ignore', fs.openSync(path.join(BASE, 'js.log'), 'w'), fs.openSync(path.join(BASE, 'js.err'), 'w')], windowsHide: true });
const rs = spawn(EXE, ['--servidor'], { cwd: RAIZ, env: { ...envBase, PAINEL_PORTA: String(PRS), PAINEL_DADOS: path.join(BASE, 'rs'), PAINEL_FONTE: RAIZ }, stdio: ['ignore', fs.openSync(path.join(BASE, 'rs.log'), 'w'), fs.openSync(path.join(BASE, 'rs.err'), 'w')], windowsHide: true });

function pede(porta, metodo, caminho, corpo, cabecalhos = {}) {
    return new Promise((ok) => {
        const dados = corpo == null ? null : Buffer.from(typeof corpo === 'string' ? corpo : JSON.stringify(corpo));
        const req = http.request({ host: '127.0.0.1', port: porta, path: caminho, method: metodo, timeout: 240000,
            headers: { Host: `127.0.0.1:${porta}`, 'X-Painel': '1', ...(dados ? { 'Content-Type': 'application/json', 'Content-Length': dados.length } : {}), ...cabecalhos } }, (r) => {
            const partes = []; r.on('data', d => partes.push(d)); r.on('end', () => ok({ status: r.statusCode, tipo: r.headers['content-type'] || '', corpo: Buffer.concat(partes) }));
        });
        req.on('error', (e) => ok({ status: 0, erro: e.message, corpo: Buffer.alloc(0) }));
        req.on('timeout', () => { req.destroy(); ok({ status: 0, erro: 'timeout', corpo: Buffer.alloc(0) }); });
        if (dados) req.write(dados);
        req.end();
    });
}
const espera = (ms) => new Promise(r => setTimeout(r, ms));
async function pronto(porta) { for (let i = 0; i < 60; i++) { const r = await pede(porta, 'GET', '/api/versao'); if (r.status === 200) return true; await espera(500); } return false; }

// Campos que mudam por natureza entre duas leituras (hora, contadores de sequência, caminhos de dados)
const VOLATEIS = new Set(['abrir', 'agora', 'lidoEm', 'seq', 'hash', 'iniciado', 'alterado', 'pastaDados', 'recebidoEm', 'em', 'mtime', 'ativoHa', 'versao', 'vigiados', 'desatualizado', 'pid']);
function normaliza(v, chave) {
    if (Array.isArray(v)) return v.map(x => normaliza(x));
    if (v && typeof v === 'object') { const o = {}; for (const k of Object.keys(v).sort()) if (!VOLATEIS.has(k)) o[k] = normaliza(v[k], k); return o; }
    if (typeof v === 'number' && !Number.isInteger(v)) return Math.round(v * 1e6) / 1e6;
    return v;
}
function diferencas(a, b, caminho = '', saida = []) {
    if (saida.length > 25) return saida;
    if (typeof a !== typeof b || Array.isArray(a) !== Array.isArray(b) || (a === null) !== (b === null)) { saida.push(`${caminho || '/'}: js=${JSON.stringify(a)?.slice(0, 160)} rs=${JSON.stringify(b)?.slice(0, 160)}`); return saida; }
    if (Array.isArray(a)) { if (a.length !== b.length) saida.push(`${caminho}: tamanho js=${a.length} rs=${b.length}`); for (let i = 0; i < Math.min(a.length, b.length); i++) diferencas(a[i], b[i], `${caminho}[${i}]`, saida); return saida; }
    if (a && typeof a === 'object') {
        for (const k of new Set([...Object.keys(a), ...Object.keys(b)])) {
            if (!(k in a)) saida.push(`${caminho}.${k}: só no rs = ${JSON.stringify(b[k])?.slice(0, 120)}`);
            else if (!(k in b)) saida.push(`${caminho}.${k}: só no js = ${JSON.stringify(a[k])?.slice(0, 120)}`);
            else diferencas(a[k], b[k], `${caminho}.${k}`, saida);
        }
        return saida;
    }
    if (a !== b) saida.push(`${caminho}: js=${JSON.stringify(a)?.slice(0, 160)} rs=${JSON.stringify(b)?.slice(0, 160)}`);
    return saida;
}

(async () => {
    const resultado = { pasta: BASE, rotas: [] };
    try {
        if (!(await pronto(PJS)) || !(await pronto(PRS))) throw new Error('um dos servidores não subiu (veja js.err / rs.err em ' + BASE + ')');
        anota('os dois servidores responderam');
        // Lista de conversas e projetos: base para montar os pedidos que dependem deles
        const sessoes = JSON.parse((await pede(PJS, 'GET', '/api/sessoes')).corpo);
        const projetos = JSON.parse((await pede(PJS, 'GET', '/api/projetos')).corpo);
        const cwd = (projetos.find(p => /royal$/i.test(p.cwd)) || projetos[0] || {}).cwd || '';
        const s1 = sessoes.find(s => !s.chat) || sessoes[0];
        const q = encodeURIComponent;
        const rotas = [
            ['GET', '/api/versao'], ['GET', '/api/sessoes'], ['GET', '/api/sessoes?antigas=1'], ['GET', '/api/projetos'], ['GET', '/api/dados'], ['GET', '/api/remotos'],
            ['GET', '/api/tasks'], ['GET', '/api/novidades'], ['GET', '/api/automacao'], ['GET', '/api/plugins'], ['GET', '/api/perfis'],
            ['GET', `/api/regras?cwd=${q(cwd)}`], ['GET', `/api/config-modelos?cwd=${q(cwd)}`], ['GET', `/api/arquivos?cwd=${q(cwd)}&q=server`], ['GET', `/api/hooks?cwd=${q(cwd)}`],
            ['GET', `/api/editor/arvore?cwd=${q(cwd)}&dir=.`], ['GET', `/api/editor/arquivo?cwd=${q(cwd)}&caminho=CLAUDE.md`], ['GET', `/api/editor/buscar?cwd=${q(cwd)}&q=pastaConhecida`],
            ['GET', `/api/git/estado?cwd=${q(cwd)}`], ['GET', `/api/git/log?cwd=${q(cwd)}&n=30`], ['GET', `/api/git/branches?cwd=${q(cwd)}`], ['GET', `/api/git/hooks?cwd=${q(cwd)}`], ['GET', `/api/git/a-subir?cwd=${q(cwd)}`],
            ['GET', `/api/worktrees?cwd=${q(cwd)}`], ['GET', `/api/worktree/repo?cwd=${q(cwd)}`], ['GET', '/api/busca?q=pastaConhecida'], ['GET', '/api/resumo-dia'], ['GET', '/api/modelos-pedido'],
            ['GET', '/api/chat/estado'], ['GET', '/api/visual-pets'], ['GET', '/api/players-externos'], ['GET', '/api/extensoes/estado'],
            ['GET', `/icone-arquivo?nome=a.php&tema=escuro`],
            ...(s1 ? [['GET', `/api/sessao/${q(s1.projeto)}/${q(s1.id)}`], ['GET', `/api/exportar/${q(s1.projeto)}/${q(s1.id)}`]] : []),
            // Recusas: as duas versões têm de recusar igual
            ['GET', '/api/dados', null, { 'X-Painel': '' }, 'sem X-Painel'], ['GET', '/api/git/estado?cwd=C%3A%5C', null, {}, 'pasta desconhecida'],
            ['POST', '/api/favorito', { chave: 'x' }, { Origin: 'http://malicioso.com' }, 'origem de fora'], ['GET', '/api/versao', null, { Host: 'evil.com:4317' }, 'host errado'],
            ['POST', '/api/renomear', { chave: '../x', nome: 'a' }, {}, 'chave inválida'],
        ];
        const so = (process.env.RC_ROTAS || '').split(',').filter(Boolean);
        for (const [metodo, caminho, corpo, cab = {}, nome] of rotas) {
            if (so.length && !so.some(x => caminho.includes(x))) continue;
            const [a, b] = await Promise.all([pede(PJS, metodo, caminho, corpo, cab), pede(PRS, metodo, caminho, corpo, cab)]);
            const item = { rota: `${metodo} ${caminho.slice(0, 90)}${nome ? ' (' + nome + ')' : ''}`, status: [a.status, b.status] };
            if (a.status !== b.status) item.diferencas = [`status js=${a.status} rs=${b.status}`];
            let ja, jb;
            try { ja = JSON.parse(a.corpo); jb = JSON.parse(b.corpo); } catch (e) { ja = null; }
            if (ja !== null && ja !== undefined) { const d = diferencas(normaliza(ja), normaliza(jb)); if (d.length) item.diferencas = [...(item.diferencas || []), ...d]; }
            else if (!a.corpo.equals(b.corpo)) item.diferencas = [...(item.diferencas || []), `corpo diferente (${a.corpo.length} × ${b.corpo.length} bytes)`];
            resultado.rotas.push(item);
            anota(`${item.diferencas ? 'DIFERENTE' : 'igual    '} ${item.rota}`);
        }
    } catch (e) { resultado.erro = e.message; anota('ERRO ' + e.message); }
    finally {
        for (const p of [js, rs]) { try { execFileSync('taskkill', ['/T', '/F', '/PID', String(p.pid)], { stdio: 'ignore' }); } catch (e) { /* já saiu */ } }
        const destino = process.argv[2] || path.join(BASE, 'paridade.json');
        fs.writeFileSync(destino, JSON.stringify(resultado, null, 2));
        const dif = resultado.rotas.filter(r => r.diferencas).length;
        anota(`FIM: ${resultado.rotas.length} rotas, ${dif} diferentes. Resultado em ${destino}`);
        console.log(`${resultado.rotas.length} rotas, ${dif} diferentes → ${destino}`);
    }
})();
