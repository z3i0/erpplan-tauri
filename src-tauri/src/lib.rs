use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;
use tauri::{
    webview::{DownloadEvent, PageLoadEvent, WebviewBuilder},
    window::WindowBuilder,
    LogicalPosition, LogicalSize, Manager, PhysicalPosition, PhysicalSize, Webview, WebviewUrl,
    WebviewWindowBuilder, Window, WindowEvent,
};
use tauri_plugin_opener::OpenerExt;
use tauri_plugin_updater::UpdaterExt;
use url::Url;

const APP_URL: &str = "https://erpplan.xyz/home";
const ALLOWED_HOST: &str = "erpplan.xyz";
const NEW_WINDOW_SENTINEL_HOST: &str = "madar-open-window.invalid";
const TITLEBAR_HEIGHT: f64 = 40.0;
static CHILD_WINDOW_SEQ: AtomicUsize = AtomicUsize::new(1);

fn extract_new_window_sentinel(url: &Url) -> Option<Url> {
    if url.host_str() != Some(NEW_WINDOW_SENTINEL_HOST) {
        return None;
    }
    let raw = url
        .query_pairs()
        .find(|(k, _)| k == "url")
        .map(|(_, v)| v.into_owned())?;
    let parsed = raw.parse::<Url>().ok()?;
    if matches!(parsed.scheme(), "http" | "https") {
        Some(parsed)
    } else {
        None
    }
}

fn titlebar_label(window_label: &str) -> String {
    format!("{window_label}-titlebar")
}

fn content_label(window_label: &str) -> String {
    format!("{window_label}-content")
}

fn layout_window_webviews(window: &Window) {
    let label = window.label();
    if label == "splash" {
        return;
    }
    let Ok(size) = window.inner_size() else {
        return;
    };
    let scale = window.scale_factor().unwrap_or(1.0);
    let bar_h_phys = ((TITLEBAR_HEIGHT * scale).round() as u32).min(size.height);
    let content_h_phys = size.height.saturating_sub(bar_h_phys);

    if let Some(tb) = window.app_handle().get_webview(&titlebar_label(label)) {
        let _ = tb.set_position(PhysicalPosition::new(0, 0));
        let _ = tb.set_size(PhysicalSize::new(size.width, bar_h_phys));
        let maximized = window.is_maximized().unwrap_or(false);
        let flag = if maximized { "true" } else { "false" };
        let _ = tb.eval(&format!(
            "window.__madarSetMaximized && window.__madarSetMaximized({flag});"
        ));
    }
    if let Some(content) = window.app_handle().get_webview(&content_label(label)) {
        let _ = content.set_position(PhysicalPosition::new(0, bar_h_phys as i32));
        let _ = content.set_size(PhysicalSize::new(size.width, content_h_phys));
    }
}

fn push_title_to_titlebar(app: &tauri::AppHandle, window_label: &str, title: &str) {
    if let Some(tb) = app.get_webview(&titlebar_label(window_label)) {
        let serialized = serde_json::to_string(title).unwrap_or_else(|_| "\"Madar\"".to_string());
        let _ = tb.eval(&format!(
            "window.__madarSetTitle && window.__madarSetTitle({serialized});"
        ));
    }
}

