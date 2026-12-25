# Enki

Um timer pomodoro para macOS e Ubuntu, escrito em Rust com [GPUI](https://gpui.rs) (o framework de UI do Zed) e [wgpu](https://wgpu.rs). A janela é um tanque de água, e o nível é o tempo que falta: o foco esvazia o tanque, a pausa congela a água e o descanso enche tudo de novo com chuva. O layout é inspirado no [Zeron](https://github.com/zeronsh/zeron): cartões arredondados, cor de destaque e imagem de fundo.

![Timer durante um foco](docs/screenshots/timer.jpg)

| | |
| --- | --- |
| ![Pausado: a água congela](docs/screenshots/pausa.jpg) | ![Descanso: chove e o tanque enche](docs/screenshots/descanso.jpg) |
| ![Tema claro](docs/screenshots/timer-claro.jpg) | ![Com imagem de fundo](docs/screenshots/fundo.jpg) |
| ![Tarefas](docs/screenshots/tarefas.jpg) | ![Estatísticas](docs/screenshots/estatisticas.jpg) |
| ![Wrapped](docs/screenshots/wrapped.jpg) | ![Configurações](docs/screenshots/configuracoes.jpg) |
| ![Modo mini, no foco e no descanso](docs/screenshots/mini.jpg) | ![Ubuntu](docs/screenshots/ubuntu.jpg) |

## O que tem

- **Relógio d'água**: o nível da água acompanha o tempo. Com o timer parado, uma escala de 0 a 90 minutos aparece na lateral, e arrastar o nível muda a duração do foco. A água reage ao mouse, ao clique e ao movimento da janela, e espirra quando uma fase termina. Quem preferir pode voltar ao anel de progresso nas configurações.
- **Pérolas do dia**: no fundo do tanque há uma para cada pomodoro da meta. A da vez enche junto com o foco e fecha com uma última gota, e um espaço maior marca onde cai a pausa longa.
- **Timer** com ciclos configuráveis (foco, pausa curta, pausa longa a cada N focos), presets rápidos, extensão de `+5 min` e início automático opcional de pausas e focos.
- **Tarefas**: estimativa em pomodoros (inclusive com atalho `~N`), edição inline, reordenação, tarefa atual vinculada ao timer e contagem automática quando um foco termina.
- **Estatísticas**: foco de hoje, sequência de dias, recorde, gráficos interativos (tubos que enchem com os últimos 7 dias e um lago de bolhas com os últimos 6 meses), histórico de sessões recentes, registro manual e exportação em CSV.
- **Wrapped**: retrospectiva das músicas e artistas mais ouvidos por período (7 dias, mês, ano ou tudo), com filtro para músicas ouvidas durante o foco, em um pôster com a capa e as cores do artista mais ouvido.
- **Barra de menus (macOS) / bandeja (Ubuntu)** com uma gota que esvazia junto com o tempo, o tempo restante e atalhos para iniciar, pausar, pular e reiniciar.
- **Barra de vidro**: as páginas ficam em uma barra pequena na lateral, com a água passando por trás. Ao trocar de página, o destaque vira uma lente, atravessa os ícones entortando cada um e pousa no escolhido, que faz o seu próprio movimento: a água do cronômetro balança, as barras crescem, o disco gira. O nome aparece com o mouse em cima. Recolhida (`⌘/Ctrl + B`), a barra some pela borda e volta quando o mouse chega perto.
- **Modo mini**: janela pequena que flutua sobre as outras.
- **Música tocando agora**: mostra e controla Spotify e Apple Music (macOS) ou qualquer player MPRIS (Linux), sem login e funcionando com conta grátis, com pausa automática opcional nas pausas. A música é um líquido nas cores da capa, que enche o cartão conforme toca: com o mouse em cima aparece o tempo, e clicar ou arrastar pula para outro ponto. Nas outras páginas ela vira uma gota de vidro com a capa, que se abre com o mouse em cima.
- **Aparência**: sistema/claro/escuro, 7 cores de destaque, imagem ou vídeo de fundo (visto através da água) com desfoque, e "usar cores do papel de parede" (o destaque, a água e um leve tom das superfícies vêm da imagem).
- **Vidro líquido**: o vidro é desenhado pelo app, junto com a água, no macOS e no Ubuntu. Ele entorta o que está atrás, separa as cores nas bordas e pega luz nos cantos. Os menus brotam do botão como uma gota, e o que está ligado ou é o atual acende na cor da água. No Ubuntu, os menus e o que mais abre por cima do conteúdo são opacos. Com o relógio d'água desligado, o macOS 26 ou mais novo usa o Liquid Glass do sistema (`NSGlassEffectView`). Quem não gosta de vidro escolhe o material translúcido ou o sólido nas configurações.
- **Qualidade da água**: alta, equilibrada ou econômica (até 60, 40 ou 24 quadros por segundo). A taxa cai sozinha quando a água está calma, em outras páginas e com a janela em segundo plano, e a água para com o timer pausado ou com a janela escondida. O vidro em movimento acompanha a taxa da tela. Com "reduzir movimento", só o nível muda.
- **Feedback tátil**: no trackpad Force Touch do Mac, os botões do timer, o seletor de fase e os interruptores dão um toque, e os sliders das configurações "travam" em cada posição com um clique sentido no dedo.
- Notificações nativas e som ao fim de cada fase.

## Baixar

Os executáveis prontos para **macOS (Apple Silicon)** e **Ubuntu / Linux (x86_64)** ficam disponíveis na aba [Releases](https://github.com/RafaelMouraG/Enki/releases/latest):

### macOS

1. Baixe o `.dmg` na última release e arraste o **Enki.app** para **Aplicativos**.
2. Como o app é assinado ad-hoc (sem conta paga da Apple Developer), remova o aviso de quarentena na primeira vez:

```sh
xattr -cr /Applications/Enki.app
```

### Ubuntu / Debian

Baixe o `.deb` na última release e instale com:

```sh
sudo apt install ./enki-*-linux-amd64.deb
```

Em outras distribuições Linux, baixe o `.tar.gz` com o binário pronto.

## Compilando do código-fonte

Requer Rust estável (`rustup`).

```sh
cargo run --release
```

### macOS

Precisa do Xcode (ou das Command Line Tools). Os shaders Metal são compilados em tempo de execução (feature `runtime_shaders` do GPUI), então o "Metal Toolchain" do Xcode não é necessário.

Para gerar um `Enki.app` com ícone (assinado ad-hoc):

```sh
./scripts/bundle-macos.sh
open target/release/Enki.app
```

Para instalar em `/Applications`, com atalho no Launchpad e no Spotlight (`--dock` também fixa no Dock):

```sh
./scripts/install-macos.sh --dock
```

Na primeira vez que o cartão do Spotify for usado, o macOS pede permissão para o Enki controlar o Spotify.

### Ubuntu

Dependências de build:

```sh
sudo apt install build-essential pkg-config clang libxkbcommon-dev libxkbcommon-x11-dev \
  libwayland-dev libx11-xcb-dev libxcb1-dev libfontconfig-dev libfreetype-dev \
  libvulkan-dev libzstd-dev libssl-dev libdbus-1-dev
```

O GPUI desenha com Vulkan, então o driver de vídeo precisa suportar Vulkan (`mesa-vulkan-drivers` em placas Intel/AMD). Sem uma placa de vídeo de verdade (em uma máquina virtual, por exemplo), o timer volta ao anel de progresso.

Para instalar no seu usuário, com atalho no menu de aplicativos:

```sh
./scripts/install-linux.sh
```

No GNOME com Wayland (padrão do Ubuntu), o modo mini abre como uma janela comum: o Wayland não deixa apps ficarem "sempre por cima" sozinhos. Para fixar, clique com o botão direito na barra de título da janela e escolha "Sempre na frente" (Super + clique arrastando também move a janela). No X11 ele flutua normalmente.

O ícone na bandeja usa o protocolo StatusNotifierItem, exibido pela extensão "AppIndicator" que já vem ativada no Ubuntu. Em um GNOME sem essa extensão, o ícone não aparece; o resto do app funciona normalmente.

## Atalhos

| Ação | Atalho |
| --- | --- |
| Iniciar / pausar | `Espaço` (ou `⌘/Ctrl + Enter`) |
| Pular fase | `S` |
| Reiniciar fase | `R` |
| Timer / Tarefas / Estatísticas / Wrapped | `⌘/Ctrl + 1 / 2 / 3 / 4` |
| Nova tarefa | `⌘/Ctrl + N` |
| Mostrar / recolher a barra lateral | `⌘/Ctrl + B` |
| Modo mini | `⌘/Ctrl + Shift + M` |
| Configurações | `⌘/Ctrl + ,` |

## Onde ficam os dados

| | macOS | Linux |
| --- | --- | --- |
| Configurações | `~/Library/Application Support/Enki/settings.json` | `~/.config/Enki/settings.json` |
| Histórico (SQLite) | `~/Library/Application Support/Enki/enki.db` | `~/.local/share/Enki/enki.db` |
| Cache (fundo, capas) | `~/Library/Caches/Enki` | `~/.cache/Enki` |

`ENKI_HOME=/algum/diretório` coloca tudo em um só lugar, útil para testar sem mexer nos seus dados.

O banco usa UUIDs, `updated_at` e exclusão lógica para que a sincronização entre máquinas possa ser adicionada depois sem migração destrutiva.

## Desenvolvimento

```sh
cargo test     # lógica do timer, banco, cor dominante do fundo, formatação
cargo clippy
```

Em builds de debug, algumas variáveis ajudam a gerar screenshots:

- `ENKI_DEBUG_PAGE=tasks|stats|settings:aparência` abre direto em uma página.
- `ENKI_DEBUG_RUN=1` começa com o timer rodando.
- `ENKI_DEBUG_TASK=<trecho do título>` seleciona uma tarefa.
- `ENKI_DEBUG_MINI=1` abre o modo mini.
- `ENKI_DEBUG_MENU=glass|effect|sound` abre um dropdown das configurações.
- `ENKI_DEBUG_SYNC=1` carrega a imagem de fundo antes do primeiro quadro e desliga animações.
- `ENKI_DEBUG_PLAYING="título|artista|capa.png|segundos|duração"` finge que uma música está tocando. Com várias, separadas por `;`, os botões passam de uma para a outra.
- `ENKI_DEBUG_SCRIPT="wait 800; page tasks; shot /tmp/tarefas.png; quit"` (ou `@arquivo`) dirige a janela principal: cliques, teclas, tamanhos, capturas e gravações. Os comandos estão no topo de `src/debug.rs`; as capturas só funcionam no macOS.
- `ENKI_DEBUG_QUIET=1` abre sem tomar o foco do teclado.
- `ENKI_DEBUG_UNSEEN=1` faz os roteiros funcionarem com a janela coberta ou a tela bloqueada (macOS).
- `ENKI_DEBUG_FPS=1` mostra a taxa de quadros da água.
- `ENKI_DEBUG_SLOW=8` deixa as molas da interface oito vezes mais lentas, para ver as animações de perto.
- `ENKI_DEBUG_SCENE="agua.png state=run minutes=22"` desenha só a água em um arquivo, sem abrir janela.
- `ENKI_DEBUG_SCENE_IMAGES=1` usa no macOS o caminho do Linux, em que o GPUI pinta os quadros da água.
- `ENKI_DEBUG_SCENE_SOFTWARE=1` desenha a água mesmo sem placa de vídeo, bem devagar.

Os shaders ficam em `src/scene/shaders/` e, em debug, são lidos do disco quando o app abre: dá para ajustar a água sem recompilar.

### Estrutura

```
src/
  main.rs        janelas (principal e mini), inicialização
  actions.rs     ações, atalhos e menus
  state.rs       modelo do app: timer, tarefas, estatísticas, serviços
  timer.rs       máquina de estados do pomodoro (lógica pura, testada)
  store.rs       SQLite: tarefas e sessões
  settings.rs    preferências em JSON
  theme.rs       tokens de design (cores, raios, fontes)
  color.rs       cores em OKLCH, para tons que combinam
  motion.rs      molas usadas nas animações
  wallpaper.rs   desfoque e cor dominante da imagem de fundo
  media.rs       "tocando agora" (AppleScript / MPRIS)
  tray.rs        barra de menus / bandeja
  notify.rs      notificações e sons
  native.rs      Liquid Glass, camada da água e feedback tátil (macOS)
  debug.rs       roteiros e capturas para desenvolvimento
  scene/         a água e o vidro: simulação, shaders e a thread que desenha (wgpu)
  ui/            páginas e componentes
```

## Créditos e licença

- **Inspiração visual:** [Zeron](https://github.com/zeronsh/zeron) (apenas inspiração de design e layout; este projeto não é afiliado ao Zeron).
- **Framework de UI:** [GPUI](https://gpui.rs) ([Zed Industries](https://github.com/zed-industries/zed), Apache-2.0) — `src/ui/text_input.rs` é adaptado do exemplo `input.rs` do GPUI.
- **Água:** desenhada com [wgpu](https://github.com/gfx-rs/wgpu) (MIT ou Apache-2.0). A luz no fundo segue o método de cáusticas de [Evan Wallace](https://medium.com/@evanwallace/rendering-realtime-caustics-in-webgl-2a99a29a0b2c).
- **Fonte do relógio e dos títulos:** [M PLUS Rounded 1c](https://fonts.google.com/specimen/M+PLUS+Rounded+1c) (SIL Open Font License 1.1), só com os caracteres usados.
- **Ícones:** desenhados para o Enki. Os sinais simples (✓, ×, +, setas) vêm do [Lucide](https://lucide.dev) (licença ISC; porções derivadas do [Feather](https://feathericons.com), licença MIT), com traço mais grosso.

Distribuído sob a licença **MIT** — veja [LICENSE](LICENSE) e [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
