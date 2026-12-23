// Espião do protocolo SDK <-> claude.exe: roda uma conversa curta pelo SDK atual e grava cada linha que vai e vem
// (mais os argumentos da linha de comando). A versão Rust fala esse mesmo protocolo; o arquivo gravado é a referência.
// Uso: node ferramentas/espiao-claude.js <pasta de saída>   (gasta poucos tokens: modelo Haiku, 2 mensagens curtas)
const fs = require('fs');
const os = require('os');
const path = require('path');
const { spawn } = require('child_process');
const { pathToFileURL } = require('url');

const SAIDA = path.resolve(process.argv[2] || path.join(os.tmpdir(), 'espiao-claude'));
fs.mkdirSync(SAIDA, { recursive: true });
const LOG = path.join(SAIDA, 'protocolo.jsonl');
fs.writeFileSync(LOG, '');
const grava = (dir, dado) => fs.appendFileSync(LOG, JSON.stringify({ t: Date.now(), dir, dado }) + '\n');
const PASTA = fs.mkdtempSync(path.join(os.tmpdir(), 'rc-espiao-'));
fs.writeFileSync(path.join(PASTA, 'a.txt'), 'um\n');

function criaFila() {
    const itens = []; let espera = null; let fechada = false;
    return {
        push(m) { if (espera) { const r = espera; espera = null; r({ value: m, done: false }); } else itens.push(m); },
        close() { fechada = true; if (espera) { const r = espera; espera = null; r({ value: undefined, done: true }); } },
        [Symbol.asyncIterator]() { return { next: () => itens.length ? Promise.resolve({ value: itens.shift(), done: false }) : fechada ? Promise.resolve({ value: undefined, done: true }) : new Promise(r => { espera = r; }) }; },
    };
}
const msg = (texto) => ({ type: 'user', parent_tool_use_id: null, message: { role: 'user', content: texto } });

// Sobe o claude.exe de verdade, mas com stdin/stdout passando por aqui
function espia(o) {
    grava('spawn', { command: o.command, args: o.args, cwd: o.cwd, envChaves: Object.keys(o.env || {}).filter(k => /CLAUDE|ANTHROPIC|NODE|MCP/.test(k)) });
    const filho = spawn(o.command, o.args, { cwd: o.cwd, env: o.env, stdio: ['pipe', 'pipe', 'pipe'], windowsHide: true, signal: o.signal });
    let sobra = '';
    filho.stdout.on('data', (d) => {
        sobra += d; let i;
        while ((i = sobra.indexOf('\n')) >= 0) { const l = sobra.slice(0, i); sobra = sobra.slice(i + 1); if (l.trim()) grava('sai', safeJson(l)); }
    });
    filho.stderr.on('data', (d) => grava('stderr', String(d).slice(0, 2000)));
    const escreve = filho.stdin.write.bind(filho.stdin);
    filho.stdin.write = (pedaco, ...resto) => { String(pedaco).split('\n').filter(s => s.trim()).forEach(l => grava('entra', safeJson(l))); return escreve(pedaco, ...resto); };
    filho.on('exit', (c, s) => grava('exit', { c, s }));
    return filho;
}
function safeJson(l) { try { return JSON.parse(l); } catch (e) { return { bruto: l }; } }

(async () => {
    const sdk = await import(pathToFileURL(path.join(__dirname, '..', 'node_modules', '@anthropic-ai', 'claude-agent-sdk', 'sdk.mjs')).href);
    const { z } = require('zod');
    const mcp = sdk.createSdkMcpServer({ name: 'painel', version: '1.0.0', tools: [
        sdk.tool('eco', 'Devolve o texto recebido.', { texto: z.string() }, async ({ texto }) => ({ content: [{ type: 'text', text: 'eco: ' + texto }] })),
    ] });
    const fila = criaFila();
    // ESPIAO_PROMPT troca o roteiro (ex.: pedir um Write para gravar o pedido de permissão)
    fila.push(msg(process.env.ESPIAO_PROMPT || 'Use a ferramenta Bash para rodar exatamente: echo oi . Depois chame a ferramenta mcp__painel__eco com texto "x". Depois responda só "pronto".'));
    const q = sdk.query({ prompt: fila, options: {
        cwd: PASTA, model: 'claude-haiku-5-5', permissionMode: 'default', settingSources: ['user', 'project', 'local'],
        systemPrompt: { type: 'preset', preset: 'claude_code', append: 'Teste do espião.' }, enableFileCheckpointing: true,
        mcpServers: { painel: mcp }, allowedTools: ['mcp__painel__eco'],
        canUseTool: async (ferramenta, entrada, opcoes) => { grava('canUseTool', { ferramenta, entrada, sugestoes: opcoes.suggestions, titulo: opcoes.title, descricao: opcoes.description }); return { behavior: 'allow', updatedInput: entrada }; },
        env: { ...process.env, CLAUDE_NOTIFIER_DISABLE: '1' },
        spawnClaudeCodeProcess: espia,
    } });
    let turnos = 0, primeiraUuid = null;
    for await (const m of q) {
        if (m.type === 'user' && m.uuid && !primeiraUuid) primeiraUuid = m.uuid;
        if (m.type !== 'result') continue;
        turnos++;
        if (turnos === 1) {
            const r = {};
            const tenta = async (nome, fn) => { try { r[nome] = await fn(); } catch (e) { r[nome] = 'ERRO ' + e.message; } grava('chamada', { nome, r: r[nome] }); };
            await tenta('supportedModels', () => q.supportedModels());
            await tenta('supportedCommands', () => q.supportedCommands().then(l => l.length));
            await tenta('usage', () => q.usage_EXPERIMENTAL_MAY_CHANGE_DO_NOT_RELY_ON_THIS_API_YET({ skipBehaviors: true }));
            await tenta('mcpServerStatus', () => q.mcpServerStatus());
            await tenta('setModel', () => q.setModel('claude-haiku-5-5'));
            await tenta('applyFlagSettings', () => q.applyFlagSettings({ effortLevel: 'low' }));
            await tenta('setPermissionMode', () => q.setPermissionMode('acceptEdits'));
            await tenta('toggleMcpServer', () => q.toggleMcpServer('painel', true));
            await tenta('rewindFiles', () => q.rewindFiles(primeiraUuid, { dryRun: true }));
            // Segundo turno, interrompido logo no começo
            fila.push(msg('Conte de 1 a 200, um número por linha.'));
            setTimeout(() => { q.interrupt().then(() => grava('chamada', { nome: 'interrupt' }), (e) => grava('chamada', { nome: 'interrupt', erro: e.message })); }, 2500);
        } else {
            fila.close();
        }
    }
    grava('fim', { turnos, pasta: PASTA });
    console.log('gravado em ' + LOG);
})().catch(e => { grava('erroFatal', e.stack); console.error(e); process.exit(1); });
