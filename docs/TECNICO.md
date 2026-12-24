# Documentação técnica

O Liga Borderless é um app para Windows feito em **Rust** com **Tauri 2**. O motor (janelas, perfil, atalho global, bandeja) é Rust. O painel é HTML, CSS e JavaScript puros, empacotados no executável e renderizados pelo **WebView2**.

## Estrutura

| Caminho | Conteúdo |
|---|---|
| `app/src/main.rs` | Liga o motor ao Tauri: comandos do painel, bandeja, atalho global, avisos, trava do mouse |
| `app/src/engine.rs` | Perfil, favoritos, automação, estatísticas, backup, dados do painel |
| `app/src/windows.rs` | APIs Win32: detectar janelas, aplicar e restaurar o modo sem bordas, monitores, cursor, avisos |
| `app/src/installed.rs` | Catálogo das lojas: Steam, Epic, GOG, Ubisoft, EA, Battle.net, Xbox |
| `app/src/online.rs` | Capas online (loja Steam e SteamGridDB) via WinHTTP |
| `app/src/compat.rs` | Instala e remove o mod de compatibilidade |
| `app/src/startup.rs` | "Iniciar com o Windows" (registro `Run` do usuário) |
| `app/src/bin/liga-setup.rs` | Instalador e desinstalador |
| `app/ui/` | Painel (`index.html`, `app.js`, `style.css`, `theme.js`, `i18n.js`) |
| `app/setup/` | Tela e configuração do instalador |
| `app/compat-mod/` | O mod `dinput8.dll` (no_std, 32 e 64 bits) |
| `assets/brand/` | Ícone e logo em vários tamanhos |

## Compilar

Pré-requisitos: [Rust](https://rustup.rs) com os alvos `x86_64-pc-windows-gnu` e `i686-pc-windows-gnu`, MinGW-w64 (`ld.exe` e `windres.exe`) e o Microsoft Edge WebView2. O `build.ps1` também aceita um conjunto de ferramentas local em `app/.toolchain/` (`cargo/`, `rustup/` e `mingw64/`), que tem prioridade sobre o que estiver no `PATH`.

```powershell
.\build.ps1
```

Resultado em `dist/`:

- `liga-borderless/`: o app solto, para testes.
- `Liga-Borderless-Setup-<versão>.exe`: o instalador.

Testes: `cargo test --release --locked --manifest-path app/Cargo.toml`. O teste que baixa uma capa da internet fica marcado como `ignore`; rode com `-- --ignored online`.

## Perfil

Fica em `%LOCALAPPDATA%\LigaGame\perfil.json`, com as capas em `covers\` e `online-covers\`. O cache do WebView do painel fica em `%LOCALAPPDATA%\com.ligagame.desktop`.

## Temas

As cores ficam em variáveis CSS em `app/ui/style.css`: o bloco `:root` tem o tema escuro e `:root[data-theme="light"]` tem o claro. O `app/ui/theme.js` carrega antes da página ser desenhada, para o tema certo valer desde o primeiro quadro. Na troca, o tema novo se espalha num círculo a partir do botão clicado (View Transitions API). No modo Automático, o tema dos aplicativos do Windows é lido do registro (`AppsUseLightTheme`).

## Instalador

O instalador é um segundo executável do mesmo projeto (`liga-setup`), com tela própria em `app/setup/ui/`. A macro `generate_context!` do Tauri lê o `tauri.conf.json` da pasta informada, por isso a configuração dele fica em `app/setup/tauri.conf.json`.

- Instala só para o usuário em `%LOCALAPPDATA%\Programs\Liga Borderless`, sem administrador.
- Os arquivos do app vão anexados ao final do `liga-setup.exe` pelo `build.ps1`, no formato `[programa][arquivos][índice JSON][início u64][tamanho do índice u64]["LBSETUP1"]`.
- A cópia sem anexo, `Desinstalar Liga Borderless.exe`, é o desinstalador. Ela se copia para a pasta temporária, remove o app, os atalhos, o registro, a inicialização automática, os caches e o mod de compatibilidade dos jogos (só arquivos com a marca do app), e agenda a própria remoção ao fechar.
- Cada etapa fica pelo menos 0,75 s na tela, para a animação de progresso ser visível.

## Modo compatibilidade

Alguns jogos desfazem qualquer ajuste externo da janela, como os feitos em Unreal Engine 3. Para eles, o app copia um `dinput8.dll` próprio para a pasta do jogo. O mod repassa o DirectInput para a DLL original do Windows, informa ao jogo uma área de trabalho do tamanho do monitor (trocando só `SystemParametersInfoW` e `GetMonitorInfoW` na tabela de importações) e converte a janela pedida em uma janela sem bordas. Se detectar uma disputa com o jogo (mais de 40 correções em 3 segundos), ele se desliga sozinho.

Regras aplicadas no código:

- O mod só é instalado por pedido explícito no card; a automação nunca o instala.
- A instalação é recusada para jogos online conhecidos e para qualquer jogo com anti-cheat na pasta (Easy Anti-Cheat, BattlEye, PunkBuster, Vanguard e outros).
- Também é recusada se o executável não importar `dinput8.dll` ou se já existir outro `dinput8.dll` na pasta.
- A remoção só apaga arquivos com a marca do Liga Borderless.

## Modo janela

Para jogos que só abrem em tela cheia exclusiva. O mod (`app/window-mod/`) entra como `d3d9.dll` no DirectX 9, forçando a criação e o `Reset` do dispositivo em janela, e como `dinput8.dll` nos jogos que criam a tela pela DXGI, trocando `CreateDXGIFactory` na tabela de importações. Em ambos, deixa a janela sem bordas cobrindo o monitor. Segue os mesmos bloqueios do modo compatibilidade e não sobrescreve arquivos de outros mods. DirectX 8, DirectDraw, OpenGL e Vulkan não são cobertos.

## Capas online

Desligadas por padrão. Para jogos de outras lojas, o app procura o nome na loja Steam (sem chave) e usa a capa vertical oficial. Se não achar e houver uma chave da SteamGridDB (de cada usuário), procura lá, aceitando só nomes iguais ou que comecem com o outro. Só o nome do jogo é enviado; as imagens ficam em cache, e uma busca sem resultado só se repete depois de 7 dias.
