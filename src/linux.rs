// KeyPause para Linux. Trava com EVIOCGRAB: o kernel passa a entregar os eventos só para
// o KeyPause, então funciona no Wayland e no X11 sem depender do compositor.
// Nesta etapa só existe o Ctrl+Alt+L; bandeja, menu e cronômetro vêm depois.
// O app nunca guarda nem imprime teclas: só olha Ctrl, Alt e L.
use evdev::{AbsoluteAxisCode, Device, EventSummary, KeyCode, PropType, RelativeAxisCode};
use std::os::fd::{AsRawFd, RawFd};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
use std::time::Duration;
use std::{fs, io, process, thread};

// O que está travado, em bits (igual ao win.rs).
const KB: u8 = 1;
const MOUSE: u8 = 2;
static LOCK: AtomicU8 = AtomicU8::new(0);
static CTRL: AtomicBool = AtomicBool::new(false);
static ALT: AtomicBool = AtomicBool::new(false);

// Dispositivos em uso. O fd pertence à thread de leitura; ela só fecha o fd (solta o Device)
// depois de sair desta lista, então apply() nunca usa um fd já fechado.
struct Slot {
    fd: RawFd,
    bits: u8,
    grabbed: bool,
}
static DEVICES: Mutex<Vec<Slot>> = Mutex::new(Vec::new());

// ioctls do evdev (linux/input.h): _IOC(dir, 'E', nr, size) = dir << 30 | size << 16 | 'E' << 8 | nr.
const KEY_BYTES: usize = 0x300 / 8; // bitmap de teclas: KEY_MAX = 0x2ff
const EVIOCGRAB: libc::c_ulong = 1 << 30 | 4 << 16 | 0x45 << 8 | 0x90; // _IOW('E', 0x90, int)
const EVIOCGKEY: libc::c_ulong = 2 << 30 | (KEY_BYTES as libc::c_ulong) << 16 | 0x45 << 8 | 0x18; // _IOR('E', 0x18, len)

const UDEV_HINT: &str = "Sem permissão para ler o teclado. Instale a regra udev do KeyPause:\n  \
    sudo cp packaging/linux/70-keypause.rules /etc/udev/rules.d/ && sudo udevadm control --reload && \
    sudo udevadm trigger --subsystem-match=input";

// Teclado: tem A, L e Ctrl (deixa de fora botão de energia, volume, webcam).
// Mouse: botão esquerdo e eixo X, sem ser tela de toque (DIRECT), igual ao Windows.
fn kind(dev: &Device) -> u8 {
    let has = |k| dev.supported_keys().is_some_and(|s| s.contains(k));
    let rel = dev.supported_relative_axes().is_some_and(|a| a.contains(RelativeAxisCode::REL_X));
    let abs = dev.supported_absolute_axes().is_some_and(|a| a.contains(AbsoluteAxisCode::ABS_X));
    let mut bits = 0;
    if has(KeyCode::KEY_A) && has(KeyCode::KEY_L) && has(KeyCode::KEY_LEFTCTRL) {
        bits |= KB;
    }
    if has(KeyCode::BTN_LEFT) && (rel || abs) && !dev.properties().contains(PropType::DIRECT) {
        bits |= MOUSE;
    }
    bits
}

// Alguma tecla ou botão ainda apertado neste dispositivo? (estado do kernel, não precisa ler)
fn pressed(fd: RawFd) -> bool {
    let mut keys = [0u8; KEY_BYTES];
    let r = unsafe { libc::ioctl(fd, EVIOCGKEY, keys.as_mut_ptr()) };
    r >= 0 && keys.iter().any(|&b| b != 0)
}

fn set_grab(fd: RawFd, on: bool) -> bool {
    let ok = unsafe { libc::ioctl(fd, EVIOCGRAB, on as libc::c_int) } == 0;
    if !ok {
        eprintln!("EVIOCGRAB({on}) falhou: {}", io::Error::last_os_error());
    }
    ok
}

