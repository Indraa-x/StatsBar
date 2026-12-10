<div align="center">

<img src="assets/statsbar-logo.png" width="96" height="96" alt="Ícone do StatsBar">

# StatsBar

**Seu PC em números, direto na barra de tarefas.**

Monitor de CPU, RAM, GPU, disco e rede para Windows, escrito em Rust.

[![Downloads totais](https://img.shields.io/github/downloads/Indraa-x/StatsBar/total?label=downloads&color=4c1)](https://github.com/Indraa-x/StatsBar/releases)
[![Downloads da última release](https://img.shields.io/github/downloads/Indraa-x/StatsBar/latest/total?label=downloads%40latest&color=4c1)](https://github.com/Indraa-x/StatsBar/releases/latest)
[![Última release](https://img.shields.io/github/v/release/Indraa-x/StatsBar?label=release&color=007ec6)](https://github.com/Indraa-x/StatsBar/releases)
[![Windows 10 e 11 x64](https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-0078D4)](#baixar)

[**Baixar StatsBar**](https://github.com/Indraa-x/StatsBar/releases) · [Recursos](#recursos) · [Como usar](#usar) · [Compilar](#compilar)

</div>

## Prévia

![StatsBar na barra de tarefas, mostrando CPU, RAM, GPU, disco e rede](assets/statsbar-panel.png)

## Baixar

Abra [Releases](https://github.com/Indraa-x/StatsBar/releases) e procure **StatsBar-Rust.exe** em **Assets**. O executável é portátil e roda no Windows 10 e 11 x64.

## Recursos

| Recurso | O que você pode acompanhar ou ajustar |
| --- | --- |
| **CPU, RAM e GPU** | Percentual de uso direto na barra de tarefas |
| **Disco e rede** | Tempo ativo do disco e taxas de download e upload |
| **Personalização** | Roda de cores, código HEX, gráficos opcionais e modo preto e branco |
| **Tela cheia** | O painel se recolhe ao detectar uma janela em tela cheia no monitor da barra e volta quando você sai |
| **Inicialização** | Opção para iniciar em segundo plano ao entrar no Windows |

## Usar

Abra o executável para mostrar o painel e a personalização. **Concluir** mantém o painel em segundo plano. O menu perto do relógio oferece **Personalizar…** e **Sair**. Use `--sem-menu` para iniciar sem abrir a personalização. O painel se recolhe ao detectar tela cheia no monitor da barra.

Em **Personalizar…**, ative **Iniciar com o Windows** para carregar o painel e o ícone perto do relógio ao entrar na sua conta, com a janela de personalização fechada. A opção começa desativada. Guarde o executável em uma pasta fixa. Se mudar o executável de lugar, desative e reative a opção na nova cópia.

As cores e a opção **Gráficos** são salvas em `%LOCALAPPDATA%\StatsBar\appearance.ini`. Se essa pasta estiver indisponível, o app tenta gravar `StatsBar.appearance.ini` ao lado do executável. **Mostrar painel** e **Preto e branco** duram pela sessão. O app lê contadores locais do Windows e não envia telemetria.

## Compilar

Requer Windows 10 ou 11 x64, Rust 1.85 ou superior e linker nativo da toolchain Windows.

```powershell
cargo build --release --locked --offline
```

O executável compilado fica em `target/release/StatsBar.exe`. O Cargo não precisa baixar crates.

## Verificar o executável

`StatsBar-Rust.exe` está sem assinatura digital. SHA-256 do binário distribuído:

```text
ad88955bec93658ff81303746b347d0d1fee13de331e5af07d8a670da8065983
```
