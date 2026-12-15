#![windows_subsystem = "windows"]
#[cfg(windows)]
mod win;
#[cfg(target_os = "linux")]
mod linux;

fn main() {
    #[cfg(windows)]
    win::main();
    #[cfg(target_os = "linux")]
    linux::main();
}
