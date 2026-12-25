<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="brand/alesska-lockup.svg" />
    <source media="(prefers-color-scheme: light)" srcset="brand/alesska-lockup-dark.svg" />
    <img alt="Alesska" src="brand/alesska-lockup.svg" width="360" />
  </picture>
</p>

<p align="center">
  <strong>Play beyond the baseline.</strong><br />
  Launcher e runtime para Windows x64 focado em estabilidade, desempenho mensurável e instalação simples.
</p>

<p align="center">
  <a href="https://git.gtahub.pk/Corazzione/Alesska/releases"><img alt="Release" src="https://img.shields.io/badge/release-v1.0.0-8B5CF6?style=flat-square" /></a>
  <img alt="Plataforma" src="https://img.shields.io/badge/plataforma-Windows%20x64-151221?style=flat-square&amp;labelColor=302A40" />
  <a href="https://git.gtahub.pk/Corazzione/Alesska/src/branch/main/LICENSE"><img alt="Licença" src="https://img.shields.io/badge/licença-GPL--3.0--or--later-67E8F9?style=flat-square&amp;labelColor=151221" /></a>
  <a href="https://ko-fi.com/corazoniv"><img alt="Apoiar no Ko-fi" src="https://img.shields.io/badge/Ko--fi-corazoniv-FF5A16?style=flat-square&amp;labelColor=151221" /></a>
</p>

<p align="center">
  <a href="https://git.gtahub.pk/Corazzione/Alesska/src/branch/main/README.md">English</a> ·
  <a href="https://git.gtahub.pk/Corazzione/Alesska/src/branch/main/CREDITS.md">Créditos</a> ·
  <a href="https://git.gtahub.pk/Corazzione/Alesska/src/branch/main/CHANGELOG.md">Changelog</a> ·
  <a href="https://git.gtahub.pk/Corazzione/Alesska/releases">Releases</a> ·
  <a href="https://git.gtahub.pk/Corazzione/Alesska/issues">Issues</a> ·
  <a href="https://ko-fi.com/corazoniv">Ko-fi</a>
</p>

---

