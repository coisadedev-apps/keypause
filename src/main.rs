#![windows_subsystem = "windows"]
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU8, AtomicU32, Ordering::Relaxed};
use windows::Services::Store::StoreContext;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFamilyName;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, Error, HRESULT, HSTRING, PCWSTR, PWSTR, Result, w};

const WM_TRAY: u32 = WM_APP + 1; // clique no ícone da bandeja
const WM_SYNC: u32 = WM_APP + 2; // o atalho mudou o estado
const WM_SHOW_RUNNING: u32 = WM_APP + 3; // outra cópia do .exe foi aberta
const WM_SHOW_HINT: u32 = WM_APP + 4; // um hook bloqueou algo: mostrar o aviso no canto
const ID_UNLOCK: usize = 2;
const ID_EXIT: usize = 3;
const ID_HELP: usize = 4;
// "Travar" no menu: ID = 1000 * alvo + minutos (alvo 1 teclado, 2 mouse, 3 tudo; 0 min = sem prazo).
const ID_LOCK_BASE: usize = 1000;
const TIMER_UNLOCK: usize = 1;
const TIMER_HINT: usize = 2;

// O que está travado, em bits.
const KB: u8 = 1;
const MOUSE: u8 = 2;
static LOCK: AtomicU8 = AtomicU8::new(0);
static CTRL: AtomicBool = AtomicBool::new(false);
static ALT: AtomicBool = AtomicBool::new(false);
static WINDOW: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
// Hora de destravar em minutos desde a meia-noite; NO_TIMER = trava sem prazo.
static UNTIL: AtomicU32 = AtomicU32::new(NO_TIMER);
const NO_TIMER: u32 = u32::MAX;
// Mensagem que o Explorer manda ao (re)criar a barra de tarefas; o ID só existe em runtime.
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
// Evita duas janelas de boas-vindas/ajuda abertas ao mesmo tempo.
static WELCOME_OPEN: AtomicBool = AtomicBool::new(false);
// Aviso no canto ("Mouse travado pelo KeyPause"). HINT_ON evita postar uma mensagem a cada
// evento bloqueado: só a primeira posta, até o aviso sumir.
static HINT: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static HINT_ON: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let kb = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let down = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        let vk = VIRTUAL_KEY(kb.vkCode as u16);
        let modifier = match vk {
            VK_LCONTROL | VK_RCONTROL | VK_CONTROL => { CTRL.store(down, Relaxed); true }
            VK_LMENU | VK_RMENU | VK_MENU => { ALT.store(down, Relaxed); true }
            _ => false,
        };

        // Ctrl+Alt+L: com algo travado destrava tudo (é a saída com o mouse travado); com nada
        // travado, trava só o teclado. Passa mesmo travado porque é checado antes do bloqueio.
        if down && vk == VK_L && CTRL.load(Relaxed) && ALT.load(Relaxed) {
            LOCK.store(if LOCK.load(Relaxed) != 0 { 0 } else { KB }, Relaxed);
            // Atualiza o ícone fora do hook: o Windows remove hooks que demoram para responder.
            let _ = unsafe { PostMessageW(Some(HWND(WINDOW.load(Relaxed))), WM_SYNC, WPARAM(0), LPARAM(0)) };
            return LRESULT(1);
        }

        // Soltar Ctrl/Alt sempre passa, senão o Windows fica com o modificador "preso".
        if LOCK.load(Relaxed) & KB != 0 && !(modifier && !down) {
            request_hint();
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn request_hint() {
    if !HINT_ON.swap(true, Relaxed) {
        let _ = unsafe { PostMessageW(Some(HWND(WINDOW.load(Relaxed))), WM_SHOW_HINT, WPARAM(0), LPARAM(0)) };
    }
}

// Cobre mouse com fio, sem fio, Bluetooth e touchpad (tela de toque não passa por aqui).
unsafe extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && LOCK.load(Relaxed) & MOUSE != 0 {
        request_hint();
        return LRESULT(1);
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

// IDs de keypause.rc. Carrega no tamanho do sistema (fica nítido com DPI alto): pequeno
// para a bandeja, normal para janelas. LR_SHARED evita criar um ícone novo a cada troca.
unsafe fn load_icon(id: u16, small: bool) -> HICON {
    unsafe {
        let (cx, cy) = if small { (SM_CXSMICON, SM_CYSMICON) } else { (SM_CXICON, SM_CYICON) };
        let instance = GetModuleHandleW(None).map(Into::into).ok();
        LoadImageW(instance, PCWSTR(id as usize as *const u16), IMAGE_ICON, GetSystemMetrics(cx), GetSystemMetrics(cy), LR_SHARED)
            .map(|h| HICON(h.0))
            .unwrap_or_default()
    }
}

unsafe fn tray(hwnd: HWND, action: NOTIFY_ICON_MESSAGE) -> bool {
    let locked = LOCK.load(Relaxed) != 0;
    let icon = unsafe { load_icon(if locked { 3 } else { 2 }, true) };
    // O maior texto tem ~70 caracteres, abaixo do limite de 127 do szTip.
    let t = texts();
    let mut tip = t.tip[LOCK.load(Relaxed) as usize].to_string();
    if locked {
        let m = UNTIL.load(Relaxed);
        if m != NO_TIMER {
            tip += &format!("{}{:02}:{:02}", t.tip_until, m / 60, m % 60);
        }
        tip += t.tip_unlock;
    }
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

// DPI do sistema (o app declara PerMonitorV2, então não vem esticado).
unsafe fn dpi() -> i32 {
    unsafe {
        let dc = GetDC(None);
        let d = GetDeviceCaps(Some(dc), LOGPIXELSY);
        ReleaseDC(None, dc);
        d
    }
}

unsafe extern "system" fn hint_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if msg != WM_PAINT {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let mut text: Vec<u16> = texts().hint[LOCK.load(Relaxed) as usize].encode_utf16().collect();
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);
        let font = CreateFontW(-15 * dpi() / 96, 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
        let old = SelectObject(hdc, font.into());
        SetTextColor(hdc, COLORREF(0xFFFFFF));
        SetBkMode(hdc, TRANSPARENT);
        // Centraliza na vertical: mede o texto e desloca o topo.
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let mut calc = rc;
        DrawTextW(hdc, &mut text, &mut calc, DT_CENTER | DT_CALCRECT);
        rc.top += (rc.bottom - rc.top - (calc.bottom - calc.top)) / 2;
        DrawTextW(hdc, &mut text, &mut rc, DT_CENTER);
        SelectObject(hdc, old);
        let _ = DeleteObject(font.into());
        let _ = EndPaint(hwnd, &ps);
        LRESULT(0)
    }
}

// Mostra o aviso no canto inferior direito da área de trabalho por 3 s, sem tirar o foco.
unsafe fn show_hint(hwnd: HWND) {
    if LOCK.load(Relaxed) == 0 {
        // Destravou entre o hook postar e esta mensagem chegar.
        HINT_ON.store(false, Relaxed);
        return;
    }
    unsafe {
        let hint = HWND(HINT.load(Relaxed));
        let d = dpi();
        let (w, h, margin) = (340 * d / 96, 64 * d / 96, 16 * d / 96);
        let mut area = RECT::default();
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut area as *mut RECT as *mut c_void), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        let _ = SetWindowPos(hint, Some(HWND_TOPMOST), area.right - w - margin, area.bottom - h - margin, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let _ = InvalidateRect(Some(hint), None, true); // o texto depende do que está travado
        SetTimer(Some(hwnd), TIMER_HINT, 3000, None);
    }
}

unsafe fn hide_hint(hwnd: HWND) {
    unsafe {
        let _ = KillTimer(Some(hwnd), TIMER_HINT);
        let _ = ShowWindow(HWND(HINT.load(Relaxed)), SW_HIDE);
    }
    HINT_ON.store(false, Relaxed);
}

unsafe fn menu(hwnd: HWND) {
    unsafe {
        let locked = LOCK.load(Relaxed) != 0;
        let gray = |off: bool| if off { MF_GRAYED } else { MF_STRING };
        let Ok(m) = CreatePopupMenu() else { return };
        // Os submenus pertencem a m: o DestroyMenu(m) lá embaixo apaga eles também.
        let t = texts();
        let h = |text: &str| HSTRING::from(text);
        for (target, name) in [1, 2, 3].into_iter().zip(t.menu_lock) {
            let Ok(sub) = CreatePopupMenu() else { continue };
            for (min, label) in [0, 5, 15, 30].into_iter().zip(t.menu_times) {
                let _ = AppendMenuW(sub, MF_STRING, ID_LOCK_BASE * target + min, &h(label));
            }
            let _ = AppendMenuW(m, MF_POPUP | gray(locked), sub.0 as usize, &h(name));
        }
        let _ = AppendMenuW(m, gray(!locked), ID_UNLOCK, &h(t.menu_unlock));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(m, MF_STRING, ID_HELP, &h(t.menu_help));
        let _ = AppendMenuW(m, MF_STRING, ID_EXIT, &h(t.menu_exit));
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd); // sem isso o menu não fecha ao clicar fora
        let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY, pt.x, pt.y, None, hwnd, None).0 as usize;
        let _ = DestroyMenu(m);
        match cmd {
            ID_UNLOCK => {
                stop_timer(hwnd);
                LOCK.store(0, Relaxed);
                hide_hint(hwnd);
                let _ = tray(hwnd, NIM_MODIFY);
            }
            _ if cmd >= ID_LOCK_BASE => {
                let bits = match cmd / ID_LOCK_BASE {
                    1 => KB,
                    2 => MOUSE,
                    _ => KB | MOUSE,
                };
                let min = (cmd % ID_LOCK_BASE) as u32;
                stop_timer(hwnd);
                if min > 0 {
                    SetTimer(Some(hwnd), TIMER_UNLOCK, min * 60_000, None);
                    let now = GetLocalTime();
                    UNTIL.store((now.wHour as u32 * 60 + now.wMinute as u32 + min) % (24 * 60), Relaxed);
                }
                LOCK.store(bits, Relaxed);
                let _ = tray(hwnd, NIM_MODIFY);
            }
            ID_HELP => welcome(false),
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
                hide_hint(hwnd);
                let _ = tray(hwnd, NIM_MODIFY);
            }
            WM_TIMER if wparam.0 == TIMER_UNLOCK => {
                stop_timer(hwnd);
                LOCK.store(0, Relaxed);
                hide_hint(hwnd);
                let _ = tray(hwnd, NIM_MODIFY);
            }
            WM_SHOW_HINT => show_hint(hwnd),
            WM_TIMER if wparam.0 == TIMER_HINT => hide_hint(hwnd),
            // Explorer reiniciou: o ícone antigo sumiu junto, então adiciona de novo.
            _ if msg == TASKBAR_CREATED.load(Relaxed) => {
                let _ = tray(hwnd, NIM_ADD);
            }
            WM_SHOW_RUNNING => balloon(hwnd),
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

// Todos os textos visíveis, em português e inglês (Claude outputs/boas-vindas-e-melhorias.md
// e versao-1.1.md). As listas de 4 são indexadas pelo LOCK: livre, teclado, mouse, tudo.
struct Texts {
    // Janela de boas-vindas / "Ajuda e sobre".
    title: &'static str,
    content: &'static str,
    check: &'static str,
    button: &'static str,
    footer: &'static str,
    // Balão de abertura.
    balloon_title: &'static str,
    balloon_text: &'static str,
    // Menu da bandeja.
    menu_lock: [&'static str; 3], // teclado, mouse, tudo
    menu_times: [&'static str; 4], // agora, 5, 15, 30 min
    menu_unlock: &'static str,
    menu_help: &'static str,
    menu_exit: &'static str,
    // Tooltip: "{tip[LOCK]}{tip_until}HH:MM{tip_unlock}" (hora e final só quando travado).
    tip: [&'static str; 4],
    tip_until: &'static str,
    tip_unlock: &'static str,
    // Aviso no canto (índice 0 nunca aparece).
    hint: [&'static str; 4],
    // Mensagens.
    trial_ended: &'static str,
    tray_error: &'static str,
    start_error: &'static str,
}

const PT: Texts = Texts {
    title: "Bem-vindo ao KeyPause",
    content: "Criado por Igor Giamoniano\n\n\
        Obrigado por escolher o KeyPause! Esta janela aparece na primeira vez que você abre o app, para mostrar como ele funciona.\n\n\
        1. O KeyPause roda em segundo plano. O ícone dele fica na bandeja, ao lado do relógio (se não aparecer, clique na setinha ^ ao lado do relógio).\n\
        2. Clique no ícone e escolha o que travar (o teclado, o mouse ou os dois), na hora ou por alguns minutos.\n\
        3. Ctrl+Alt+L trava o teclado e destrava tudo a qualquer momento, mesmo com o mouse travado.\n\n\
        Pronto, é só isso!",
    check: "Não mostrar novamente",
    button: "Entendi",
    footer: "Dúvidas ou encontrou um bug? Escreva para <a href=\"mailto:igorgphotoarte@gmail.com\">igorgphotoarte@gmail.com</a>. \
        O KeyPause é open source, então issues são sempre bem-vindas no \
        <a href=\"https://github.com/coisadedev-apps/keypause\">GitHub</a>.",
    balloon_title: "KeyPause está rodando",
    balloon_text: "Estou aqui, ao lado do relógio. Clique no ícone para travar.",
    menu_lock: ["Travar teclado", "Travar mouse", "Travar tudo"],
    menu_times: ["Agora", "Por 5 min", "Por 15 min", "Por 30 min"],
    menu_unlock: "Destravar tudo",
    menu_help: "Ajuda e sobre",
    menu_exit: "Sair",
    tip: [
        "KeyPause: livre (Ctrl+Alt+L trava o teclado)",
        "KeyPause: teclado travado",
        "KeyPause: mouse travado",
        "KeyPause: teclado e mouse travados",
    ],
    tip_until: " até ",
    tip_unlock: " (Ctrl+Alt+L destrava)",
    hint: [
        "",
        "Teclado travado pelo KeyPause\nCtrl+Alt+L destrava",
        "Mouse travado pelo KeyPause\nCtrl+Alt+L destrava",
        "Teclado e mouse travados pelo KeyPause\nCtrl+Alt+L destrava",
    ],
    trial_ended: "O período de teste do KeyPause terminou.\n\nA Microsoft Store vai abrir para você comprar a versão completa.",
    tray_error: "Não foi possível criar o ícone na bandeja do sistema.",
    start_error: "O KeyPause não conseguiu iniciar.",
};

const EN: Texts = Texts {
    title: "Welcome to KeyPause",
    content: "Created by Igor Giamoniano\n\n\
        Thanks for choosing KeyPause! This window shows up the first time you open the app, to show you how it works.\n\n\
        1. KeyPause runs in the background. Its icon sits in the system tray, next to the clock (if you don't see it, click the ^ arrow next to the clock).\n\
        2. Click the icon and choose what to lock (the keyboard, the mouse or both), right away or for a few minutes.\n\
        3. Ctrl+Alt+L locks the keyboard and unlocks everything at any time, even with the mouse locked.\n\n\
        That's it!",
    check: "Don't show this again",
    button: "Got it",
    footer: "Questions or found a bug? Email <a href=\"mailto:igorgphotoarte@gmail.com\">igorgphotoarte@gmail.com</a>. \
        KeyPause is open source, so issues are always welcome on \
        <a href=\"https://github.com/coisadedev-apps/keypause\">GitHub</a>.",
    balloon_title: "KeyPause is running",
    balloon_text: "I'm here, next to the clock. Click the icon to lock.",
    menu_lock: ["Lock keyboard", "Lock mouse", "Lock everything"],
    menu_times: ["Now", "For 5 min", "For 15 min", "For 30 min"],
    menu_unlock: "Unlock everything",
    menu_help: "Help and about",
    menu_exit: "Exit",
    tip: [
        "KeyPause: free (Ctrl+Alt+L locks the keyboard)",
        "KeyPause: keyboard locked",
        "KeyPause: mouse locked",
        "KeyPause: keyboard and mouse locked",
    ],
    tip_until: " until ",
    tip_unlock: " (Ctrl+Alt+L unlocks)",
    hint: [
        "",
        "Keyboard locked by KeyPause\nCtrl+Alt+L unlocks",
        "Mouse locked by KeyPause\nCtrl+Alt+L unlocks",
        "Keyboard and mouse locked by KeyPause\nCtrl+Alt+L unlocks",
    ],
    trial_ended: "Your KeyPause trial has ended.\n\nThe Microsoft Store will open so you can buy the full version.",
    tray_error: "Couldn't create the icon in the system tray.",
    start_error: "KeyPause couldn't start.",
};

const REG_KEY: PCWSTR = w!(r"Software\Coisa de Dev Apps\KeyPause");

// Português (idioma primário 0x16) se a interface do Windows estiver em português.
fn portuguese() -> bool {
    (unsafe { GetUserDefaultUILanguage() } & 0x3ff) == 0x16
}

fn texts() -> &'static Texts {
    if portuguese() { &PT } else { &EN }
}

// Avisa que o app abriu quando a janela de boas-vindas está desligada. Chamado só na
// inicialização, nunca no TaskbarCreated (reiniciar o Explorer não deve repetir o aviso).
unsafe fn balloon(hwnd: HWND) {
    let t = texts();
    let mut nid = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_INFO,
        dwInfoFlags: NIIF_USER | NIIF_LARGE_ICON,
        hBalloonIcon: unsafe { load_icon(1, false) },
        ..Default::default()
    };
    for (d, s) in nid.szInfoTitle.iter_mut().zip(t.balloon_title.encode_utf16()) {
        *d = s;
    }
    for (d, s) in nid.szInfo.iter_mut().zip(t.balloon_text.encode_utf16()) {
        *d = s;
    }
    let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) };
}

unsafe fn welcome_hidden() -> bool {
    let (mut value, mut size) = (0u32, 4u32);
    let data = Some(&mut value as *mut u32 as *mut c_void);
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, REG_KEY, w!("HideWelcome"), RRF_RT_REG_DWORD, None, data, Some(&mut size)) };
    r == ERROR_SUCCESS && value != 0
}