fn push_loading_to_titlebar(app: &tauri::AppHandle, window_label: &str, loading: bool) {
    if let Some(tb) = app.get_webview(&titlebar_label(window_label)) {
        let flag = if loading { "true" } else { "false" };
        let _ = tb.eval(&format!(
            "window.__madarSetLoading && window.__madarSetLoading({flag});"
        ));
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SavedWindowState {
    width: u32,
    height: u32,
    x: Option<i32>,
    y: Option<i32>,
    maximized: bool,
}

fn window_state_path(app: &tauri::AppHandle) -> Option<PathBuf> {
    app.path()
        .app_config_dir()
        .ok()
        .map(|dir| dir.join("window-state.json"))
}

fn load_window_state(app: &tauri::AppHandle) -> Option<SavedWindowState> {
    let path = window_state_path(app)?;
    let raw = std::fs::read_to_string(path).ok()?;
    let state: SavedWindowState = serde_json::from_str(&raw).ok()?;
    if state.width < 375 || state.height < 600 {
        return None;
    }
    Some(state)
}

fn save_window_state(window: &tauri::Window) {
    if window.label() != "main" {
        return;
    }
    let app = window.app_handle();
    let Some(path) = window_state_path(app) else {
        return;
    };
    let maximized = window.is_maximized().unwrap_or(false);
    let prev = load_window_state(app);

    let (width, height, x, y) = if maximized {
        if let Some(p) = prev {
            (p.width, p.height, p.x, p.y)
        } else {
            (1280, 820, None, None)
        }
    } else {
        let scale = window.scale_factor().unwrap_or(1.0);
        let size = window
            .inner_size()
            .unwrap_or(PhysicalSize::new(1280, 820))
            .to_logical::<u32>(scale);
        let pos = window
            .outer_position()
            .ok()
            .map(|p| p.to_logical::<i32>(scale));
        if size.width < 375 || size.height < 600 {
            return;
        }
        (
            size.width,
            size.height,
            pos.map(|p| p.x),
            pos.map(|p| p.y),
        )
    };

    let state = SavedWindowState {
        width,
        height,
        x,
        y,
        maximized,
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(&state) {
        let _ = std::fs::write(path, json);
    }
}

struct SplashState {
    main_loaded: AtomicBool,
    splash_ready: AtomicBool,
    handed_off: AtomicBool,
    load_seq: AtomicUsize,
    restore_maximized: AtomicBool,
}

fn try_handoff_to_main(app: &tauri::AppHandle) {
    let state = app.state::<SplashState>();
    if !state.main_loaded.load(Ordering::SeqCst) || !state.splash_ready.load(Ordering::SeqCst) {
        return;
    }
    if state.handed_off.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Some(main_win) = app.get_window("main") {
        let _ = main_win.show();
        if state.restore_maximized.load(Ordering::SeqCst) {
            let _ = main_win.maximize();
        }
        layout_window_webviews(&main_win);
        let _ = main_win.set_focus();
    }
    let app_clone = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        std::thread::sleep(Duration::from_millis(80));
        if let Some(splash_win) = app_clone.get_webview_window("splash") {
            let _ = splash_win.close();
        }
    });
}

#[tauri::command]
fn close_splash(app: tauri::AppHandle) {
    if let Some(splash_win) = app.get_webview_window("splash") {
        let _ = splash_win.close();
    }
}

#[tauri::command]
fn titlebar_get_title(webview: Webview) -> String {
    webview
        .window()
        .title()
        .unwrap_or_else(|_| "Madar".to_string())
}

#[tauri::command]
fn titlebar_is_maximized(webview: Webview) -> bool {
    webview.window().is_maximized().unwrap_or(false)
}

#[tauri::command]
fn titlebar_minimize(webview: Webview) {
    let _ = webview.window().minimize();
}

#[tauri::command]
fn titlebar_close(webview: Webview) {
    let _ = webview.window().close();
}

#[tauri::command]
fn titlebar_toggle_maximize(webview: Webview) {
    let win = webview.window();
    if win.is_maximized().unwrap_or(false) {
        let _ = win.unmaximize();
    } else {
        let _ = win.maximize();
    }
}

#[tauri::command]
fn titlebar_start_dragging(webview: Webview) {
    let _ = webview.window().start_dragging();
}

#[tauri::command]
fn titlebar_go_back(app: tauri::AppHandle, webview: Webview) {
    let win_label = webview.window().label().to_string();
    if let Some(content) = app.get_webview(&content_label(&win_label)) {
        let _ = content.eval("window.history.back()");
    }
}

#[tauri::command]
fn titlebar_reload(app: tauri::AppHandle, webview: Webview) {
    let win_label = webview.window().label().to_string();
    if let Some(content) = app.get_webview(&content_label(&win_label)) {
        let _ = content.reload();
    }
}

#[tauri::command]
fn enter_app(app: tauri::AppHandle) {
    let state = app.state::<SplashState>();
    state.splash_ready.store(true, Ordering::SeqCst);

    if !state.main_loaded.load(Ordering::SeqCst) {
        if let Some(main_content) = app.get_webview(&content_label("main")) {
            if let Ok(url) = APP_URL.parse::<Url>() {
                let _ = main_content.navigate(url);
            }
        }
    }

    try_handoff_to_main(&app);
}

#[tauri::command]
async fn check_connection() -> bool {
    tauri::async_runtime::spawn_blocking(|| {
        use std::net::{TcpStream, ToSocketAddrs};
        use std::time::Duration;

        let Ok(addrs) = "erpplan.xyz:443".to_socket_addrs() else {
            return false;
        };
        for addr in addrs {
            if TcpStream::connect_timeout(&addr, Duration::from_secs(4)).is_ok() {
                return true;
            }
        }
        false
    })
    .await
    .unwrap_or(false)
}

fn is_internal_url(url: &Url) -> bool {
    match url.scheme() {
        "http" | "https" => url
            .host_str()
            .map(|host| {
                host == ALLOWED_HOST
                    || host.ends_with(&format!(".{ALLOWED_HOST}"))
                    || host == "tauri.localhost"
                    || host.ends_with(".tauri.localhost")
                    || host == "localhost"
            })
            .unwrap_or(false),
        "tauri" | "about" | "blob" | "data" => true,
        _ => false,
    }
}

#[cfg(target_os = "linux")]
mod linux_print {
    use std::process::Command;
    use std::time::{SystemTime, UNIX_EPOCH};
    use tauri::Manager;

    const HTML2CANVAS_JS: &str = include_str!("../vendor/html2canvas.min.js");
    const JSPDF_JS: &str = include_str!("../vendor/jspdf.umd.min.js");

    pub fn list_cups_printers() -> (Vec<String>, Option<String>) {
        let mut printers = Vec::new();
        if let Ok(out) = Command::new("lpstat").arg("-e").output() {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                for line in text.lines() {
                    let name = line.trim();
                    if !name.is_empty() && !printers.iter().any(|p| p == name) {
                        printers.push(name.to_string());
                    }
                }
            }
        }
        if let Ok(out) = Command::new("lpstat").arg("-a").output() {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                for line in text.lines() {
                    if let Some(name) = line.split_whitespace().next() {
                        if !name.is_empty() && !printers.iter().any(|p| p == name) {
                            printers.push(name.to_string());
                        }
                    }
                }
            }
        }

        let mut default_printer = None;
        if let Ok(out) = Command::new("lpstat").arg("-d").output() {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                if let Some((_, rhs)) = text.split_once(':') {
                    let name = rhs.trim();
                    if !name.is_empty() {
                        default_printer = Some(name.to_string());
                    }
                }
            }
        }

        (printers, default_printer)
    }

    fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
        let mut out = Vec::with_capacity(input.len() * 3 / 4);
        let mut buf: u32 = 0;
        let mut bits: u8 = 0;

        for b in input.bytes() {
            let val = match b {
                b'A'..=b'Z' => b - b'A',
                b'a'..=b'z' => b - b'a' + 26,
                b'0'..=b'9' => b - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                b'=' => break,
                b' ' | b'\n' | b'\r' | b'\t' => continue,
                _ => return Err("Invalid base64 character".to_string()),
            };
            buf = (buf << 6) | (val as u32);
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push(((buf >> bits) & 0xff) as u8);
            }
        }
        Ok(out)
    }

    pub fn handle_message(app: &tauri::AppHandle, payload: &str) -> Result<String, String> {
        let json: serde_json::Value =
            serde_json::from_str(payload).map_err(|e| format!("Invalid JSON: {e}"))?;

        let action = json["action"].as_str().unwrap_or("print");
        let pdf_b64 = json["pdfBase64"]
            .as_str()
            .ok_or_else(|| "Missing pdfBase64".to_string())?;
        let pdf_bytes = decode_base64(pdf_b64)?;

        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);

        if action == "save_pdf" {
            let dir = app
                .path()
                .download_dir()
                .unwrap_or_else(|_| std::env::temp_dir());
            let path = dir.join(format!("Madar-{ts}.pdf"));
            std::fs::write(&path, &pdf_bytes).map_err(|e| format!("Write failed: {e}"))?;
            return Ok(format!("Saved PDF to {}", path.display()));
        }

        let tmp_path = std::env::temp_dir().join(format!("erpplan-print-{ts}.pdf"));
        std::fs::write(&tmp_path, &pdf_bytes).map_err(|e| format!("Write failed: {e}"))?;

        let printer = json["printer"].as_str().unwrap_or("");
        let copies = json["copies"].as_u64().unwrap_or(1).clamp(1, 99);
        let paper = json["paper"].as_str().unwrap_or("A4");

        let mut cmd = Command::new("lp");
        if !printer.is_empty() {
            cmd.arg("-d").arg(printer);
        }
        cmd.arg("-n").arg(copies.to_string());
        match paper {
            "A4" => {
                cmd.arg("-o").arg("media=A4");
            }
            "A5" => {
                cmd.arg("-o").arg("media=A5");
            }
            "Letter" => {
                cmd.arg("-o").arg("media=Letter");
            }
            _ => {}
        }
        cmd.arg(&tmp_path);

        let output = cmd
            .output()
            .map_err(|e| format!("Failed to run lp: {e}"))?;

        if output.status.success() {
            let target = if printer.is_empty() {
                "default printer"
            } else {
                printer
            };
            Ok(format!("Print job sent to {target}"))
        } else {
            let err_msg = String::from_utf8_lossy(&output.stderr).trim().to_string();
            Err(if err_msg.is_empty() {
                "CUPS print command failed".to_string()
            } else {
                err_msg
            })
        }
    }

    pub fn build_init_script() -> String {
        let (printers, default_printer) = list_cups_printers();
        let printers_json = serde_json::to_string(&printers).unwrap_or_else(|_| "[]".to_string());
        let default_json =
            serde_json::to_string(&default_printer).unwrap_or_else(|_| "null".to_string());

        let mut script = String::with_capacity(HTML2CANVAS_JS.len() + JSPDF_JS.len() + 16384);
        script.push_str(HTML2CANVAS_JS);
        script.push('\n');
        script.push_str(JSPDF_JS);
        script.push('\n');
        script.push_str(&format!(
            "window.__ERPPLAN_CUPS_PRINTERS = {printers_json};\nwindow.__ERPPLAN_DEFAULT_PRINTER = {default_json};\n"
        ));
        script.push_str(PRINT_UI_JS);
        script
    }

    const PRINT_UI_JS: &str = r#"
