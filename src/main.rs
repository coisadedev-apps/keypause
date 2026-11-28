#![windows_subsystem = "windows"]
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering::Relaxed};
use windows::Services::Store::StoreContext;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFamilyName;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Error, HSTRING, PCWSTR, PWSTR, Result, w};

const WM_TRAY: u32 = WM_APP + 1; // clique no ícone da bandeja
const WM_SYNC: u32 = WM_APP + 2; // o atalho mudou o estado
const ID_LOCK: usize = 1;
const ID_UNLOCK: usize = 2;
const ID_EXIT: usize = 3;
const ID_LOCK_MIN: usize = 100; // "Travar por N min" usa o ID 100 + N
const TIMER_UNLOCK: usize = 1;

static LOCKED: AtomicBool = AtomicBool::new(false);
static CTRL: AtomicBool = AtomicBool::new(false);
static ALT: AtomicBool = AtomicBool::new(false);
static WINDOW: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
// Hora de destravar em minutos desde a meia-noite; NO_TIMER = trava sem prazo.
static UNTIL: AtomicU32 = AtomicU32::new(NO_TIMER);
const NO_TIMER: u32 = u32::MAX;
// Mensagem que o Explorer manda ao (re)criar a barra de tarefas; o ID só existe em runtime.
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let kb = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let down = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        let vk = VIRTUAL_KEY(kb.vkCode as u16);
        let modifier = match vk {
            VK_LCONTROL | VK_RCONTROL | VK_CONTROL => { CTRL.store(down, Relaxed); true }
            VK_LMENU | VK_RMENU | VK_MENU => { ALT.store(down, Relaxed); true }
            _ => false,
        };

        // Ctrl+Alt+L alterna; passa mesmo travado porque é checado antes do bloqueio.
        if down && vk == VK_L && CTRL.load(Relaxed) && ALT.load(Relaxed) {
            LOCKED.store(!LOCKED.load(Relaxed), Relaxed);
            // Atualiza o ícone fora do hook: o Windows remove hooks que demoram para responder.
            let _ = unsafe { PostMessageW(Some(HWND(WINDOW.load(Relaxed))), WM_SYNC, WPARAM(0), LPARAM(0)) };
            return LRESULT(1);
        }

        // Soltar Ctrl/Alt sempre passa, senão o Windows fica com o modificador "preso".
        if LOCKED.load(Relaxed) && !(modifier && !down) {
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

// IDs de keypause.rc. Carrega no tamanho pequeno do sistema (fica nítido com DPI alto);
// LR_SHARED evita criar um ícone novo a cada troca de estado.
unsafe fn tray_icon(id: u16) -> HICON {
    unsafe {
        let size = |m| GetSystemMetrics(m);
        let instance = GetModuleHandleW(None).map(Into::into).ok();
        LoadImageW(instance, PCWSTR(id as usize as *const u16), IMAGE_ICON, size(SM_CXSMICON), size(SM_CYSMICON), LR_SHARED)
            .map(|h| HICON(h.0))
            .unwrap_or_default()
    }
}

unsafe fn tray(hwnd: HWND, action: NOTIFY_ICON_MESSAGE) -> bool {
    let locked = LOCKED.load(Relaxed);
    let icon = unsafe { tray_icon(if locked { 3 } else { 2 }) };
    let until = UNTIL.load(Relaxed);
    let tip = match (locked, until) {
        (false, _) => "KeyPause: teclado livre (Ctrl+Alt+L trava)".to_string(),
        (true, NO_TIMER) => "KeyPause: teclado travado (Ctrl+Alt+L destrava)".to_string(),
        (true, m) => format!("KeyPause: travado até {:02}:{:02} (Ctrl+Alt+L destrava)", m / 60, m % 60),
    };
    let mut nid = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
        uCallbackMessage: WM_TRAY,
        hIcon: icon,
        ..Default::default()
    };
    for (d, s) in nid.szTip.iter_mut().zip(tip.encode_utf16()) {
        *d = s;
    }
    unsafe { Shell_NotifyIconW(action, &nid) }.as_bool()
}

unsafe fn stop_timer(hwnd: HWND) {
    let _ = unsafe { KillTimer(Some(hwnd), TIMER_UNLOCK) };
    UNTIL.store(NO_TIMER, Relaxed);
}

