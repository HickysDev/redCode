// Ajudas para traduzir o JS do servidor antigo sem mudar o comportamento: o estado das conversas continua
// sendo um objeto JSON livre (serde_json::Value), com as mesmas regras de "vazio" do JavaScript
use serde_json::{Map, Value as V};
use std::time::{SystemTime, UNIX_EPOCH};

pub type Obj = Map<String, V>;

// Verdadeiro do JS: null, false, 0, NaN e "" são falsos
pub fn tru(v: &V) -> bool {
    match v {
        V::Null => false,
        V::Bool(b) => *b,
        V::Number(n) => n.as_f64().map(|f| f != 0.0 && !f.is_nan()).unwrap_or(false),
        V::String(s) => !s.is_empty(),
        _ => true,
    }
}
pub fn tru_o(v: Option<&V>) -> bool { v.map(tru).unwrap_or(false) }

// String(x || '')
pub fn s(v: &V) -> String {
    match v {
        V::String(t) => t.clone(),
        V::Number(n) => num_str(n.as_f64().unwrap_or(0.0)),
        V::Bool(b) if *b => "true".into(),
        V::Null | V::Bool(_) => String::new(),
        outro => outro.to_string(),
    }
}
pub fn s_o(v: Option<&V>) -> String { v.map(s).unwrap_or_default() }
// Number(x || 0)
pub fn n(v: &V) -> f64 {
    match v {
        V::Number(x) => x.as_f64().unwrap_or(0.0),
        V::String(t) => t.trim().parse().unwrap_or(0.0),
        V::Bool(true) => 1.0,
        _ => 0.0,
    }
}
pub fn n_o(v: Option<&V>) -> f64 { v.map(n).unwrap_or(0.0) }
pub fn num_str(f: f64) -> String {
    if f.fract() == 0.0 && f.abs() < 1e15 { format!("{}", f as i64) } else { format!("{}", f) }
}
pub fn num(f: f64) -> V {
    if f.fract() == 0.0 && f.abs() < 9e15 { V::from(f as i64) } else { serde_json::Number::from_f64(f).map(V::Number).unwrap_or(V::Null) }
}

// Acesso encadeado: g(&v, &["a","b"]) = v.a.b (ou Null)
pub fn g<'a>(v: &'a V, caminho: &[&str]) -> &'a V {
    static NULO: V = V::Null;
    let mut atual = v;
    for c in caminho {
        atual = match atual.get(*c) { Some(x) => x, None => return &NULO };
    }
    atual
}
pub fn gs(v: &V, caminho: &[&str]) -> String { s(g(v, caminho)) }
pub fn gt(v: &V, caminho: &[&str]) -> bool { tru(g(v, caminho)) }

// Garante que v[k] é objeto e devolve ele
pub fn obj_em<'a>(v: &'a mut V, k: &str) -> &'a mut Obj {
    let o = v.as_object_mut().expect("objeto");
    if !o.get(k).map(|x| x.is_object()).unwrap_or(false) { o.insert(k.into(), V::Object(Obj::new())); }
    o.get_mut(k).unwrap().as_object_mut().unwrap()
}
pub fn arr_em<'a>(v: &'a mut V, k: &str) -> &'a mut Vec<V> {
    let o = v.as_object_mut().expect("objeto");
    if !o.get(k).map(|x| x.is_array()).unwrap_or(false) { o.insert(k.into(), V::Array(vec![])); }
    o.get_mut(k).unwrap().as_array_mut().unwrap()
}
pub fn set(v: &mut V, k: &str, valor: V) { if let Some(o) = v.as_object_mut() { o.insert(k.into(), valor); } }
pub fn soma(v: &mut V, k: &str, d: f64) { let atual = n_o(v.get(k)); set(v, k, num(atual + d)); }

// Remove chaves com undefined (no JS, JSON.stringify some com elas): aqui usamos Null como "undefined" só onde o JS usa undefined
pub fn sem_nulos(mut o: Obj, chaves: &[&str]) -> Obj { for c in chaves { if o.get(*c).map(|x| x.is_null()).unwrap_or(false) { o.remove(*c); } } o }

// Texto cortado como no JS (slice por unidade UTF-16 vira por caractere: diferença só em emoji no corte)
pub fn corta(texto: &str, limite: usize) -> String {
    let t = texto.trim();
    if t.len() <= limite { return t.to_string(); }
    match t.char_indices().nth(limite) { Some((i, _)) => { let mut r = t[..i].to_string(); r.push('…'); r } None => t.to_string() }
}
pub fn fatia(texto: &str, limite: usize) -> String { if texto.len() <= limite { return texto.to_string(); } match texto.char_indices().nth(limite) { Some((i, _)) => texto[..i].to_string(), None => texto.to_string() } }

