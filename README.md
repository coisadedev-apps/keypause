<p align="center">
  <img src="assets/keypause_512.png" width="128" alt="KeyPause icon">
</p>

<h1 align="center">KeyPause</h1>

<p align="center">
  <b>English</b> · <a href="README.pt-BR.md">Português</a>
</p>

<p align="center">
  <a href="https://apps.microsoft.com/detail/9P5LQDDVNPMB">
    <img src="https://get.microsoft.com/images/en-us%20dark.svg" width="200" alt="Get it from Microsoft">
  </a>
</p>

A small Windows app that temporarily locks your keyboard, your mouse or both — to clean the keyboard, let a child watch a video on your PC without messing anything up, and so on.

- It lives in the system tray, next to the clock. Click the icon and choose **Lock keyboard**, **Lock mouse** or **Lock everything**, right away or for 5, 15 or 30 minutes (it unlocks on its own when the time is up). **Unlock everything** releases it right away.
- The icon changes when something is locked. Hover over it to see what's locked and until when. If you touch what's locked, an on-screen notice reminds you how to unlock it.
- **Ctrl+Alt+L** unlocks everything at any time, even with the mouse locked. With nothing locked, it locks the keyboard.
- Works with wired, wireless and Bluetooth mice and touchpads.
- On first launch, a welcome window explains how to use it. You can open it again from the **Help and about** menu item.
- The menu and messages are in Portuguese when Windows is in Portuguese, and in English for every other language.
- Windows opened as administrator (Task Manager, for example) are not blocked, neither by the keyboard nor by the mouse lock, due to a Windows protection. Once you switch to any other window, the lock applies again.
- **Ctrl+Alt+Del** is never blocked (a Windows protection) and works as an emergency exit, even with both keyboard and mouse locked.

## Linux (in progress)

A Linux version is on the way. Emergency exit: on Linux, a locked keyboard does not get Ctrl+Alt+Del or the TTY switch (Ctrl+Alt+F3). If Ctrl+Alt+L doesn't work, any of these gets your computer back:

- Plug in another keyboard or mouse: a device plugged in while something is locked stays free (Ctrl+Alt+L works on it too). It is included the next time you lock.
- Run `pkill keypause` from another computer over SSH.
- Closing KeyPause (or KeyPause crashing) releases everything: the system releases the lock on its own.

## Privacy

KeyPause does not record, store or send any keystrokes or mouse movements. No account, no ads, no data collection. See the [privacy policy](PRIVACY.md).

## Building

You need Rust and the Windows target. On Fedora:

```bash
sudo dnf install mingw64-rust   # also pulls in mingw64-gcc
cargo build --target x86_64-pc-windows-gnu
```

The executable ends up in `target/x86_64-pc-windows-gnu/debug/keypause.exe`.

## Support

Questions or found a bug? Open an [issue](https://github.com/coisadedev-apps/keypause/issues) or email igorgphotoarte@gmail.com.

## License

Code under [GPL-3.0](LICENSE).

The "KeyPause" name and the app icon are **not** covered by the license. Forks must use a different name and icon.
