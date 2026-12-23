// Gera o Red Code portátil: dist/Red Code/Red Code.exe (+ um .zip dele), compilado do Rust (pasta rust/).
// Uso: npm install (uma vez, para o Monaco, xterm e afins que vão embutidos no exe) e depois npm run empacotar.
// Precisa do Rust (rustup, toolchain stable MSVC).
//
// Um exe só: a casca (Tauri + WebView2 do Windows), o servidor e a página embutidos. O claude.exe não vai no zip:
// o app reaproveita o da instalação anterior ou baixa do npm na 1ª abertura (uma cópia em %LOCALAPPDATA%\Red Code).
// O zip mantém a estrutura "Red Code\Red Code.exe": é o que o atualizador da 2.0.x espera para trocar o programa.
const fs = require('fs');
const path = require('path');
const { execFileSync } = require('child_process');

const RAIZ = __dirname;
const DIST = path.join(RAIZ, 'dist');
const DESTINO = path.join(DIST, 'Red Code');
const pacote = require('./package.json');

function passo(texto) { console.log(`[${new Date().toLocaleTimeString('pt-BR')}] ${texto}`); }

function principal() {
    // A versão do exe vem do Cargo; a do GitHub, do package.json: as duas têm de bater
    const cargo = fs.readFileSync(path.join(RAIZ, 'rust', 'Cargo.toml'), 'utf8').match(/^version\s*=\s*"([^"]+)"/m);
    if (!cargo || cargo[1] !== pacote.version) throw new Error(`Versão diferente: package.json ${pacote.version}, rust/Cargo.toml ${cargo ? cargo[1] : '?'}.`);
    const tauri = JSON.parse(fs.readFileSync(path.join(RAIZ, 'rust', 'app', 'tauri.conf.json'), 'utf8'));
    if (tauri.version !== pacote.version) throw new Error(`Versão diferente: package.json ${pacote.version}, rust/app/tauri.conf.json ${tauri.version}.`);
    for (const m of ['monaco-editor/min/vs/loader.js', '@xterm/xterm/lib/xterm.js']) {
        if (!fs.existsSync(path.join(RAIZ, 'node_modules', m))) throw new Error(`Falta node_modules/${m} (vai embutido no exe): rode "npm install" antes.`);
    }

    passo('Compilando o Red Code (cargo build --release; a 1ª vez demora)');
    execFileSync('cargo', ['build', '--release', '-p', 'red-code'], { cwd: path.join(RAIZ, 'rust'), stdio: 'inherit' });
    const exe = path.join(RAIZ, 'rust', 'target', 'release', 'red-code.exe');

    passo('Montando dist/Red Code');
    try { fs.rmSync(DESTINO, { recursive: true, force: true }); }
    catch (e) { throw new Error('Não consegui apagar dist/Red Code: feche o Red Code que está rodando de lá e tente de novo.\n' + e.message); }
    fs.mkdirSync(DESTINO, { recursive: true });
    fs.copyFileSync(exe, path.join(DESTINO, 'Red Code.exe'));

    passo('Compactando dist/RedCode-portatil-win64.zip');
    const zip = path.join(DIST, 'RedCode-portatil-win64.zip');
    fs.rmSync(zip, { force: true });
    // tar do Windows (10+) grava .zip com -a
    execFileSync(path.join(process.env.SystemRoot || 'C:\\Windows', 'System32', 'tar.exe'), ['-a', '-c', '-f', zip, '-C', DIST, 'Red Code'], { stdio: 'inherit' });
    const mb = (n) => (n / 1024 / 1024).toFixed(1) + ' MB';
    passo(`Pronto: ${DESTINO}\\Red Code.exe (${mb(fs.statSync(exe).size)})  |  zip: ${mb(fs.statSync(zip).size)}`);
}

try { principal(); } catch (e) { console.error('\nERRO: ' + e.message); process.exit(1); }