// Pega ou solta cada dispositivo conforme LOCK. Antes de pegar, espera soltar tudo (até 2 s):
// se o grab acontece com Ctrl e Alt ainda apertados (Ctrl+Alt+L), o compositor nunca vê eles
// soltarem e fica com Ctrl+Alt "preso". Soltar é na hora.
fn apply() {
    let lock = LOCK.load(Relaxed);
    let mut devices = DEVICES.lock().unwrap();
    for d in devices.iter_mut() {
        let want = lock & d.bits != 0;
        if want == d.grabbed {
            continue;
        }
        if want {
            for _ in 0..100 {
                if !pressed(d.fd) {
                    break;
                }
                thread::sleep(Duration::from_millis(20));
            }
        }
        if set_grab(d.fd, want) {
            d.grabbed = want;
        }
    }
}

// Ctrl+Alt+L: com algo travado destrava tudo; com nada travado, trava só o teclado.
fn toggle() {
    let lock = if LOCK.load(Relaxed) != 0 { 0 } else { KB };
    LOCK.store(lock, Relaxed);
    eprintln!("{}", if lock == 0 { "Destravado" } else { "Teclado travado" });
    apply();
}

// Uma thread por dispositivo. Mesmo com grab, os eventos continuam chegando aqui (o grab é
// deste fd), por isso o Ctrl+Alt+L funciona travado.
fn read(mut dev: Device, fd: RawFd, bits: u8) {
    while let Ok(events) = dev.fetch_events() {
        if bits & KB == 0 {
            continue;
        }
        for ev in events {
            if let EventSummary::Key(_, code, value) = ev.destructure() {
                let down = value != 0; // 1 = apertou, 2 = repetição, 0 = soltou
                match code {
                    KeyCode::KEY_LEFTCTRL | KeyCode::KEY_RIGHTCTRL => CTRL.store(down, Relaxed),
                    KeyCode::KEY_LEFTALT | KeyCode::KEY_RIGHTALT => ALT.store(down, Relaxed),
                    // KEY_L é a posição física (a tecla L no ABNT2 e no QWERTY).
                    KeyCode::KEY_L if value == 1 && CTRL.load(Relaxed) && ALT.load(Relaxed) => toggle(),
                    _ => {}
                }
            }
        }
    }
    // Sumiu (ex.: teclado USB desconectado): sai da lista antes de fechar o fd.
    DEVICES.lock().unwrap().retain(|d| d.fd != fd);
    eprintln!("Dispositivo removido: {}", dev.name().unwrap_or("?"));
}

// Algum /dev/input/event* existe mas não abre por permissão? (o enumerate() pula esses calado)
fn permission_denied() -> bool {
    fs::read_dir("/dev/input")
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().as_encoded_bytes().starts_with(b"event"))
        .any(|e| fs::File::open(e.path()).is_err_and(|err| err.kind() == io::ErrorKind::PermissionDenied))
}

// Só em build de debug, e só para não ficar preso durante os testes: travado por mais de 60 s
// seguidos, o app sai. Sair fecha os fds e o kernel solta todos os grabs.
#[cfg(debug_assertions)]
fn debug_watchdog() {
    thread::spawn(|| {
        let mut locked_secs = 0;
        loop {
            thread::sleep(Duration::from_secs(1));
            locked_secs = if LOCK.load(Relaxed) != 0 { locked_secs + 1 } else { 0 };
            if locked_secs > 60 {
                eprintln!("Build de debug: travado há mais de 60 s, saindo para soltar tudo.");
                process::exit(0);
            }
        }
    });
}

pub fn main() {
    let mut threads = Vec::new();
    let mut keyboards = 0;
    for (path, dev) in evdev::enumerate() {
        let bits = kind(&dev);
        if bits == 0 {
            continue;
        }
        let what = match bits {
            KB => "teclado",
            MOUSE => "mouse",
            _ => "teclado e mouse",
        };
        eprintln!("{what}: {} ({})", dev.name().unwrap_or("?"), path.display());
        if bits & KB != 0 {
            keyboards += 1;
        }
        let fd = dev.as_raw_fd();
        DEVICES.lock().unwrap().push(Slot { fd, bits, grabbed: false });
        threads.push(thread::spawn(move || read(dev, fd, bits)));
    }
    if keyboards == 0 {
        eprintln!("{}", if permission_denied() { UDEV_HINT } else { "Nenhum teclado encontrado." });
        process::exit(1);
    }

    #[cfg(debug_assertions)]
    debug_watchdog();
    eprintln!("KeyPause rodando. Ctrl+Alt+L trava e destrava o teclado.");

    // ponytail: a thread principal só espera; a bandeja ocupa ela na Tarefa 3.
    for t in threads {
        let _ = t.join();
    }
}