(function () {
  if (window.__tauriPrintModalInstalled) return;
  window.__tauriPrintModalInstalled = true;

  function buildPrintableDocHtml(sourceDoc, bodyHtml, dirAttr, bodyClass) {
    var headParts = ['<meta charset="UTF-8">', '<base href="https://erpplan.xyz/">'];
    if (sourceDoc && sourceDoc.head) {
      var nodes = sourceDoc.head.querySelectorAll('style, link[rel="stylesheet"]');
      for (var i = 0; i < nodes.length; i++) {
        headParts.push(nodes[i].outerHTML);
      }
    }
    headParts.push(
      '<style>' +
      'html, body { background: #ffffff !important; color: #000000 !important; margin: 0 !important; padding: 12px !important; width: 100% !important; box-sizing: border-box !important; }' +
      '.no-print, .modal-backdrop { display: none !important; }' +
      '* { -webkit-print-color-adjust: exact !important; print-color-adjust: exact !important; }' +
      '</style>'
    );
    var dir = dirAttr ? ' dir="' + dirAttr.replace(/"/g, '') + '"' : ' dir="rtl"';
    var cls = bodyClass ? ' class="' + bodyClass.replace(/"/g, '') + '"' : '';
    return '<!doctype html><html' + dir + '><head>' + headParts.join('\n') + '</head><body' + cls + '>' + bodyHtml + '</body></html>';
  }

  function capturePrintableHtml() {
    var iframes = document.querySelectorAll('iframe');
    for (var i = iframes.length - 1; i >= 0; i--) {
      try {
        var ifr = iframes[i];
        var doc = ifr.contentDocument || (ifr.contentWindow && ifr.contentWindow.document);
        if (doc && doc.body && doc.body.innerHTML && doc.body.innerHTML.trim().length > 0) {
          var dir = (doc.documentElement && doc.documentElement.getAttribute('dir')) || doc.body.getAttribute('dir') || document.documentElement.getAttribute('dir') || 'rtl';
          var clone = doc.body.cloneNode(true);
          var scripts = clone.querySelectorAll('script');
          for (var s = 0; s < scripts.length; s++) scripts[s].remove();
          return buildPrintableDocHtml(doc, clone.innerHTML, dir, doc.body.className || '');
        }
      } catch (e) {}
    }

    var receipt = document.getElementById('receipt_section');
    var targetEl = (receipt && receipt.innerHTML && receipt.innerHTML.trim().length > 0) ? receipt : document.body;
    var mainDir = document.documentElement.getAttribute('dir') || document.body.getAttribute('dir') || 'rtl';
    var mainClone = targetEl.cloneNode(true);
    var mainScripts = mainClone.querySelectorAll('script, #__erpplan_print_modal');
    for (var m = 0; m < mainScripts.length; m++) mainScripts[m].remove();
    return buildPrintableDocHtml(document, mainClone.innerHTML, mainDir, document.body.className || '');
  }

  function getPaperWidthMm(paper) {
    if (paper === '80mm') return 80;
    if (paper === 'A5') return 148;
    if (paper === 'Letter') return 215.9;
    return 210;
  }

  function getPaperHeightMm(paper) {
    if (paper === 'A5') return 210;
    if (paper === 'Letter') return 279.4;
    return 297;
  }

  function setStatus(state, msg) {
    var el = document.getElementById('__erpplan_print_status');
    if (!el) return;
    el.textContent = msg;
    el.style.display = 'block';
    if (state === 'loading') {
      el.style.background = 'rgba(37,99,235,0.18)';
      el.style.border = '1px solid rgba(59,130,246,0.45)';
      el.style.color = '#93c5fd';
    } else if (state === 'ok') {
      el.style.background = 'rgba(16,185,129,0.15)';
      el.style.border = '1px solid rgba(16,185,129,0.45)';
      el.style.color = '#6ee7b7';
    } else {
      el.style.background = 'rgba(239,68,68,0.15)';
      el.style.border = '1px solid rgba(239,68,68,0.45)';
      el.style.color = '#fca5a5';
    }
  }

  window.__tauriPrintStatus = function (ok, msg) {
    setStatus(ok ? 'ok' : 'err', msg);
    var printBtn = document.getElementById('__erpplan_btn_print');
    var saveBtn = document.getElementById('__erpplan_btn_save');
    if (printBtn) { printBtn.disabled = false; printBtn.style.opacity = '1'; }
    if (saveBtn) { saveBtn.disabled = false; saveBtn.style.opacity = '1'; }
  };

  function generatePdfBase64(iframe, paper) {
    var doc = iframe.contentDocument;
    var target = doc.body;
    return window.html2canvas(target, {
      scale: 2,
      useCORS: true,
      allowTaint: false,
      backgroundColor: '#ffffff',
      logging: false,
      windowWidth: target.scrollWidth,
      windowHeight: target.scrollHeight
    }).then(function (canvas) {
      var jsPDF = window.jspdf && window.jspdf.jsPDF;
      if (!jsPDF) throw new Error('jsPDF is not available');

      var imgData = canvas.toDataURL('image/png');
      var wMm = getPaperWidthMm(paper);
      var imgHeightMm = (canvas.height * wMm) / canvas.width;

      if (paper === '80mm') {
        var hMm = Math.max(imgHeightMm + 4, 40);
        var pdfThermal = new jsPDF({ orientation: 'p', unit: 'mm', format: [wMm, hMm] });
        pdfThermal.addImage(imgData, 'PNG', 0, 0, wMm, imgHeightMm);
        return pdfThermal.output('datauristring').split(',')[1];
      }

      var pageH = getPaperHeightMm(paper);
      var pdf = new jsPDF({ orientation: 'p', unit: 'mm', format: paper.toLowerCase() });
      var heightLeft = imgHeightMm;
      var position = 0;

      pdf.addImage(imgData, 'PNG', 0, position, wMm, imgHeightMm);
      heightLeft -= pageH;

      while (heightLeft > 1) {
        position = heightLeft - imgHeightMm;
        pdf.addPage();
        pdf.addImage(imgData, 'PNG', 0, position, wMm, imgHeightMm);
        heightLeft -= pageH;
      }

      return pdf.output('datauristring').split(',')[1];
    });
  }

  function closeModal() {
    var existing = document.getElementById('__erpplan_print_modal');
    if (existing) existing.remove();
  }

  function openPrintPreviewModal(html) {
    closeModal();

    var savedPrinter = localStorage.getItem('__erpplan_printer') || window.__ERPPLAN_DEFAULT_PRINTER || '';
    var savedPaper = localStorage.getItem('__erpplan_paper') || 'A4';
    var savedZoom = localStorage.getItem('__erpplan_zoom') || '1';

    var overlay = document.createElement('div');
    overlay.id = '__erpplan_print_modal';
    overlay.setAttribute('dir', 'ltr');
    overlay.style.cssText = 'position:fixed;inset:0;z-index:2147483647;background:rgba(2,6,23,0.88);backdrop-filter:blur(6px);display:flex;flex-wrap:nowrap;font-family:Inter,system-ui,-apple-system,Segoe UI,sans-serif;color:#f8fafc;';

    var modalCss = document.createElement('style');
    modalCss.textContent = [
      '#__erpplan_print_modal { color-scheme: dark; }',
      '#__erpplan_print_modal * { box-sizing: border-box; }',
      '#__erpplan_print_modal .ep-field-label { display:block; font-size:11px; font-weight:600; text-transform:uppercase; letter-spacing:0.06em; color:#94a3b8; margin-bottom:6px; }',
      '#__erpplan_print_modal .ep-input { width:100%; background-color:#0f172a !important; color:#f8fafc !important; border:1px solid #334155; border-radius:8px; padding:9px 12px; font-size:13px; outline:none; transition:border-color .15s; }',
      '#__erpplan_print_modal select.ep-input { -webkit-appearance:none; appearance:none; padding-right:34px; cursor:pointer; background-image:url("data:image/svg+xml,%3Csvg xmlns=\'http://www.w3.org/2000/svg\' width=\'16\' height=\'16\' viewBox=\'0 0 24 24\' fill=\'none\' stroke=\'%2394a3b8\' stroke-width=\'2\' stroke-linecap=\'round\' stroke-linejoin=\'round\'%3E%3Cpolyline points=\'6 9 12 15 18 9\'/%3E%3C/svg%3E"); background-repeat:no-repeat; background-position:right 10px center; background-size:16px; }',
      '#__erpplan_print_modal select.ep-input option { background-color:#0f172a; color:#f8fafc; }',
      '#__erpplan_print_modal .ep-input:focus { border-color:#3b82f6; }',
      '#__erpplan_print_modal .ep-btn { width:100%; display:inline-flex; align-items:center; justify-content:center; gap:8px; border-radius:8px; padding:10px 14px; font-size:13px; font-weight:600; cursor:pointer; border:1px solid transparent; transition:all .15s; }',
      '#__erpplan_print_modal .ep-btn:disabled { cursor:not-allowed; opacity:0.65; }',
      '#__erpplan_print_modal .ep-btn-primary { background:#2563eb; color:#ffffff; }',
      '#__erpplan_print_modal .ep-btn-primary:hover:not(:disabled) { background:#1d4ed8; }',
      '#__erpplan_print_modal .ep-btn-secondary { background:#1e293b; color:#e2e8f0; border-color:#334155; }',
      '#__erpplan_print_modal .ep-btn-secondary:hover:not(:disabled) { background:#334155; }',
      '#__erpplan_print_modal .ep-btn-ghost { background:transparent; color:#94a3b8; border-color:#334155; }',
      '#__erpplan_print_modal .ep-btn-ghost:hover { background:#1e293b; color:#f8fafc; }',
      '@media (max-width: 780px) { #__erpplan_print_modal { flex-direction:column; } #__erpplan_sidebar { width:100% !important; max-height:46vh; overflow-y:auto; border-right:none !important; border-bottom:1px solid #1e293b; } }'
    ].join('\n');
    overlay.appendChild(modalCss);

    var sidebar = document.createElement('aside');
    sidebar.id = '__erpplan_sidebar';
    sidebar.style.cssText = 'width:320px;flex-shrink:0;background:#0b1120;border-right:1px solid #1e293b;padding:24px 20px;display:flex;flex-direction:column;gap:20px;overflow-y:auto;';

    var header = document.createElement('div');
    header.style.cssText = 'display:flex;align-items:center;justify-content:space-between;padding-bottom:16px;border-bottom:1px solid #1e293b;';
    header.innerHTML =
      '<div style="display:flex;align-items:center;gap:10px;">' +
        '<div style="width:36px;height:36px;border-radius:10px;background:rgba(37,99,235,0.16);border:1px solid rgba(59,130,246,0.35);display:flex;align-items:center;justify-content:center;color:#60a5fa;">' +
          '<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="6 9 6 2 18 2 18 9"/><path d="M6 18H4a2 2 0 0 1-2-2v-5a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v5a2 2 0 0 1-2 2h-2"/><rect x="6" y="14" width="12" height="8"/></svg>' +
        '</div>' +
        '<div>' +
          '<div style="font-size:15px;font-weight:700;color:#f8fafc;line-height:1.2;">Print Preview</div>' +
          '<div style="font-size:12px;color:#64748b;margin-top:2px;">Madar Desktop</div>' +
        '</div>' +
      '</div>';

    var closeIconBtn = document.createElement('button');
    closeIconBtn.type = 'button';
    closeIconBtn.title = 'Close (Esc)';
    closeIconBtn.textContent = '✕';
    closeIconBtn.style.cssText = 'width:32px;height:32px;border-radius:8px;border:1px solid #1e293b;background:#0f172a;color:#94a3b8;font-size:14px;cursor:pointer;display:flex;align-items:center;justify-content:center;';
    closeIconBtn.onclick = closeModal;
    header.appendChild(closeIconBtn);
    sidebar.appendChild(header);

    var controls = document.createElement('div');
    controls.style.cssText = 'display:flex;flex-direction:column;gap:16px;';

    var printerWrap = document.createElement('div');
    var printerLabel = document.createElement('label');
    printerLabel.className = 'ep-field-label';
    printerLabel.textContent = 'Destination';
    var printerSelect = document.createElement('select');
    printerSelect.className = 'ep-input';
    var printers = window.__ERPPLAN_CUPS_PRINTERS || [];
    if (printers.length === 0) {
      var optDef = document.createElement('option');
      optDef.value = '';
      optDef.textContent = 'Default System Printer';
      printerSelect.appendChild(optDef);
    } else {
      for (var i = 0; i < printers.length; i++) {
        var opt = document.createElement('option');
        opt.value = printers[i];
        opt.textContent = printers[i];
        if (printers[i] === savedPrinter) opt.selected = true;
        printerSelect.appendChild(opt);
      }
    }
    printerWrap.appendChild(printerLabel);
    printerWrap.appendChild(printerSelect);
    controls.appendChild(printerWrap);

    var paperWrap = document.createElement('div');
    var paperLabel = document.createElement('label');
    paperLabel.className = 'ep-field-label';
    paperLabel.textContent = 'Paper Size';
    var paperSelect = document.createElement('select');
    paperSelect.className = 'ep-input';
    [
      ['A4', 'A4 (210 × 297 mm)'],
      ['A5', 'A5 (148 × 210 mm)'],
      ['80mm', 'Thermal Roll (80 mm)'],
      ['Letter', 'Letter (216 × 279 mm)']
    ].forEach(function (item) {
      var o = document.createElement('option');
      o.value = item[0];
      o.textContent = item[1];
      if (item[0] === savedPaper) o.selected = true;
      paperSelect.appendChild(o);
    });
    paperWrap.appendChild(paperLabel);
    paperWrap.appendChild(paperSelect);
    controls.appendChild(paperWrap);

    var rowGrid = document.createElement('div');
    rowGrid.style.cssText = 'display:grid;grid-template-columns:1fr 1fr;gap:12px;';

    var copiesWrap = document.createElement('div');
    var copiesLabel = document.createElement('label');
    copiesLabel.className = 'ep-field-label';
    copiesLabel.textContent = 'Copies';
    var copiesInput = document.createElement('input');
    copiesInput.className = 'ep-input';
    copiesInput.type = 'number';
    copiesInput.min = '1';
    copiesInput.max = '99';
    copiesInput.value = '1';
    copiesWrap.appendChild(copiesLabel);
    copiesWrap.appendChild(copiesInput);

    var zoomWrap = document.createElement('div');
    var zoomLabel = document.createElement('label');
    zoomLabel.className = 'ep-field-label';
    zoomLabel.textContent = 'Preview Zoom';
    var zoomSelect = document.createElement('select');
    zoomSelect.className = 'ep-input';
    [['0.75', '75%'], ['0.9', '90%'], ['1', '100%'], ['1.2', '120%']].forEach(function (z) {
      var zo = document.createElement('option');
      zo.value = z[0];
      zo.textContent = z[1];
      if (z[0] === savedZoom) zo.selected = true;
      zoomSelect.appendChild(zo);
    });
    zoomWrap.appendChild(zoomLabel);
    zoomWrap.appendChild(zoomSelect);

    rowGrid.appendChild(copiesWrap);
    rowGrid.appendChild(zoomWrap);
    controls.appendChild(rowGrid);
    sidebar.appendChild(controls);

    var statusBar = document.createElement('div');
    statusBar.id = '__erpplan_print_status';
    statusBar.style.cssText = 'display:none;padding:10px 12px;border-radius:8px;font-size:12px;line-height:1.4;word-break:break-word;';
    sidebar.appendChild(statusBar);

    var actions = document.createElement('div');
    actions.style.cssText = 'margin-top:auto;display:flex;flex-direction:column;gap:10px;padding-top:16px;border-top:1px solid #1e293b;';

    var printBtn = document.createElement('button');
    printBtn.id = '__erpplan_btn_print';
    printBtn.type = 'button';
    printBtn.className = 'ep-btn ep-btn-primary';
    printBtn.innerHTML = '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="6 9 6 2 18 2 18 9"/><path d="M6 18H4a2 2 0 0 1-2-2v-5a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v5a2 2 0 0 1-2 2h-2"/><rect x="6" y="14" width="12" height="8"/></svg><span>Print</span>';

    var saveBtn = document.createElement('button');
    saveBtn.id = '__erpplan_btn_save';
    saveBtn.type = 'button';
    saveBtn.className = 'ep-btn ep-btn-secondary';
    saveBtn.innerHTML = '<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" y1="15" x2="12" y2="3"/></svg><span>Save as PDF</span>';

    var cancelBtn = document.createElement('button');
    cancelBtn.type = 'button';
    cancelBtn.className = 'ep-btn ep-btn-ghost';
    cancelBtn.textContent = 'Cancel';
    cancelBtn.onclick = closeModal;

    actions.appendChild(printBtn);
    actions.appendChild(saveBtn);
    actions.appendChild(cancelBtn);
    sidebar.appendChild(actions);

    var stage = document.createElement('main');
    stage.style.cssText = 'flex:1;overflow:auto;padding:32px;display:flex;justify-content:center;align-items:flex-start;background:radial-gradient(circle at top,#1e293b 0%,#020617 70%);';

    var sheet = document.createElement('div');
    sheet.style.cssText = 'background:#ffffff;box-shadow:0 24px 60px rgba(0,0,0,0.6);border-radius:6px;overflow:hidden;transform-origin:top center;transition:width 0.15s ease,transform 0.15s ease;';

    var previewIframe = document.createElement('iframe');
    previewIframe.id = '__erpplan_print_iframe';
    previewIframe.style.cssText = 'width:100%;min-height:80vh;border:0;display:block;background:#ffffff;';
    sheet.appendChild(previewIframe);
    stage.appendChild(sheet);

    overlay.appendChild(sidebar);
    overlay.appendChild(stage);
    document.body.appendChild(overlay);

    function applyPreviewLayout() {
      var p = paperSelect.value;
      var z = zoomSelect.value;
      localStorage.setItem('__erpplan_paper', p);
      localStorage.setItem('__erpplan_zoom', z);
      sheet.style.width = getPaperWidthMm(p) + 'mm';
      sheet.style.transform = 'scale(' + z + ')';
    }
    applyPreviewLayout();
    paperSelect.onchange = applyPreviewLayout;
    zoomSelect.onchange = applyPreviewLayout;
    printerSelect.onchange = function () {
      localStorage.setItem('__erpplan_printer', printerSelect.value);
    };

    previewIframe.onload = function () {
      try {
        var h = previewIframe.contentDocument.body.scrollHeight;
        if (h > 200) previewIframe.style.height = (h + 32) + 'px';
      } catch (e) {}
    };
    previewIframe.srcdoc = html;

    function runAction(action) {
      var handler = window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.erpplan_print;
      if (!handler) {
        setStatus('err', 'Print bridge is unavailable');
        return;
      }
      printBtn.disabled = true;
      saveBtn.disabled = true;
      setStatus('loading', action === 'save_pdf' ? 'Generating PDF...' : 'Sending print job...');
      var paper = paperSelect.value;
      generatePdfBase64(previewIframe, paper)
        .then(function (pdfBase64) {
          handler.postMessage(JSON.stringify({
            action: action,
            printer: printerSelect.value,
            copies: parseInt(copiesInput.value, 10) || 1,
            paper: paper,
            pdfBase64: pdfBase64
          }));
        })
        .catch(function (err) {
          window.__tauriPrintStatus(false, 'PDF generation failed: ' + (err && err.message ? err.message : err));
        });
    }

    printBtn.onclick = function () { runAction('print'); };
    saveBtn.onclick = function () { runAction('save_pdf'); };

    var onKeyDown = function (e) {
      if (e.key === 'Escape') {
        document.removeEventListener('keydown', onKeyDown);
        closeModal();
      }
    };
    document.addEventListener('keydown', onKeyDown);
  }

  window.__tauriCaptureAndPrint = function () {
    var html = capturePrintableHtml();
    openPrintPreviewModal(html);
    return true;
  };

  window.print = function () {
    window.__tauriCaptureAndPrint();
  };
})();
"#;
}

#[cfg(target_os = "linux")]
fn parse_semver_tuple(v: &str) -> Option<(u64, u64, u64)> {
    let clean = v.trim().trim_start_matches('v');
    let mut parts = clean.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch_raw = parts.next().unwrap_or("0").split('-').next().unwrap_or("0");
    let patch = patch_raw.parse::<u64>().ok()?;
    Some((major, minor, patch))
}

#[cfg(target_os = "linux")]
async fn check_for_deb_updates(app: tauri::AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    const LATEST_JSON_URL: &str =
        "https://github.com/z3i0/erpplan-tauri/releases/latest/download/latest.json";

    let client = reqwest::Client::builder()
        .user_agent("Madar-Updater")
        .timeout(Duration::from_secs(15))
        .build()?;

    let json: serde_json::Value = client
        .get(LATEST_JSON_URL)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    let remote_ver = json["version"]
        .as_str()
        .ok_or("Missing version in latest.json")?;
    let current_ver = app.package_info().version.to_string();

    let Some(remote_tuple) = parse_semver_tuple(remote_ver) else {
        return Ok(());
    };
    let Some(current_tuple) = parse_semver_tuple(&current_ver) else {
        return Ok(());
    };
    if remote_tuple <= current_tuple {
        return Ok(());
    }

    let deb_url = json["platforms"]["linux-x86_64-deb"]["url"]
        .as_str()
        .ok_or("Missing linux-x86_64-deb URL in latest.json")?;
    if !deb_url.starts_with("https://github.com/z3i0/erpplan-tauri/") {
        return Err("Unexpected .deb download URL".into());
    }

    eprintln!("[Madar Updater] Downloading .deb update v{remote_ver}...");
    let deb_bytes = client
        .get(deb_url)
        .send()
        .await?
        .error_for_status()?
        .bytes()
        .await?;

    let safe_ver: String = remote_ver
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.')
        .collect();
    let tmp_deb = std::env::temp_dir().join(format!("madar-update-{safe_ver}.deb"));
    std::fs::write(&tmp_deb, &deb_bytes)?;

    let tmp_deb_for_cmd = tmp_deb.clone();
    let status = tauri::async_runtime::spawn_blocking(move || {
        std::process::Command::new("pkexec")
            .args(["apt-get", "install", "-y", "--allow-downgrades"])
            .arg(&tmp_deb_for_cmd)
            .status()
    })
    .await??;

    let _ = std::fs::remove_file(&tmp_deb);

    if status.success() {
        app.restart();
    } else {
        return Err(format!("pkexec apt-get install exited with {status}").into());
    }
}

async fn check_for_updates(app: tauri::AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "linux")]
    if std::env::var_os("APPIMAGE").is_none() {
        if !cfg!(debug_assertions) {
            return check_for_deb_updates(app).await;
        }
        return Ok(());
    }

    let Some(update) = app.updater()?.check().await? else {
        return Ok(());
    };

    eprintln!("[Madar Updater] Installing update v{}...", update.version);
    update.download_and_install(|_, _| {}, || {}).await?;
    app.restart();
}

