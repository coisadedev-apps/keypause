<p align="center">
  <img src="assets/keypause_512.png" width="128" alt="Ícone do KeyPause">
</p>

<h1 align="center">KeyPause</h1>

<p align="center">
  <a href="https://apps.microsoft.com/detail/9P5LQDDVNPMB">
    <img src="https://get.microsoft.com/images/pt-br%20dark.svg" width="200" alt="Baixar na Microsoft Store">
  </a>
</p>

App pequeno para Windows que trava o teclado temporariamente — para limpar o teclado, deixar uma criança mexer no PC sem bagunçar nada, etc.

- Fica na bandeja do sistema, perto do relógio. Clique no ícone para **Travar**, **Destravar** ou **Sair**. O ícone muda quando o teclado está travado.
- **Travar por 5 / 15 / 30 min** destrava sozinho no fim do tempo. Passe o mouse no ícone para ver até que horas fica travado.
- **Ctrl+Alt+L** trava e destrava a qualquer momento (funciona mesmo com o teclado travado).
- Janelas abertas como administrador (por exemplo, o Gerenciador de Tarefas) não são bloqueadas, por proteção do Windows. Ao voltar para qualquer outra janela, o bloqueio continua valendo.
- **Ctrl+Alt+Del** nunca é bloqueado (proteção do Windows) e serve como saída de emergência.
- O app não grava nem envia nenhuma tecla.

## Compilar

Precisa de Rust e do target do Windows. No Fedora, o cross-compile usa `mingw64-gcc`:

```bash
cargo build --target x86_64-pc-windows-gnu
```

O executável fica em `target/x86_64-pc-windows-gnu/debug/keypause.exe`.

## Licença

Código sob [GPL-3.0](LICENSE).

O nome "KeyPause" e o ícone do app **não** estão cobertos pela licença. Forks devem usar outro nome e outro ícone.
