<p align="center">
  <img src="assets/keypause_512.png" width="128" alt="Ícone do KeyPause">
</p>

<h1 align="center">KeyPause</h1>

<p align="center">
  <a href="README.md">English</a> · <b>Português</b>
</p>

<p align="center">
  <a href="https://apps.microsoft.com/detail/9P5LQDDVNPMB">
    <img src="https://get.microsoft.com/images/pt-br%20dark.svg" width="200" alt="Baixar na Microsoft Store">
  </a>
</p>

App pequeno para Windows que trava o teclado, o mouse ou os dois temporariamente — para limpar o teclado, deixar uma criança assistir a um vídeo no PC sem bagunçar nada, etc.

- Fica na bandeja do sistema, perto do relógio. Clique no ícone e escolha **Travar teclado**, **Travar mouse** ou **Travar tudo**, na hora ou por 5, 15 ou 30 minutos (destrava sozinho no fim do tempo). **Destravar tudo** libera na hora.
- O ícone muda quando algo está travado. Passe o mouse nele para ver o que está travado e até que horas. Se você mexer no que está travado, um aviso no canto da tela lembra como destravar.
- **Ctrl+Alt+L** destrava tudo a qualquer momento, mesmo com o mouse travado. Com nada travado, ele trava o teclado.
- Funciona com mouse com fio, sem fio, Bluetooth e touchpad.
- Na primeira abertura, uma janela de boas-vindas explica como usar. Ela pode ser aberta de novo pelo item **Ajuda e sobre** do menu.
- O menu e as mensagens aparecem em português quando o Windows está em português, e em inglês nos outros idiomas.
- Janelas abertas como administrador (por exemplo, o Gerenciador de Tarefas) não são bloqueadas, nem pelo teclado nem pelo mouse, por proteção do Windows. Ao voltar para qualquer outra janela, o bloqueio continua valendo.
- **Ctrl+Alt+Del** nunca é bloqueado (proteção do Windows) e serve como saída de emergência, mesmo com o teclado e o mouse travados.

## Linux (em construção)

Uma versão para Linux está a caminho. Saída de emergência: no Linux, o teclado travado não tem Ctrl+Alt+Del nem troca de TTY (Ctrl+Alt+F3). Se o Ctrl+Alt+L não funcionar, qualquer um destes devolve o computador:

- Plugar outro teclado ou mouse: um dispositivo plugado com algo travado fica livre (e o Ctrl+Alt+L funciona nele). Ele entra na próxima trava.
- Rodar `pkill keypause` de outro computador, por SSH.
- Fechar o KeyPause (ou o KeyPause travar de vez) solta tudo: o sistema libera a trava sozinho.

## Privacidade

O KeyPause não grava, não armazena e não envia nenhuma tecla nem movimento do mouse. Não há conta, anúncios nem coleta de dados. Veja a [política de privacidade](PRIVACY.pt-BR.md).

## Compilar

Precisa de Rust e do target do Windows. No Fedora:

```bash
sudo dnf install mingw64-rust   # já instala o mingw64-gcc
cargo build --target x86_64-pc-windows-gnu
```

O executável fica em `target/x86_64-pc-windows-gnu/debug/keypause.exe`.

## Suporte

Dúvidas ou achou um bug? Abra uma [issue](https://github.com/coisadedev-apps/keypause/issues) ou escreva para igorgphotoarte@gmail.com.

## Licença

Código sob [GPL-3.0](LICENSE).

O nome "KeyPause" e o ícone do app **não** estão cobertos pela licença. Forks devem usar outro nome e outro ícone.
