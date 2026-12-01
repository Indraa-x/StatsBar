<div align="center">

# StatsBar

**CPU, RAM, GPU, disco e rede na barra de tarefas do Windows.**

Windows 10/11 · x64 · Rust nativo

[Baixar StatsBar](../../releases/latest) · [Compilar](#compilar) · [Como usar](#usar)

</div>

## O que dá para fazer

- Ver o uso de CPU, RAM, GPU e disco e acompanhar as taxas de download e upload.
- Personalizar as cores pelo seletor visual ou por código HEX e ligar ou desligar os gráficos.
- Manter o painel em segundo plano. Ele se recolhe ao detectar tela cheia no monitor da barra.

## Compilar

Requer Windows 10 ou 11 x64, Rust 1.85 ou superior e linker nativo da toolchain Windows.

```powershell
cargo build --release --locked --offline
```

O executável compilado fica em `target/release/StatsBar.exe`. O Cargo não precisa baixar crates.

## Usar

Abra o executável para mostrar o painel e a personalização. **Concluir** mantém o painel em segundo plano. O menu perto do relógio oferece **Personalizar…** e **Sair**. Use `--sem-menu` para iniciar sem abrir a personalização. O painel se recolhe ao detectar tela cheia no monitor da barra.

As cores e a opção **Gráficos** são salvas em `%LOCALAPPDATA%\StatsBar\appearance.ini`. Se essa pasta estiver indisponível, o app tenta gravar `StatsBar.appearance.ini` ao lado do executável. **Mostrar painel** e **Preto e branco** duram pela sessão. O app lê contadores locais do Windows e não envia telemetria.

## Executável portátil 2.6.0

`StatsBar-Rust.exe` está sem assinatura digital. SHA-256 do binário distribuído:

```text
afb4b6ba8ce6a6f6e2d25013ae662d227a106af86f54d0dc9fa2d331220a060b
```
