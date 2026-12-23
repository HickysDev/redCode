// Janela solta do vídeo: a altura acompanha a proporção do vídeo e o app avisa quando o ponteiro está em cima dela
// (a janela é toda área de arrastar e o Windows não manda o mouse para a página ali)
use tauri::WebviewWindow;

pub fn acompanha(j: &WebviewWindow) {
    let j = j.clone();
    std::thread::spawn(move || {
        let mut antes = false;
        loop {
            std::thread::sleep(std::time::Duration::from_millis(120));
            let Ok(vis) = j.is_visible() else { return };
            let mut p = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
            unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p); }
            let (Ok(pos), Ok(t)) = (j.outer_position(), j.outer_size()) else { return };
            let dentro = vis && p.x >= pos.x && p.x < pos.x + t.width as i32 && p.y >= pos.y && p.y < pos.y + t.height as i32;
            if dentro != antes { antes = dentro; let _ = j.eval(&format!("window.__rcEvento && window.__rcEvento('pairando', {})", dentro)); }
        }
    });
}
// Mantém a largura e o canto de baixo (a janela cresce ou encolhe para cima)
pub fn proporcao(j: &WebviewWindow, r: f64) -> bool {
    if !(r > 0.2 && r < 6.0) { return false; }
    let escala = j.scale_factor().unwrap_or(1.0);
    let (Ok(p), Ok(t)) = (j.outer_position(), j.outer_size()) else { return false };
    let altura = ((t.width as f64 / r).round() as u32).max((108.0 * escala) as u32);
    let _ = j.set_size(tauri::PhysicalSize::new(t.width, altura));
    let _ = j.set_position(tauri::PhysicalPosition::new(p.x, p.y + t.height as i32 - altura as i32));
    true
}