> [!CAUTION]
> **Downloads oficiais apenas:** baixe o Alesska somente em **[git.gtahub.pk/Corazzione/Alesska/releases](https://git.gtahub.pk/Corazzione/Alesska/releases)**. Nunca baixe pacotes de links aleatórios.

**Não inclui arquivos do jogo.** Este repositório e suas releases **não** contêm arquivos, código, assets, saves, caches ou binários proprietários de SDKs. Use sua própria cópia do título de Xbox Series. O Alesska é um projeto independente da comunidade, sem vínculo com desenvolvedora ou publicadora do jogo.

## Como instalar (Rápido e Fácil)

Escolha **ou** o instalador guiado (recomendado para a maioria das pessoas) **ou** o ZIP portátil.

### Opção 1 — Instalador Fácil do Windows (Recomendado)

1. Entre em **[Releases](https://git.gtahub.pk/Corazzione/Alesska/releases)** e baixe o **`Alesska-Setup.exe`**.
2. Dê dois cliques em **`Alesska-Setup.exe`** — não precisa de senha de administrador.
3. Na tela de componentes, mantenha **Desktop Shortcut** (atalho na Área de Trabalho) e **Start Menu Shortcut** (Menu Iniciar) marcados se quiser acesso rápido.
4. Clique em **Install** (Instalar).
5. Deixe **Launch Alesska** marcado e clique em **Finish** (Concluir).

### Opção 2 — ZIP Portátil (Sem instalador)

1. Entre em **[Releases](https://git.gtahub.pk/Corazzione/Alesska/releases)** e baixe o **`alesska-win64.zip`**.
2. Clique com o botão direito em **`alesska-win64.zip`** → **Extrair tudo…** e escolha uma pasta normal **fora** da pasta do jogo (ex.: `C:\Games\Alesska`).
   - **Não** execute de dentro do arquivo ZIP.
3. Abra a pasta extraída e dê dois cliques em **`Alesska-Launcher.exe`**.
4. Quer um atalho? Dentro do launcher, vá em **Configurações → Launcher** e crie o atalho na Área de Trabalho com 1 clique.
   - Para manter todas as configurações dentro da mesma pasta (modo portátil), crie um arquivo vazio chamado `alesska-portable.txt` ao lado de `Alesska-Launcher.exe`.

## Primeira configuração (3 passos simples)

1. **Escolha a pasta do jogo:** quando o Alesska abrir, selecione a pasta onde está o arquivo `game_scarlett_master.exe`.
2. **Baixe os runtimes necessários:** abra a aba **Sistema** → **Runtimes** e clique em **Instalar recomendados**. O Alesska baixa e verifica automaticamente o Agility SDK, SDL3 e os componentes de upscaling para sua placa de vídeo.
3. **Clique em Jogar:** volte para a aba **Jogar** e aperte **Jogar**.

## Atalhos dentro do jogo

| Tecla | O que faz |
| --- | --- |
| **F9** | Mostra / alterna / esconde o overlay **Alesska** de FPS e frame time (Compacto → Gráfico completo → Desligado). |
| **F10** | Abre o menu de configurações em tempo real (Gráficos, Tela, Controles, DualSense, Avançado). |
| **F11** | Dispensa ou alterna alertas de desempenho. |
| **F7** | Liga/desliga câmera em primeira pessoa (quando ativada em builds compatíveis). |

## O que eu preciso?

- **Windows 10 ou 11 (64 bits)** e processador moderno com AVX2 (`x86-64-v3`).
- **Placa de vídeo (8 GB+ de VRAM recomendado):** **NVIDIA RTX** (recomendado) ou **AMD Radeon RX 6000+ (RDNA 2+)** com Direct3D 12 Enhanced Barriers e Shader Model 6.6.
  - Suporte AMD Radeon é experimental — se algum driver fechar na primeira tentativa, desligue FSR e frame generation em **Configurações → Gráficos**.
- **WebView2 Runtime:** já vem no Windows 11 e Windows 10 atualizado (se faltar, instale o Microsoft Edge WebView2 Evergreen Runtime).

## Dúvidas comuns (para iniciantes)

- **Aviso do Windows SmartScreen:** como o Alesska é um projeto open-source independente sem certificado pago EV, o Windows pode mostrar *"O Windows protegeu seu computador"*. Confira se você baixou do link oficial do GTA Hub acima e clique em **Mais informações → Executar assim mesmo**.
- **Tela preta ou fecha logo ao abrir:** abra a aba **Sistema** no launcher e confira os avisos em amarelo/vermelho (principalmente **arquivo de paginação / memória virtual** e **driver de vídeo**). Depois clique em **Verificar tudo novamente**.
- **Engasgos nos primeiros minutos:** os shaders são compilados enquanto você joga (*"Preparing shaders"* aparece no overlay F9). Os travamentos diminuem sozinhos quando terminar.

<details>
<summary><strong>Avançado: verificação SHA-256 e Linha de Comando</strong></summary>

Confira o hash do arquivo baixado com o `SHA256SUMS.txt` da mesma release:

```powershell
Get-FileHash -Algorithm SHA256 .\Alesska-Setup.exe
Get-FileHash -Algorithm SHA256 .\alesska-win64.zip
```

Execução direta sem o launcher gráfico:

```powershell
.\scripts\get-runtimes.ps1 -Components D3D12,DLSS,Streamline,MFG,FSR,SDL3
$env:LARP_RESOLUTION = '1920x1080'
$env:LARP_FRAME_RATE = '60'
.\alesska.exe run 'F:\Games\Xbox Series Title\game_scarlett_master.exe' --execute --console series-s
```

Use `.\alesska.exe config` para ver as pastas de dados e cache. Instruções experimentais para Linux estão em [linux/README.md](../linux/README.md).
</details>

## Construído com a comunidade

O Alesska se apoia em engenharia aberta da comunidade. Os créditos completos dos projetos base, contribuidores e bibliotecas de terceiros estão em [CREDITS.md](../CREDITS.md).

## Identidade visual

| Token | Hex | Uso |
| --- | --- | --- |
| Alesska Violet | `#8B5CF6` | Identidade e estados ativos |
| Action Lilac | `#A78BFA` | Ações principais no tema escuro |
| Launch Cyan | `#67E8F9` | Foco e seta de lançamento |
| Night | `#0A0713` | Fundo base |
| Elevated | `#151221` | Painéis e navegação |
| Text | `#F5F3FF` | Tipografia principal |

## Apoio e Licença

Apoie builds, testes de compatibilidade e hospedagem das releases no [Ko-fi (corazoniv)](https://ko-fi.com/corazoniv). Reporte problemas com diagnóstico redigido em [Issues](https://git.gtahub.pk/Corazzione/Alesska/issues).

Distribuído sob **GPL-3.0-or-later** — veja [LICENSE](../LICENSE).
