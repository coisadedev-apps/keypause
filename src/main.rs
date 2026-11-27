// ponytail: console fica visível por enquanto (fechar = sair). Vira windows_subsystem quando a bandeja existir.
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

static LOCKED: AtomicBool = AtomicBool::new(false);
static CTRL: AtomicBool = AtomicBool::new(false);
static ALT: AtomicBool = AtomicBool::new(false);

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
            let now = !LOCKED.load(Relaxed);
            LOCKED.store(now, Relaxed);
            println!("{}", if now { "Travado" } else { "Destravado" });
            return LRESULT(1);
        }

        // Soltar Ctrl/Alt sempre passa, senão o Windows fica com o modificador "preso".
        if LOCKED.load(Relaxed) && !(modifier && !down) {
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn main() -> windows::core::Result<()> {
    unsafe {
        let _hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0)?;
        println!("KeyPause rodando. Ctrl+Alt+L trava/destrava. Feche esta janela para sair.");
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}
