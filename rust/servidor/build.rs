// Junta os arquivos da página (HTML, JS, Monaco, xterm, scripts .ps1, extensão do navegador) num pacote comprimido
// que vai dentro do exe. Só no build de release; em debug a página é lida da pasta do repositório (PAINEL_FONTE).
use std::io::Write;
use std::path::{Path, PathBuf};

const RAIZ_ARQUIVOS: &[&str] = &[
    "index.html", "editor.html", "clipe.html", "formatador.html", "tasks.js", "clipe.js", "formatador.js", "editor.js", "editor-md.js",
    "editor-recursos.js", "favicon.svg", "novidades.json", "midia.ps1", "video-navegador.ps1", "instala-extensao.ps1", "extensoes-host.js", "extensoes-vscode.js",
];
const PASTAS: &[&str] = &["extensao", "vendor"];
const MODULOS: &[&str] = &[
    "@xterm/xterm/lib/xterm.js", "@xterm/xterm/css/xterm.css", "@xterm/addon-fit/lib/addon-fit.js", "@popperjs/core/dist/umd/popper.min.js",
    "tippy.js/dist/tippy-bundle.umd.min.js", "marked/lib/marked.umd.js", "dompurify/dist/purify.js",
];
// Pastas inteiras de node_modules (sem .map, que só serve para depurar)
const MODULOS_PASTAS: &[&str] = &["monaco-editor/min/vs"];

fn junta(dir: &Path, rel: &str, saida: &mut Vec<(String, PathBuf)>) {
    let Ok(l) = std::fs::read_dir(dir) else { return };
    let mut itens: Vec<_> = l.flatten().collect();
    itens.sort_by_key(|e| e.file_name());
    for e in itens {
        let nome = e.file_name().to_string_lossy().to_string();
        let r = format!("{}/{}", rel, nome);
        if e.file_type().map(|t| t.is_dir()).unwrap_or(false) { junta(&e.path(), &r, saida); }
        else if !nome.ends_with(".map") { saida.push((r, e.path())); }
    }
}

fn main() {
    let raiz = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("..").join("..");
    let destino = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("ativos.bin");
    println!("cargo:rerun-if-changed=build.rs");
    let release = std::env::var("PROFILE").map(|p| p == "release").unwrap_or(false);
    let mut arquivos: Vec<(String, PathBuf)> = vec![];
    if release {
        for a in RAIZ_ARQUIVOS { arquivos.push((a.to_string(), raiz.join(a))); println!("cargo:rerun-if-changed={}", raiz.join(a).display()); }
        for p in PASTAS { junta(&raiz.join(p), p, &mut arquivos); println!("cargo:rerun-if-changed={}", raiz.join(p).display()); }
        let nm = raiz.join("node_modules");
        for m in MODULOS { arquivos.push((format!("node_modules/{}", m), nm.join(m))); }
        for m in MODULOS_PASTAS { junta(&nm.join(m), &format!("node_modules/{}", m), &mut arquivos); }
    }
    // Formato: [u32 nome][nome][u32 tamanho][bytes]... tudo comprimido (deflate)
    let mut cru = vec![];
    for (nome, caminho) in &arquivos {
        let Ok(bytes) = std::fs::read(caminho) else { continue };
        cru.extend((nome.len() as u32).to_le_bytes()); cru.extend(nome.as_bytes());
        cru.extend((bytes.len() as u32).to_le_bytes()); cru.extend(bytes);
    }
    let mut z = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::best());
    z.write_all(&cru).unwrap();
    std::fs::write(&destino, z.finish().unwrap()).unwrap();
}
