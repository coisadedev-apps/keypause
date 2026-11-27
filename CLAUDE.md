# KeyLock — app para bloquear o teclado no Windows

## Objetivo
App pequeno para Windows que bloqueia o teclado temporariamente (para limpar o teclado, deixar uma criança mexer no PC, etc.). Distribuição: código aberto no GitHub + versão paga na Microsoft Store (conta Individual, nome de editor "Coisa de Dev").

## Repositório e licença
- Repo público na organização GitHub `coisadedev-apps` (github.com/coisadedev-apps), que vai abrigar todos os apps da marca.
- Licença GPL-3.0. O nome e o ícone do app NÃO estão cobertos pela licença (avisar no README).
- Nome "KeyLock" é provisório; o definitivo será reservado no Partner Center.

## Stack
- Rust, crate `windows` (Win32 API). Nada de framework de UI no MVP.
- Desenvolvido no Fedora com cross-compile: `cargo build --target x86_64-pc-windows-gnu` (precisa de `mingw64-gcc`).
- Testes numa VM Windows 11 (virt-manager/KVM) no próprio Fedora. O .exe vai para a VM via `python3 -m http.server` na pasta `target/x86_64-pc-windows-gnu/debug` (na VM: http://192.168.122.1:8000).
- Wine não serve para validar o hook de teclado; no máximo para teste rápido da bandeja.

## MVP (só isso, nada além)
1. Hook global de teclado: `SetWindowsHookEx(WH_KEYBOARD_LL)`; quando estiver travado, o callback retorna 1 (descarta a tecla). — feito
2. Atalho global para travar e destravar (Ctrl+Alt+L). O atalho de destravar precisa passar mesmo com o teclado travado. — feito
3. Destravamento automático por tempo (cronômetro).
4. Ícone na bandeja do sistema com menu: Travar / Travar por X min / Sair. Quando existir, o console some.

## Regras
- Ctrl+Alt+Del não pode ser bloqueado (proteção do Windows). Isso é aceitável: é a saída de emergência.
- O app nunca grava nem envia teclas. Precisa de uma política de privacidade simples para a Store.
- Uma tarefa por vez, com o menor diff possível. Sem abstrações antecipadas.

## Depois do MVP (não fazer agora)
- Bloquear só algumas teclas, bloquear o mouse, empacotar em MSIX para a Store, tela de configurações.