fn format_window_title(page_title: &str) -> String {
    let trimmed = page_title.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("madar")
        || trimmed.eq_ignore_ascii_case("madar erp")
    {
        "Madar".to_string()
    } else if trimmed.contains("Madar") {
        trimmed.to_string()
    } else {
        format!("Madar — {trimmed}")
    }
}

const NEW_WINDOW_JS: &str = r#"
(function () {
  if (window.__madarNewWinInstalled) return;
  window.__madarNewWinInstalled = true;

  function openInNewMadarWindow(rawUrl) {
    if (!rawUrl) return false;
    var trimmed = String(rawUrl).trim();
    if (!trimmed || trimmed === '#' || trimmed.indexOf('javascript:') === 0) return false;
    try {
      var abs = new URL(trimmed, window.location.href).href;
      if (abs.indexOf('http://') === 0 || abs.indexOf('https://') === 0) {
        var h = window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.madar_new_window;
        if (h) {
          h.postMessage(abs);
          return true;
        }
        window.location.assign('https://madar-open-window.invalid/?url=' + encodeURIComponent(abs));
        return true;
      }
    } catch (e) {}
    return false;
  }

  function shouldOpenNewWindowTarget(target) {
    if (!target) return false;
    var t = target.trim().toLowerCase();
    return t !== '' && t !== '_self' && t !== '_top' && t !== '_parent';
  }

  document.addEventListener('click', function (e) {
    if (e.defaultPrevented || e.button !== 0) return;
    var el = e.target && e.target.closest ? e.target.closest('a[href]') : null;
    if (!el || el.hasAttribute('download')) return;
    var target = el.getAttribute('target') || '';
    if (shouldOpenNewWindowTarget(target) || e.ctrlKey || e.metaKey || e.shiftKey) {
      if (openInNewMadarWindow(el.getAttribute('href'))) {
        e.preventDefault();
        e.stopPropagation();
      }
    }
  }, true);

  document.addEventListener('auxclick', function (e) {
    if (e.defaultPrevented || e.button !== 1) return;
    var el = e.target && e.target.closest ? e.target.closest('a[href]') : null;
    if (!el || el.hasAttribute('download')) return;
    if (openInNewMadarWindow(el.getAttribute('href'))) {
      e.preventDefault();
      e.stopPropagation();
    }
  }, true);

  var origOpen = window.open;
  window.open = function (url) {
    if (url && openInNewMadarWindow(url)) {
      return null;
    }
    return origOpen ? origOpen.apply(window, arguments) : null;
  };
})();
"#;