unsafe fn menu(hwnd: HWND) {
    unsafe {
        let locked = LOCKED.load(Relaxed);
        let gray = |off: bool| if off { MF_GRAYED } else { MF_STRING };
        let Ok(m) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(m, gray(locked), ID_LOCK, w!("Travar"));
        let _ = AppendMenuW(m, gray(locked), ID_LOCK_MIN + 5, w!("Travar por 5 min"));
        let _ = AppendMenuW(m, gray(locked), ID_LOCK_MIN + 15, w!("Travar por 15 min"));
        let _ = AppendMenuW(m, gray(locked), ID_LOCK_MIN + 30, w!("Travar por 30 min"));
        let _ = AppendMenuW(m, gray(!locked), ID_UNLOCK, w!("Destravar"));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(m, MF_STRING, ID_EXIT, w!("Sair"));
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd); // sem isso o menu não fecha ao clicar fora
        let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY, pt.x, pt.y, None, hwnd, None).0 as usize;
        let _ = DestroyMenu(m);
        match cmd {
            ID_LOCK | ID_UNLOCK => {
                stop_timer(hwnd);
                LOCKED.store(cmd == ID_LOCK, Relaxed);
                let _ = tray(hwnd, NIM_MODIFY);
            }
            _ if cmd > ID_LOCK_MIN => {
                // Reagendar com o mesmo ID substitui um cronômetro anterior.
                let min = (cmd - ID_LOCK_MIN) as u32;
                SetTimer(Some(hwnd), TIMER_UNLOCK, min * 60_000, None);
                let now = GetLocalTime();
                UNTIL.store((now.wHour as u32 * 60 + now.wMinute as u32 + min) % (24 * 60), Relaxed);
                LOCKED.store(true, Relaxed);
                let _ = tray(hwnd, NIM_MODIFY);
            }
            ID_EXIT => {
                let _ = tray(hwnd, NIM_DELETE);
                PostQuitMessage(0);
            }
            _ => {}
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            // Ctrl+Alt+L cancela o cronômetro, senão ele destravaria uma trava posterior.
            WM_SYNC => {
                stop_timer(hwnd);
                let _ = tray(hwnd, NIM_MODIFY);
            }
            WM_TIMER if wparam.0 == TIMER_UNLOCK => {
                stop_timer(hwnd);
                LOCKED.store(false, Relaxed);
                let _ = tray(hwnd, NIM_MODIFY);
            }
            // Explorer reiniciou: o ícone antigo sumiu junto, então adiciona de novo.
            _ if msg == TASKBAR_CREATED.load(Relaxed) => {
                let _ = tray(hwnd, NIM_ADD);
            }
            WM_TRAY if matches!(lparam.0 as u32, WM_LBUTTONUP | WM_RBUTTONUP) => menu(hwnd),
            _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
    LRESULT(0)
}

// Devolve o nome da família do pacote se o teste da Store expirou.
// Fora de pacote (build do GitHub) não há licença: código aberto é a versão completa.
// ponytail: falha na consulta dentro do pacote também libera, para não punir quem comprou.
unsafe fn trial_expired() -> Option<String> {
    let mut buf = [0u16; 256];
    let mut len = buf.len() as u32;
    if unsafe { GetCurrentPackageFamilyName(&mut len, Some(PWSTR(buf.as_mut_ptr()))) } != ERROR_SUCCESS {
        return None;
    }
    let license = StoreContext::GetDefault().ok()?.GetAppLicenseAsync().ok()?.join().ok()?;
    // SkuStoreId vazio = pacote instalado fora da Store (sideload): roda como versão completa.
    let from_store = !license.SkuStoreId().ok()?.is_empty();
    let expired = from_store && license.IsTrial().ok()? && !license.IsActive().ok()?;
    expired.then(|| String::from_utf16_lossy(&buf[..len as usize - 1])) // len inclui o \0
}

fn main() {
    if let Err(e) = unsafe { run() } {
        // Sem console, a MessageBox é o único jeito de avisar o usuário.
        let text = HSTRING::from(format!("O KeyPause não conseguiu iniciar.\n\n{}", e.message()));
        unsafe { MessageBoxW(None, &text, w!("KeyPause"), MB_ICONERROR) };
        std::process::exit(1);
    }
}

unsafe fn run() -> Result<()> {
    unsafe {
        if let Some(pfn) = trial_expired() {
            let text = w!("O período de teste do KeyPause terminou.\n\nA Microsoft Store vai abrir para você comprar a versão completa.");
            MessageBoxW(None, text, w!("KeyPause"), MB_ICONINFORMATION);
            let url = HSTRING::from(format!("ms-windows-store://pdp/?PFN={pfn}"));
            ShellExecuteW(None, w!("open"), &url, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
            return Ok(()); // sai sem instalar o hook: o teclado nunca é travado
        }
        TASKBAR_CREATED.store(RegisterWindowMessageW(w!("TaskbarCreated")), Relaxed);
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = w!("KeyPause");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance,
            lpszClassName: class,
            ..Default::default()
        });
        // Janela invisível só para receber os cliques da bandeja.
        let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), class, class, WINDOW_STYLE(0), 0, 0, 0, 0, None, None, Some(instance), None)?;
        WINDOW.store(hwnd.0, Relaxed);

        // Hook antes do ícone: se o hook falhar, não sobra ícone fantasma na bandeja.
        let _hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0)?;
        // ponytail: se um dia iniciar com o Windows, o Explorer pode ainda não estar pronto
        // e isso falharia; aí trocar o erro por esperar o TaskbarCreated.
        if !tray(hwnd, NIM_ADD) {
            return Err(Error::new(E_FAIL, "Não foi possível criar o ícone na bandeja do sistema."));
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}