unsafe extern "system" fn welcome_callback(_: HWND, msg: TASKDIALOG_NOTIFICATIONS, _: WPARAM, lparam: LPARAM, _: isize) -> HRESULT {
    if msg == TDN_HYPERLINK_CLICKED {
        // lparam aponta para o href do link clicado.
        let _ = unsafe { ShellExecuteW(None, w!("open"), PCWSTR(lparam.0 as *const u16), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    }
    S_OK
}

// Modal e sem fechamento automático. Roda o próprio laço de mensagens nesta thread, que
// também despacha o hook e a bandeja: Ctrl+Alt+L e o menu seguem funcionando com ela aberta.
// Se falhar, o app segue normalmente. first_run = false (menu "Ajuda e sobre") tira a caixa
// "Não mostrar novamente" e não mexe no registro.
unsafe fn welcome(first_run: bool) {
    if WELCOME_OPEN.swap(true, Relaxed) {
        return; // já aberta
    }
    unsafe {
        let t = texts();
        let s = |text: &str| HSTRING::from(text);
        let (title, content, check, button, footer) = (s(t.title), s(t.content), s(t.check), s(t.button), s(t.footer));
        let header = HSTRING::from(format!("KeyPause {}", env!("CARGO_PKG_VERSION")));
        let buttons = [TASKDIALOG_BUTTON { nButtonID: IDOK.0, pszButtonText: PCWSTR(button.as_ptr()) }];
        let config = TASKDIALOGCONFIG {
            cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
            // TDF_ALLOW_DIALOG_CANCELLATION mantém o X e o Esc funcionando com botão próprio.
            dwFlags: TDF_USE_HICON_MAIN | TDF_ENABLE_HYPERLINKS | TDF_ALLOW_DIALOG_CANCELLATION,
            pszWindowTitle: PCWSTR(title.as_ptr()),
            Anonymous1: TASKDIALOGCONFIG_0 { hMainIcon: load_icon(1, false) },
            pszMainInstruction: PCWSTR(header.as_ptr()),
            pszContent: PCWSTR(content.as_ptr()),
            cButtons: buttons.len() as u32,
            pButtons: buttons.as_ptr(),
            pszVerificationText: if first_run { PCWSTR(check.as_ptr()) } else { PCWSTR::null() },
            pszFooter: PCWSTR(footer.as_ptr()),
            pfCallback: Some(welcome_callback),
            ..Default::default()
        };
        let mut hide = BOOL(0);
        if TaskDialogIndirect(&config, None, None, Some(&mut hide)).is_ok() && first_run && hide.as_bool() {
            let one = 1u32;
            let data = Some(&one as *const u32 as *const c_void);
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, REG_KEY, w!("HideWelcome"), REG_DWORD.0, data, 4);
        }
    }
    WELCOME_OPEN.store(false, Relaxed);
}

fn main() {
    if let Err(e) = unsafe { run() } {
        // Sem console, a MessageBox é o único jeito de avisar o usuário.
        let text = HSTRING::from(format!("{}\n\n{}", texts().start_error, e.message()));
        unsafe { MessageBoxW(None, &text, w!("KeyPause"), MB_ICONERROR) };
        std::process::exit(1);
    }
}

unsafe fn run() -> Result<()> {
    unsafe {
        // Já tem um KeyPause aberto? Pede para ele mostrar o balão e sai sem hook nem ícone.
        // ponytail: sem mutex; abrir duas vezes no mesmo milissegundo ainda cria duas cópias.
        if let Ok(other) = FindWindowW(w!("KeyPause"), PCWSTR::null()) {
            let _ = PostMessageW(Some(other), WM_SHOW_RUNNING, WPARAM(0), LPARAM(0));
            return Ok(());
        }
        if let Some(pfn) = trial_expired() {
            MessageBoxW(None, &HSTRING::from(texts().trial_ended), w!("KeyPause"), MB_ICONINFORMATION);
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

        // Janela do aviso: classe própria (o FindWindowW da instância única procura "KeyPause"),
        // por cima de tudo, fora da barra de tarefas, sem pegar foco e com cliques atravessando.
        // Se falhar, o app segue sem o aviso.
        let hint_class = w!("KeyPauseHint");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(hint_proc),
            hInstance: instance,
            lpszClassName: hint_class,
            hbrBackground: CreateSolidBrush(COLORREF(0x202020)),
            ..Default::default()
        });
        let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
        if let Ok(hint) = CreateWindowExW(ex, hint_class, PCWSTR::null(), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance), None) {
            let _ = SetLayeredWindowAttributes(hint, COLORREF(0), 230, LWA_ALPHA);
            HINT.store(hint.0, Relaxed);
        }

        // Hook antes do ícone: se o hook falhar, não sobra ícone fantasma na bandeja.
        let _keyboard_hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), None, 0)?;
        let _mouse_hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), None, 0)?;
        // ponytail: se um dia iniciar com o Windows, o Explorer pode ainda não estar pronto
        // e isso falharia; aí trocar o erro por esperar o TaskbarCreated.
        if !tray(hwnd, NIM_ADD) {
            return Err(Error::new(E_FAIL, texts().tray_error));
        }
        if welcome_hidden() {
            balloon(hwnd);
        } else {
            welcome(true);
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}