#[cfg(target_os = "linux")]
fn attach_linux_webview_handlers(wv_handle: &Webview, app: &tauri::AppHandle) {
    let app_for_policy = app.clone();
    let app_for_msg = app.clone();
    let _ = wv_handle.with_webview(move |platform_webview| {
        use webkit2gtk::gio::prelude::Cast;
        use webkit2gtk::{
            NavigationPolicyDecision, NavigationPolicyDecisionExt, PolicyDecisionExt,
            PolicyDecisionType, SettingsExt, URIRequestExt, UserContentManagerExt, WebViewExt,
        };

        let wv = platform_webview.inner();
        if let Some(settings) = wv.settings() {
            settings.set_javascript_can_open_windows_automatically(true);
            settings.set_enable_page_cache(false);
            settings.set_enable_developer_extras(false);
            settings.set_enable_offline_web_application_cache(false);

        }

        if let Some(ucm) = wv.user_content_manager() {
            let app_msg = app_for_msg.clone();
            ucm.register_script_message_handler("madar_new_window");
            ucm.connect_script_message_received(Some("madar_new_window"), move |_ucm, res| {
                if let Some(val) = res.js_value() {
                    let raw = val.to_string();
                    if let Ok(url) = raw.parse::<Url>() {
                        if matches!(url.scheme(), "http" | "https") {
                            let app_clone = app_msg.clone();
                            let _ = app_msg.run_on_main_thread(move || {
                                if let Err(err) = build_child_window(&app_clone, url) {
                                    eprintln!("[Madar] Failed to open new window: {err}");
                                }
                            });
                        }
                    }
                }
            });
        }

        wv.connect_decide_policy(move |_wv, decision, decision_type| {
            if decision_type != PolicyDecisionType::NewWindowAction {
                return false;
            }
            let Some(nav_decision) = decision.dynamic_cast_ref::<NavigationPolicyDecision>() else {
                return false;
            };
            let Some(action) = nav_decision.navigation_action() else {
                return false;
            };
            let Some(req) = action.request() else {
                return false;
            };
            let Some(uri) = req.uri() else {
                return false;
            };
            let Ok(url) = uri.as_str().parse::<Url>() else {
                return false;
            };
            if url.as_str() == "about:blank" {
                return false;
            }

            decision.ignore();
            if matches!(url.scheme(), "http" | "https") {
                let app_clone = app_for_policy.clone();
                let _ = app_for_policy.run_on_main_thread(move || {
                    if let Err(err) = build_child_window(&app_clone, url) {
                        eprintln!("[Madar] Failed to open new window: {err}");
                    }
                });
            } else {
                let _ = app_for_policy.opener().open_url(url.as_str(), None::<&str>);
            }
            true
        });
    });
}

