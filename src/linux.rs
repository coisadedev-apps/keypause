// KeyPause para Linux. Trava com EVIOCGRAB: o kernel passa a entregar os eventos só para
// o KeyPause, então funciona no Wayland e no X11 sem depender do compositor.
// Bandeja e menu pelo ksni (StatusNotifierItem: KDE, e GNOME com a extensão AppIndicator).
// O app nunca guarda nem imprime teclas: só olha Ctrl, Alt e L.
use evdev::{AbsoluteAxisCode, Device, EventSummary, KeyCode, PropType, RelativeAxisCode};
use ksni::blocking::TrayMethods;
use std::os::fd::{AsRawFd, RawFd};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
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

// Cronômetro: prazo e a hora local de destravar (para o tooltip). None = trava sem prazo.
struct Timer {
    deadline: Instant,
    hour: i32,
    minute: i32,
}
static TIMER: Mutex<Option<Timer>> = Mutex::new(None);
static TRAY: OnceLock<ksni::blocking::Handle<KeyPauseTray>> = OnceLock::new();

// Textos visíveis (os mesmos do win.rs). Só português por enquanto; inglês na Tarefa 4.
// As listas de 4 são indexadas pelo LOCK: livre, teclado, mouse, tudo.
struct Texts {
    menu_lock: [&'static str; 3], // teclado, mouse, tudo
    menu_times: [&'static str; 4], // agora, 5, 15, 30 min
    menu_unlock: &'static str,
    menu_exit: &'static str,
    tip: [&'static str; 4],
    tip_until: &'static str,
    tip_unlock: &'static str,
}

const PT: Texts = Texts {
    menu_lock: ["Travar teclado", "Travar mouse", "Travar tudo"],
    menu_times: ["Agora", "Por 5 min", "Por 15 min", "Por 30 min"],
    menu_unlock: "Destravar tudo",
    menu_exit: "Sair",
    tip: [
        "KeyPause: livre (Ctrl+Alt+L trava o teclado)",
        "KeyPause: teclado travado",
        "KeyPause: mouse travado",
        "KeyPause: teclado e mouse travados",
    ],
    tip_until: " até ",
    tip_unlock: " (Ctrl+Alt+L destrava)",
};

fn texts() -> &'static Texts {
    &PT
}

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

// Hora local daqui a `minutes` minutos (sem crate de data).
fn local_time_in(minutes: u64) -> (i32, i32) {
    unsafe {
        let t = libc::time(std::ptr::null_mut()) + (minutes * 60) as libc::time_t;
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        (tm.tm_hour, tm.tm_min)
    }
}

// Única porta para mudar o estado (menu, Ctrl+Alt+L, cronômetro). minutes = 0: sem prazo,
// e qualquer cronômetro anterior é cancelado. Nunca chamar de dentro de um callback do
// ksni: o update() espera o serviço da bandeja, que está ocupado no callback (trava).
fn set_lock(bits: u8, minutes: u64) {
    *TIMER.lock().unwrap() = (minutes > 0).then(|| {
        let (hour, minute) = local_time_in(minutes);
        Timer { deadline: Instant::now() + Duration::from_secs(minutes * 60), hour, minute }
    });
    LOCK.store(bits, Relaxed);
    eprintln!("{}", status());
    apply();
    if let Some(tray) = TRAY.get() {
        tray.update(|_| {});
    }
}

// Texto do tooltip e do primeiro item do menu.
fn status() -> String {
    let t = texts();
    let lock = LOCK.load(Relaxed);
    let mut s = t.tip[lock as usize].to_string();
    if lock != 0 {
        if let Some(timer) = &*TIMER.lock().unwrap() {
            s += &format!("{}{:02}:{:02}", t.tip_until, timer.hour, timer.minute);
        }
        s += t.tip_unlock;
    }
    s
}

fn timer_thread() {
    thread::spawn(|| {
        loop {
            thread::sleep(Duration::from_secs(1));
            let expired = TIMER.lock().unwrap().as_ref().is_some_and(|t| Instant::now() >= t.deadline);
            if expired {
                set_lock(0, 0);
            }
        }
    });
}

// Ícones da bandeja em RGBA cru, gerados dos .ico do Windows (quadros de 32 e 64 px):
//   magick 'assets/tray_locked.ico[3]' -depth 8 rgba:assets/linux/tray_locked_32.rgba
//   magick 'assets/tray_locked.ico[6]' -depth 8 rgba:assets/linux/tray_locked_64.rgba
// (e o mesmo com tray_unlocked). O ksni quer ARGB: [r,g,b,a] vira [a,r,g,b].
fn icon(size: i32, rgba: &[u8]) -> ksni::Icon {
    let data = rgba.chunks_exact(4).flat_map(|p| [p[3], p[0], p[1], p[2]]).collect();
    ksni::Icon { width: size, height: size, data }
}

struct KeyPauseTray;

impl ksni::Tray for KeyPauseTray {
    const MENU_ON_ACTIVATE: bool = true; // clique esquerdo abre o menu, como no Windows

    fn id(&self) -> String {
        "keypause".into()
    }

    fn title(&self) -> String {
        "KeyPause".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        if LOCK.load(Relaxed) != 0 {
            vec![
                icon(32, include_bytes!("../assets/linux/tray_locked_32.rgba")),
                icon(64, include_bytes!("../assets/linux/tray_locked_64.rgba")),
            ]
        } else {
            vec![
                icon(32, include_bytes!("../assets/linux/tray_unlocked_32.rgba")),
                icon(64, include_bytes!("../assets/linux/tray_unlocked_64.rgba")),
            ]
        }
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip { title: status(), ..Default::default() }
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::{MenuItem, StandardItem, SubMenu};
        // Callbacks do menu rodam no serviço da bandeja: a mudança vai para outra thread
        // (ver set_lock).
        fn later(bits: u8, minutes: u64) -> Box<dyn Fn(&mut KeyPauseTray) + Send + Sync> {
            Box::new(move |_| {
                thread::spawn(move || set_lock(bits, minutes));
            })
        }
        let t = texts();
        let locked = LOCK.load(Relaxed) != 0;
        // A extensão do GNOME não mostra tooltip: o estado vai no primeiro item.
        let mut items: Vec<MenuItem<Self>> =
            vec![StandardItem { label: status(), enabled: false, ..Default::default() }.into(), MenuItem::Separator];
        for (bits, name) in [KB, MOUSE, KB | MOUSE].into_iter().zip(t.menu_lock) {
            let submenu = [0, 5, 15, 30]
                .into_iter()
                .zip(t.menu_times)
                .map(|(minutes, label)| StandardItem { label: label.into(), activate: later(bits, minutes), ..Default::default() }.into())
                .collect();
            items.push(SubMenu { label: name.into(), enabled: !locked, submenu, ..Default::default() }.into());
        }
        items.push(StandardItem { label: t.menu_unlock.into(), enabled: locked, activate: later(0, 0), ..Default::default() }.into());
        items.push(MenuItem::Separator);
        items.push(
            StandardItem {
                label: t.menu_exit.into(),
                activate: Box::new(|_| {
                    // Sair também soltaria os grabs (o kernel solta ao fechar os fds); soltar antes deixa explícito.
                    LOCK.store(0, Relaxed);
                    apply();
                    process::exit(0);
                }),
                ..Default::default()
            }
            .into(),
        );
        items
    }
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
                    // Com algo travado destrava tudo; com nada travado, trava só o teclado.
                    KeyCode::KEY_L if value == 1 && CTRL.load(Relaxed) && ALT.load(Relaxed) => {
                        set_lock(if LOCK.load(Relaxed) != 0 { 0 } else { KB }, 0)
                    }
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
    timer_thread();
    match KeyPauseTray.spawn() {
        Ok(handle) => {
            let _ = TRAY.set(handle);
        }
        // Caso do GNOME sem a extensão AppIndicator: segue só com o Ctrl+Alt+L.
        Err(e) => eprintln!(
            "Sem ícone na bandeja ({e:?}). No GNOME, instale e ative a extensão AppIndicator \
             (gnome-shell-extension-appindicator). O Ctrl+Alt+L continua funcionando."
        ),
    }
    eprintln!("KeyPause rodando. Ctrl+Alt+L trava e destrava o teclado.");

    // A bandeja roda nas threads do ksni; a principal só espera as de leitura.
    for t in threads {
        let _ = t.join();
    }
}
