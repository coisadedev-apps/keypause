// KeyPause para Linux. Trava com EVIOCGRAB: o kernel passa a entregar os eventos só para
// o KeyPause, então funciona no Wayland e no X11 sem depender do compositor.
// Bandeja e menu pelo ksni (StatusNotifierItem: KDE, e GNOME com a extensão AppIndicator).
// Avisos pelas notificações do sistema (no Wayland um app não pode desenhar por cima de tudo).
// O app nunca guarda nem imprime teclas: só olha Ctrl, Alt e L.
use evdev::{AbsoluteAxisCode, Device, EventSummary, EventType, KeyCode, PropType, RelativeAxisCode};
use ksni::blocking::TrayMethods;
use notify_rust::{Hint, Notification, NotificationHandle};
use std::os::fd::{AsRawFd, RawFd};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};
use std::{env, fs, io, process, thread};

// O que está travado, em bits (igual ao win.rs).
const KB: u8 = 1;
const MOUSE: u8 = 2;
static LOCK: AtomicU8 = AtomicU8::new(0);
static CTRL: AtomicBool = AtomicBool::new(false);
static ALT: AtomicBool = AtomicBool::new(false);

// Dispositivos em uso. O fd pertence à thread de leitura; ela só fecha o fd (solta o Device)
// depois de sair desta lista, então apply() nunca usa um fd já fechado. `grabbed` é
// compartilhado com a thread de leitura, que usa para saber se um evento foi bloqueado.
struct Slot {
    path: PathBuf,
    name: String,
    fd: RawFd,
    bits: u8,
    grabbed: Arc<AtomicBool>,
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

// Aviso de trava: HINT_ON evita mandar uma notificação a cada evento bloqueado; só a primeira
// manda, e ele volta a false 3 s depois.
static HINT_ON: AtomicBool = AtomicBool::new(false);

// Notificações saem por uma thread própria, para a leitura dos dispositivos nunca esperar o D-Bus.
enum Note {
    Hint,
    Text(&'static str, &'static str),
}
static NOTES: OnceLock<mpsc::Sender<Note>> = OnceLock::new();

// Textos visíveis. Menu, tooltip e aviso são os mesmos do win.rs.
// As listas de 4 são indexadas pelo LOCK: livre, teclado, mouse, tudo.
// Os pares são (título, corpo) de notificação.
struct Texts {
    menu_lock: [&'static str; 3], // teclado, mouse, tudo
    menu_times: [&'static str; 4], // agora, 5, 15, 30 min
    menu_unlock: &'static str,
    menu_help: &'static str,
    menu_exit: &'static str,
    help_url: &'static str,
    tip: [&'static str; 4],
    tip_until: &'static str,
    tip_unlock: &'static str,
    hint: [&'static str; 4], // "título\ncorpo"; o índice 0 nunca aparece
    welcome: (&'static str, &'static str),
    running: (&'static str, &'static str),
    already_running: (&'static str, &'static str),
    no_tray: (&'static str, &'static str),
    no_permission: (&'static str, &'static str),
    no_keyboard: &'static str,
}

const UDEV_COMMAND: &str = "sudo cp packaging/linux/70-keypause.rules /etc/udev/rules.d/ && \
    sudo udevadm control --reload && sudo udevadm trigger --subsystem-match=input";

const PT: Texts = Texts {
    menu_lock: ["Travar teclado", "Travar mouse", "Travar tudo"],
    menu_times: ["Agora", "Por 5 min", "Por 15 min", "Por 30 min"],
    menu_unlock: "Destravar tudo",
    menu_help: "Ajuda e sobre",
    menu_exit: "Sair",
    help_url: "https://github.com/coisadedev-apps/keypause/blob/main/README.pt-BR.md",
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
    welcome: (
        "Bem-vindo ao KeyPause",
        "1. O ícone fica na bandeja do sistema.\n\
         2. Clique nele e escolha o que travar: o teclado, o mouse ou os dois.\n\
         3. Ctrl+Alt+L trava o teclado e destrava tudo a qualquer momento.",
    ),
    running: ("KeyPause está rodando", "Clique no ícone da bandeja ou use Ctrl+Alt+L."),
    already_running: ("KeyPause já está rodando", "Clique no ícone da bandeja ou use Ctrl+Alt+L."),
    no_tray: (
        "Ícone da bandeja indisponível",
        "No GNOME, instale e ative a extensão AppIndicator para ver o ícone. Ctrl+Alt+L continua funcionando.",
    ),
    no_permission: (
        "Sem permissão para ler o teclado",
        "Falta a regra udev do KeyPause. Instalou pelo pacote? Rode \"sudo dnf reinstall keypause\" e abra o app de novo. \
         Compilou do código? Na pasta do repositório:",
    ),
    no_keyboard: "Nenhum teclado encontrado.",
};

const EN: Texts = Texts {
    menu_lock: ["Lock keyboard", "Lock mouse", "Lock everything"],
    menu_times: ["Now", "For 5 min", "For 15 min", "For 30 min"],
    menu_unlock: "Unlock everything",
    menu_help: "Help and about",
    menu_exit: "Exit",
    help_url: "https://github.com/coisadedev-apps/keypause",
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
    welcome: (
        "Welcome to KeyPause",
        "1. The icon sits in the system tray.\n\
         2. Click it and choose what to lock: the keyboard, the mouse or both.\n\
         3. Ctrl+Alt+L locks the keyboard and unlocks everything at any time.",
    ),
    running: ("KeyPause is running", "Click the tray icon or use Ctrl+Alt+L."),
    already_running: ("KeyPause is already running", "Click the tray icon or use Ctrl+Alt+L."),
    no_tray: (
        "Tray icon unavailable",
        "On GNOME, install and enable the AppIndicator extension to see the icon. Ctrl+Alt+L still works.",
    ),
    no_permission: (
        "No permission to read the keyboard",
        "The KeyPause udev rule is missing. Installed the package? Run \"sudo dnf reinstall keypause\" and open the app again. \
         Built from source? In the repository folder:",
    ),
    no_keyboard: "No keyboard found.",
};

// Português se a primeira variável não vazia entre LC_ALL, LC_MESSAGES e LANG começar com "pt".
fn texts() -> &'static Texts {
    let lang = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|v| env::var(v).ok()).find(|v| !v.is_empty());
    if lang.is_some_and(|v| v.starts_with("pt")) { &PT } else { &EN }
}

// ioctls do evdev (linux/input.h): _IOC(dir, 'E', nr, size) = dir << 30 | size << 16 | 'E' << 8 | nr.
const KEY_BYTES: usize = 0x300 / 8; // bitmap de teclas: KEY_MAX = 0x2ff
const EVIOCGRAB: libc::c_ulong = 1 << 30 | 4 << 16 | 0x45 << 8 | 0x90; // _IOW('E', 0x90, int)
const EVIOCGKEY: libc::c_ulong = 2 << 30 | (KEY_BYTES as libc::c_ulong) << 16 | 0x45 << 8 | 0x18; // _IOR('E', 0x18, len)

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


// Pega ou solta cada dispositivo conforme LOCK. Só roda quando o LOCK muda, e com algo travado
// o menu e o Ctrl+Alt+L só destravam: por isso um dispositivo que aparece com tudo travado
// fica livre até a próxima trava (saída de emergência, ver scan()). Antes de pegar, espera soltar tudo (até 2 s):
// se o grab acontece com Ctrl e Alt ainda apertados (Ctrl+Alt+L), o compositor nunca vê eles
// soltarem e fica com Ctrl+Alt "preso". Soltar é na hora.
fn apply() {
    let lock = LOCK.load(Relaxed);
    let devices = DEVICES.lock().unwrap();
    for d in devices.iter() {
        let want = lock & d.bits != 0;
        if want == d.grabbed.load(Relaxed) {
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
        if unsafe { libc::ioctl(d.fd, EVIOCGRAB, want as libc::c_int) } == 0 {
            d.grabbed.store(want, Relaxed);
            #[cfg(debug_assertions)]
            eprintln!("[debug] grab({want}) ok: {}", d.name);
        } else {
            eprintln!("grab({want}) falhou: {}: {}", d.name, io::Error::last_os_error());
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

// Mostra uma notificação. hint = aviso de trava: some em 3 s e é transitório (não fica no
// histórico de notificações).
fn notify(title: &str, body: &str, hint: bool) -> Option<NotificationHandle> {
    let mut n = Notification::new();
    n.appname("KeyPause").summary(title).body(body);
    if hint {
        n.timeout(3000).hint(Hint::Transient(true));
    }
    n.show().inspect_err(|e| eprintln!("Notificação falhou: {e}")).ok()
}

fn send(note: Note) {
    if let Some(tx) = NOTES.get() {
        let _ = tx.send(note);
    }
}

fn notifier_thread() {
    let (tx, rx) = mpsc::channel();
    let _ = NOTES.set(tx);
    thread::spawn(move || {
        // Fecha o aviso anterior e abre outro, em vez de substituir pelo id: substituir uma
        // notificação que já sumiu da tela não mostra nada de novo.
        let mut last: Option<NotificationHandle> = None;
        for note in rx {
            match note {
                Note::Hint => {
                    let lock = LOCK.load(Relaxed);
                    if lock == 0 {
                        // Destravou entre o evento e esta mensagem.
                        HINT_ON.store(false, Relaxed);
                        continue;
                    }
                    let (title, body) = texts().hint[lock as usize].split_once('\n').unwrap_or_default();
                    #[cfg(debug_assertions)]
                    eprintln!("[debug] aviso disparado: {title}");
                    if let Some(old) = last.take() {
                        old.close();
                    }
                    last = notify(title, body, true);
                    thread::spawn(|| {
                        thread::sleep(Duration::from_secs(3));
                        HINT_ON.store(false, Relaxed);
                    });
                }
                Note::Text(title, body) => {
                    notify(title, body, false);
                }
            }
        }
    });
}

fn request_hint() {
    if !HINT_ON.swap(true, Relaxed) {
        send(Note::Hint);
    }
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
                label: t.menu_help.into(),
                activate: Box::new(|_| {
                    let url = texts().help_url;
                    // O menu não espera; a thread só recolhe o xdg-open quando ele termina.
                    thread::spawn(move || {
                        let _ = process::Command::new("xdg-open").arg(url).status();
                    });
                }),
                ..Default::default()
            }
            .into(),
        );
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
fn read(mut dev: Device, fd: RawFd, bits: u8, grabbed: Arc<AtomicBool>) {
    while let Ok(events) = dev.fetch_events() {
        for ev in events {
            // Bloqueado = o dispositivo está pego (não basta o LOCK: logo depois do Ctrl+Alt+L,
            // o grab ainda espera as teclas serem soltas, e essas solturas passam).
            let mut blocked = grabbed.load(Relaxed)
                && matches!(ev.event_type(), EventType::KEY | EventType::RELATIVE | EventType::ABSOLUTE);
            if bits & KB != 0 {
                if let EventSummary::Key(_, code, value) = ev.destructure() {
                    let down = value != 0; // 1 = apertou, 2 = repetição, 0 = soltou
                    match code {
                        // Soltar Ctrl/Alt não conta como tentativa de usar o teclado.
                        KeyCode::KEY_LEFTCTRL | KeyCode::KEY_RIGHTCTRL => {
                            CTRL.store(down, Relaxed);
                            blocked &= down;
                        }
                        KeyCode::KEY_LEFTALT | KeyCode::KEY_RIGHTALT => {
                            ALT.store(down, Relaxed);
                            blocked &= down;
                        }
                        // KEY_L é a posição física (a tecla L no ABNT2 e no QWERTY).
                        // Com algo travado destrava tudo; com nada travado, trava só o teclado.
                        KeyCode::KEY_L if value == 1 && CTRL.load(Relaxed) && ALT.load(Relaxed) => {
                            blocked = false;
                            set_lock(if LOCK.load(Relaxed) != 0 { 0 } else { KB }, 0);
                        }
                        _ => {}
                    }
                }
            }
            if blocked {
                request_hint();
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

// Instância única por usuário: socket Unix abstrato (sem arquivo para limpar; o sistema libera
// o nome se o app morrer). A segunda cópia só conecta, para a primeira avisar, e sai.
fn single_instance() {
    let uid = unsafe { libc::getuid() };
    let Ok(addr) = SocketAddr::from_abstract_name(format!("keypause-{uid}")) else { return };
    match UnixListener::bind_addr(&addr) {
        Ok(listener) => {
            thread::spawn(move || {
                for _ in listener.incoming() {
                    let (title, body) = texts().already_running;
                    send(Note::Text(title, body));
                }
            });
        }
        Err(e) if e.kind() == io::ErrorKind::AddrInUse => {
            let _ = UnixStream::connect_addr(&addr);
            process::exit(0);
        }
        Err(e) => eprintln!("Instância única indisponível: {e}"),
    }
}

// Primeira abertura: boas-vindas com os 3 passos. Depois: só o aviso curto "está rodando".
fn welcome() {
    let t = texts();
    let config = env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")));
    let Some(dir) = config.map(|c| c.join("keypause")) else { return };
    let marker = dir.join("welcome-shown");
    if marker.exists() {
        send(Note::Text(t.running.0, t.running.1));
    } else {
        send(Note::Text(t.welcome.0, t.welcome.1));
        if let Err(e) = fs::create_dir_all(&dir).and_then(|_| fs::write(&marker, "")) {
            eprintln!("Não foi possível criar {}: {e}", marker.display());
        }
    }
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

// Abre os dispositivos de /dev/input que ainda não estão na lista, cada um com sua thread de
// leitura, e devolve quantos teclados entraram. Roda na abertura e depois a cada 2 s: plugar
// um teclado ou mouse com tudo travado devolve um teclado/mouse funcionando (ele não leva grab
// até a próxima trava), e o Ctrl+Alt+L funciona nele.
// ponytail: abre todos os /dev/input/event* a cada 2 s (uns 20 open/close); trocar por
// inotify em /dev/input se isso aparecer no consumo.
fn scan() -> usize {
    let mut keyboards = 0;
    for (path, dev) in evdev::enumerate() {
        if DEVICES.lock().unwrap().iter().any(|d| d.path == path) {
            continue;
        }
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
        let grabbed = Arc::new(AtomicBool::new(false));
        let name = dev.name().unwrap_or("?").to_string();
        DEVICES.lock().unwrap().push(Slot { path, name, fd, bits, grabbed: grabbed.clone() });
        thread::spawn(move || read(dev, fd, bits, grabbed));
    }
    keyboards
}

pub fn main() {
    notifier_thread();
    single_instance();
    let t = texts();

    if scan() == 0 {
        if permission_denied() {
            // Também como notificação: quem abre pelo menu de aplicativos não vê o terminal.
            // Mostrada direto (não pela thread), porque o processo sai logo em seguida.
            let (title, body) = t.no_permission;
            let body = format!("{body}\n{UDEV_COMMAND}");
            eprintln!("{title}\n{body}");
            notify(title, &body, false);
        } else {
            eprintln!("{}", t.no_keyboard);
        }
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
        Err(e) => {
            eprintln!("{} ({e:?}): {}", t.no_tray.0, t.no_tray.1);
            send(Note::Text(t.no_tray.0, t.no_tray.1));
        }
    }
    welcome();
    eprintln!("{}", t.running.0);

    // A bandeja roda nas threads do ksni; a principal procura dispositivos novos.
    loop {
        thread::sleep(Duration::from_secs(2));
        scan();
    }
}