/// Opens a child window. On Windows/macOS the build must not run inside the
/// event-loop callback (it deadlocks), so it is done from a worker thread.
fn spawn_child_window(app: &tauri::AppHandle, url: Url) {
    let app_clone = app.clone();
    #[cfg(target_os = "linux")]
    {
        let app_main = app.clone();
        let _ = app.run_on_main_thread(move || {
            if let Err(err) = build_child_window(&app_main, url) {
                eprintln!("[Madar] Failed to open child window: {err}");
            }
        });
        let _ = app_clone;
    }
    #[cfg(not(target_os = "linux"))]
    {
        std::thread::spawn(move || {
            if let Err(err) = build_child_window(&app_clone, url) {
                eprintln!("[Madar] Failed to open child window: {err}");
            }
        });
    }
}

fn build_child_window(app: &tauri::AppHandle, url: Url) -> tauri::Result<Window> {
    let seq = CHILD_WINDOW_SEQ.fetch_add(1, Ordering::SeqCst);
    let label = format!("madar-win-{seq}");
    let app_for_nav = app.clone();
    let app_for_new = app.clone();
    let app_for_dl = app.clone();

    let init_w = 1100.0;
    let init_h = 760.0;

    let win = WindowBuilder::new(app, &label)
        .title("Madar")
        .decorations(false)
        .resizable(true)
        .shadow(true)
        .inner_size(init_w, init_h)
        .min_inner_size(375.0, 600.0)
        .center()
        .build()?;

    let titlebar_builder = WebviewBuilder::new(
        titlebar_label(&label),
        WebviewUrl::App("index.html?view=titlebar".into()),
    );
    let _titlebar = win.add_child(
        titlebar_builder,
        LogicalPosition::new(0.0, 0.0),
        LogicalSize::new(init_w, TITLEBAR_HEIGHT),
    )?;

    let content_builder = WebviewBuilder::new(content_label(&label), WebviewUrl::External(url));

    #[cfg(target_os = "linux")]
    let content_builder = content_builder.initialization_script(&format!(
        "{}\n{}",
        linux_print::build_init_script(),
        NEW_WINDOW_JS
    ));

    #[cfg(not(target_os = "linux"))]
    let content_builder = content_builder.initialization_script(NEW_WINDOW_JS);

    let content_builder = content_builder
        .on_document_title_changed(|webview, title| {
            let formatted = format_window_title(&title);
            let parent = webview.window();
            let _ = parent.set_title(&formatted);
            push_title_to_titlebar(webview.app_handle(), parent.label(), &formatted);
        })
        .on_page_load(|webview, payload| {
            let loading = matches!(payload.event(), PageLoadEvent::Started);
            push_loading_to_titlebar(webview.app_handle(), webview.window().label(), loading);
        })
        .on_navigation(move |nav_url| {
            if let Some(target_url) = extract_new_window_sentinel(nav_url) {
                spawn_child_window(&app_for_nav, target_url);
                return false;
            }
            if is_internal_url(nav_url) {
                true
            } else if matches!(nav_url.scheme(), "http" | "https") {
                let app_clone = app_for_nav.clone();
                let url_clone = nav_url.clone();
                spawn_child_window(&app_clone, url_clone);
                false
            } else {
                let _ = app_for_nav.opener().open_url(nav_url.as_str(), None::<&str>);
                false
            }
        })
        .on_new_window(move |new_url, _new_features| {
            if new_url.as_str() == "about:blank" {
                return tauri::webview::NewWindowResponse::Allow;
            }
            if matches!(new_url.scheme(), "http" | "https") {
                let app_clone = app_for_new.clone();
                spawn_child_window(&app_clone, new_url);
            } else {
                let _ = app_for_new.opener().open_url(new_url.as_str(), None::<&str>);
            }
            tauri::webview::NewWindowResponse::Deny
        })
        .on_download(move |_webview, event| match event {
            DownloadEvent::Requested { url: _, destination } => {
                if let Ok(downloads_dir) = app_for_dl.path().download_dir() {
                    if let Some(file_name) = destination.file_name().map(|n| n.to_os_string()) {
                        *destination = downloads_dir.join(file_name);
                    } else {
                        *destination = downloads_dir.join("madar-file");
                    }
                }
                true
            }
            DownloadEvent::Finished {
                url: _,
                path: Some(path),
                success: true,
            } => {
                let _ = app_for_dl
                    .opener()
                    .open_path(path.to_string_lossy().as_ref(), None::<&str>);
                true
            }
            _ => true,
        });

    #[allow(unused_variables)]
    let content_webview = win.add_child(
        content_builder,
        LogicalPosition::new(0.0, TITLEBAR_HEIGHT),
        LogicalSize::new(init_w, (init_h - TITLEBAR_HEIGHT).max(100.0)),
    )?;

    #[cfg(target_os = "linux")]
    attach_linux_webview_handlers(&content_webview, app);

    layout_window_webviews(&win);
    let _ = win.show();
    let _ = win.set_focus();

    Ok(win)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Ok(url) = APP_URL.parse::<Url>() {
                spawn_child_window(app, url);
            }
        }))
        .manage(SplashState {
            main_loaded: AtomicBool::new(false),
            splash_ready: AtomicBool::new(false),
            handed_off: AtomicBool::new(false),
            load_seq: AtomicUsize::new(0),
            restore_maximized: AtomicBool::new(false),
        })
        .on_window_event(|window, event| {
            match event {
                WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                    layout_window_webviews(window);
                }
                _ => {}
            }
            if window.label() == "main" {
                match event {
                    WindowEvent::Resized(_)
                    | WindowEvent::Moved(_)
                    | WindowEvent::CloseRequested { .. } => {
                        save_window_state(window);
                    }
                    _ => {}
                }
            }
        })
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            check_connection,
            enter_app,
            close_splash,
            titlebar_get_title,
            titlebar_is_maximized,
            titlebar_minimize,
            titlebar_close,
            titlebar_toggle_maximize,
            titlebar_start_dragging,
            titlebar_go_back,
            titlebar_reload
        ])
        .setup(|app| {
            let update_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                if let Err(err) = check_for_updates(update_handle).await {
                    eprintln!("[Madar Updater] Update check failed: {err}");
                }
            });
            let start_url: Url = APP_URL.parse().expect("valid start URL");
            let app_handle = app.handle().clone();
            let app_handle_new_win = app.handle().clone();
            let app_handle_dl = app.handle().clone();
            let app_handle_load = app.handle().clone();

            WebviewWindowBuilder::new(app, "splash", WebviewUrl::App("index.html".into()))
                .title("Madar")
                .inner_size(440.0, 480.0)
                .resizable(false)
                .decorations(false)
                .always_on_top(true)
                .center()
                .build()?;

            let saved_state = load_window_state(app.handle());
            if let Some(ref st) = saved_state {
                app.state::<SplashState>()
                    .restore_maximized
                    .store(st.maximized, Ordering::SeqCst);
            }

            let (init_w, init_h) = if let Some(ref st) = saved_state {
                (st.width as f64, st.height as f64)
            } else {
                (1280.0, 820.0)
            };

            let mut main_builder = WindowBuilder::new(app, "main")
                .title("Madar")
                .decorations(false)
                .resizable(true)
                .shadow(true)
                .inner_size(init_w, init_h)
                .min_inner_size(375.0, 600.0)
                .visible(false);

            if let Some(st) = saved_state {
                if let (Some(x), Some(y)) = (st.x, st.y) {
                    main_builder = main_builder.position(x as f64, y as f64);
                } else {
                    main_builder = main_builder.center();
                }
            } else {
                main_builder = main_builder.center();
            }

            let main_window = main_builder.build()?;

            let titlebar_builder = WebviewBuilder::new(
                titlebar_label("main"),
                WebviewUrl::App("index.html?view=titlebar".into()),
            );
            let _main_titlebar = main_window.add_child(
                titlebar_builder,
                LogicalPosition::new(0.0, 0.0),
                LogicalSize::new(init_w, TITLEBAR_HEIGHT),
            )?;

            let content_builder =
                WebviewBuilder::new(content_label("main"), WebviewUrl::External(start_url))
                    .on_document_title_changed(|webview, title| {
                        let formatted = format_window_title(&title);
                        let parent = webview.window();
                        let _ = parent.set_title(&formatted);
                        push_title_to_titlebar(webview.app_handle(), parent.label(), &formatted);
                    })
                    .on_page_load(move |webview, payload| {
                        let state = app_handle_load.state::<SplashState>();
                        let win_label = webview.window().label().to_string();
                        match payload.event() {
                            PageLoadEvent::Started => {
                                push_loading_to_titlebar(webview.app_handle(), &win_label, true);
                                state.load_seq.fetch_add(1, Ordering::SeqCst);
                                state.main_loaded.store(false, Ordering::SeqCst);
                            }
                            PageLoadEvent::Finished => {
                                push_loading_to_titlebar(webview.app_handle(), &win_label, false);
                                let seq = state.load_seq.fetch_add(1, Ordering::SeqCst) + 1;
                                let app_for_settle = app_handle_load.clone();
                                tauri::async_runtime::spawn_blocking(move || {
                                    std::thread::sleep(Duration::from_millis(150));
                                    let s = app_for_settle.state::<SplashState>();
                                    if s.load_seq.load(Ordering::SeqCst) == seq {
                                        s.main_loaded.store(true, Ordering::SeqCst);
                                        try_handoff_to_main(&app_for_settle);
                                    }
                                });
                            }
                        }
                    });

            #[cfg(target_os = "linux")]
            let content_builder = content_builder.initialization_script(&format!(
                "{}\n{}",
                linux_print::build_init_script(),
                NEW_WINDOW_JS
            ));

            #[cfg(not(target_os = "linux"))]
            let content_builder = content_builder.initialization_script(NEW_WINDOW_JS);

            let content_builder = content_builder
                .on_navigation(move |url| {
                    if let Some(target_url) = extract_new_window_sentinel(url) {
                        spawn_child_window(&app_handle, target_url);
                        return false;
                    }
                    if is_internal_url(url) {
                        true
                    } else if matches!(url.scheme(), "http" | "https") {
                        let app_clone = app_handle.clone();
                        let url_clone = url.clone();
                        spawn_child_window(&app_clone, url_clone);
                        false
                    } else {
                        let _ = app_handle.opener().open_url(url.as_str(), None::<&str>);
                        false
                    }
                })
                .on_new_window(move |url, _features| {
                    if url.as_str() == "about:blank" {
                        return tauri::webview::NewWindowResponse::Allow;
                    }
                    if matches!(url.scheme(), "http" | "https") {
                        let app_clone = app_handle_new_win.clone();
                        spawn_child_window(&app_clone, url);
                    } else {
                        let _ = app_handle_new_win
                            .opener()
                            .open_url(url.as_str(), None::<&str>);
                    }
                    tauri::webview::NewWindowResponse::Deny
                })
                .on_download(move |_webview, event| {
                    match event {
                        DownloadEvent::Requested { url: _, destination } => {
                            if let Ok(downloads_dir) = app_handle_dl.path().download_dir() {
                                if let Some(file_name) = destination.file_name().map(|n| n.to_os_string()) {
                                    *destination = downloads_dir.join(file_name);
                                } else {
                                    *destination = downloads_dir.join("erpplan-file");
                                }
                            }
                            true
                        }
                        DownloadEvent::Finished {
                            url: _,
                            path: Some(path),
                            success: true,
                        } => {
                            let _ = app_handle_dl
                                .opener()
                                .open_path(path.to_string_lossy().as_ref(), None::<&str>);
                            true
                        }
                        _ => true,
                    }
                });

            #[allow(unused_variables)]
            let main_content = main_window.add_child(
                content_builder,
                LogicalPosition::new(0.0, TITLEBAR_HEIGHT),
                LogicalSize::new(init_w, (init_h - TITLEBAR_HEIGHT).max(100.0)),
            )?;

            layout_window_webviews(&main_window);

            #[cfg(target_os = "linux")]
            {
                let _ = main_window.set_minimizable(true);
                let _ = main_window.set_maximizable(true);
                let _ = main_window.set_resizable(true);
                attach_linux_webview_handlers(&main_content, app.handle());
                let app_handle_print = app.handle().clone();
                let _ = main_content.with_webview(move |platform_webview| {
                    use webkit2gtk::{UserContentManagerExt, WebViewExt};
                    let wv = platform_webview.inner();

                    if let Some(ucm) = wv.user_content_manager() {
                        let wv_for_msg = wv.clone();
                        let app_for_msg = app_handle_print.clone();
                        ucm.register_script_message_handler("erpplan_print");
                        ucm.connect_script_message_received(Some("erpplan_print"), move |_ucm, res| {
                            if let Some(val) = res.js_value() {
                                let payload = val.to_string();
                                let status_js = match linux_print::handle_message(&app_for_msg, &payload) {
                                    Ok(msg) => format!(
                                        "window.__tauriPrintStatus && window.__tauriPrintStatus(true, {});",
                                        serde_json::to_string(&msg).unwrap_or_else(|_| "\"تم\"".to_string())
                                    ),
                                    Err(err) => format!(
                                        "window.__tauriPrintStatus && window.__tauriPrintStatus(false, {});",
                                        serde_json::to_string(&err).unwrap_or_else(|_| "\"خطأ\"".to_string())
                                    ),
                                };
                                wv_for_msg.evaluate_javascript(
                                    &status_js,
                                    None,
                                    None,
                                    None::<&webkit2gtk::gio::Cancellable>,
                                    |_| {},
                                );
                            }
                        });
                    }

                    wv.connect_print(|wv, _print_op| {
                        wv.evaluate_javascript(
                            "window.__tauriCaptureAndPrint && window.__tauriCaptureAndPrint();",
                            None,
                            None,
                            None::<&webkit2gtk::gio::Cancellable>,
                            |res| {
                                if let Err(err) = res {
                                    eprintln!("[ErpPlan Print] JS eval failed: {err}");
                                }
                            },
                        );
                        true
                    });
                });
            }

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Madar application");
}