pub fn agora_ms() -> f64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.0) }
// Date.parse: ISO 8601; inválido = NaN (aqui 0 para as comparações, como o "|| 0" do JS)
pub fn data_ms(t: &str) -> f64 {
    chrono::DateTime::parse_from_rfc3339(t).map(|d| d.timestamp_millis() as f64)
        .or_else(|_| chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%dT%H:%M:%S%.f").map(|d| d.and_local_timezone(chrono::Local).single().map(|x| x.timestamp_millis() as f64).unwrap_or(0.0)))
        .unwrap_or(0.0)
}
pub fn data_ms_v(v: &V) -> f64 { match v { V::String(t) => data_ms(t), V::Number(x) => x.as_f64().unwrap_or(0.0), _ => 0.0 } }
pub fn iso_agora() -> String { iso(agora_ms()) }
pub fn iso(ms: f64) -> String {
    chrono::DateTime::from_timestamp_millis(ms as i64).map(|d| d.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()).unwrap_or_default()
}
// Dia local "AAAA-MM-DD"
pub fn dia_local(ms: Option<f64>) -> String {
    let ms = ms.unwrap_or_else(agora_ms);
    chrono::DateTime::from_timestamp_millis(ms as i64).map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d").to_string()).unwrap_or_default()
}
// new Date("AAAA-MM-DDT00:00:00").getTime() (meia-noite local)
pub fn meia_noite_local(dia: &str) -> f64 {
    chrono::NaiveDate::parse_from_str(dia, "%Y-%m-%d").ok()
        .and_then(|d| d.and_hms_opt(0, 0, 0)).and_then(|d| d.and_local_timezone(chrono::Local).earliest())
        .map(|d| d.timestamp_millis() as f64).unwrap_or(0.0)
}

pub fn mtime_ms(m: &std::fs::Metadata) -> f64 {
    m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs() as f64 * 1000.0 + d.subsec_nanos() as f64 / 1e6).unwrap_or(0.0)
}

pub fn hex_aleatorio(bytes: usize) -> String { use rand::RngCore; let mut b = vec![0u8; bytes]; rand::thread_rng().fill_bytes(&mut b); hex::encode(b) }
pub fn uuid4() -> String {
    use rand::RngCore; let mut b = [0u8; 16]; rand::thread_rng().fill_bytes(&mut b);
    b[6] = (b[6] & 0x0f) | 0x40; b[8] = (b[8] & 0x3f) | 0x80; let h = hex::encode(b);
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

// path.basename / path.resolve no estilo Windows do Node
pub fn basename(p: &str) -> String { p.rsplit(|c| c == '\\' || c == '/').find(|x| !x.is_empty()).unwrap_or("").to_string() }
pub fn resolve(base: &str, p: &str) -> String {
    let caminho = std::path::Path::new(p);
    let junto = if caminho.is_absolute() || p.starts_with('\\') || p.starts_with('/') { std::path::PathBuf::from(p) } else { std::path::Path::new(if base.is_empty() { "." } else { base }).join(p) };
    let abs = if junto.is_absolute() { junto } else { std::env::current_dir().unwrap_or_default().join(junto) };
    normaliza(&abs.to_string_lossy())
}
pub fn normaliza(p: &str) -> String {
    let p = p.replace('/', "\\");
    let (prefixo, resto) = if p.len() >= 2 && p.as_bytes()[1] == b':' { (p[..2].to_string(), &p[2..]) } else if p.starts_with("\\\\") { (String::from("\\\\"), &p[2..]) } else { (String::new(), &p[..]) };
    let mut partes: Vec<&str> = vec![];
    for parte in resto.split('\\') {
        match parte { "" | "." => {}, ".." => { partes.pop(); }, x => partes.push(x) }
    }
    let unidade = prefixo;
    format!("{}\\{}", unidade, partes.join("\\"))
}
pub fn join(a: &str, b: &str) -> String { std::path::Path::new(a).join(b).to_string_lossy().to_string() }

// JSON.parse que não derruba
pub fn parse(t: &str) -> Option<V> { serde_json::from_str(t).ok() }
pub fn obj() -> V { V::Object(Obj::new()) }
