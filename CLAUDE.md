# KeyPause — app para pausar (bloquear) o teclado no Windows

## Objetivo
App pequeno para Windows que bloqueia o teclado temporariamente (para limpar o teclado, deixar uma criança mexer no PC, etc.). Distribuição: código aberto no GitHub + versão paga na Microsoft Store (conta Individual, editor "Coisa de Dev Apps", produto MSIX reservado como "KeyPause").

## Nome
- Nome do app: **KeyPause**. Na listagem em português da Store: "Trava Teclado: KeyPause".
- Crate/binário e repo: `keypause`.

## Repositório e licença
- Repo público: github.com/coisadedev-apps/keypause (organização `coisadedev-apps` abriga todos os apps da marca).
- Licença GPL-3.0. O nome e o ícone do app NÃO estão cobertos pela licença (aviso no README).

## Stack
- Rust, crate `windows` (Win32 API). Nada de framework de UI no MVP.
- Desenvolvido no Fedora com cross-compile: `cargo build --target x86_64-pc-windows-gnu`.
- Testes numa VM Windows 11 (virt-manager/KVM) no próprio Fedora. Servir o .exe com `python3 -m http.server -d ~/Projetos/"Meus Apps"/windows_apps/keyboard_lock/target/x86_64-pc-windows-gnu/debug` (usar `-d`, não `cd`: o Cargo pode recriar a pasta e o servidor ficaria preso na antiga) (porta liberada com `sudo firewall-cmd --zone=libvirt --add-port=8000/tcp`); na VM: http://192.168.122.1:8000/keypause.exe?v=N (trocar N a cada build para fugir do cache do Edge).
- Wine não serve para validar o hook de teclado.

## MVP (só isso, nada além)
1. Hook global de teclado: `SetWindowsHookEx(WH_KEYBOARD_LL)`; travado → callback retorna 1. — feito e testado na VM
2. Atalho global Ctrl+Alt+L para travar e destravar, funcionando mesmo travado. — feito e testado na VM
3. Ícone na bandeja do sistema com menu: Travar / Destravar / Sair. O ícone indica o estado (travado ou não). Remover a janela de console (`#![windows_subsystem = "windows"]`). — feito e testado na VM (ícones próprios em assets/, embutidos via keypause.rc + build.rs)
4. Destravamento automático por tempo: opções no menu da bandeja "Travar por 5 / 15 / 30 min". — feito (versão 1.0.0, na Store)

## Versão 1.1 — pronta (falta testar na VM e enviar à Store)
Plano em `Claude outputs/versao-1.1.md`.
- Bloqueio de mouse (`WH_MOUSE_LL`). Estado em bits (`LOCK`: teclado = 1, mouse = 2). Menu: Travar teclado / mouse / tudo, cada um Agora ou 5/15/30 min, e Destravar tudo.
- Ctrl+Alt+L destrava tudo; com nada travado, trava só o teclado.
- Tooltip diz o que está travado; aviso no canto da tela ao mexer no que está travado.
- Janela de boas-vindas (TaskDialog, manifesto Common Controls v6), balão de abertura, "Ajuda e sobre", instância única.
- Interface em português e inglês (conforme o idioma do Windows).

## Linux 1.0 (versão 1.2.0 do repo) — pronta (falta COPR)
Plano em `Claude outputs/linux-1.0.md`.
- `src/main.rs` só escolhe o sistema; Windows em `src/win.rs` (inalterado), Linux em `src/linux.rs`.
- Trava com evdev + `EVIOCGRAB` (nível do kernel, Wayland e X11). Uma thread de leitura por dispositivo; grab feito por `apply()` no fd cru. Dispositivo plugado com algo travado fica livre (saída de emergência; o Linux não tem Ctrl+Alt+Del que passe pelo grab).
- Bandeja `ksni` (KDE nativo; GNOME só com a extensão AppIndicator), avisos por `notify-rust` (fixado em ~4.18 para não puxar um segundo zbus), instância única por socket abstrato.
- Permissão: regra udev `packaging/linux/70-keypause.rules` (uaccess). Build de debug sai sozinho após 60 s travado.
- RPM: `packaging/linux/keypause.spec` + `make-srpm.sh` (vendor filtrado), para o COPR `igorgbr/Keypause` (K maiúsculo).

## Regras
- Ctrl+Alt+Del não pode ser bloqueado (proteção do Windows). É a saída de emergência.
- O app nunca grava nem envia teclas. Precisa de uma política de privacidade simples para a Store.
- Uma tarefa por vez, com o menor diff possível. Sem abstrações antecipadas.

## Depois do MVP (não fazer agora)
- Bloquear só algumas teclas, tela de configurações.

## Store (decidido)
- Preço base R$ 9,99, com promoção de lançamento a R$ 4,99 (30–60 dias) e teste grátis de 7 dias.
- Pacote MSIX (full trust). A Store assina o pacote no envio. O app deve checar a licença (Windows.Services.Store) para tratar o fim do teste.
- Política de privacidade: PRIVACY.md (link do GitHub).

## Prazo
- Primeira versão enviada à Store até 27/02/2027 (senão a reserva do nome expira).
