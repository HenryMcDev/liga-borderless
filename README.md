<div align="center">

<img src="assets/readme/banner.svg" alt="Liga Borderless — tela cheia sem bordas em um clique" width="100%">

<br>

<a href="https://github.com/HenryMcDev/liga-borderless/releases/latest"><img src="https://img.shields.io/github/v/release/HenryMcDev/liga-borderless?style=for-the-badge&label=vers%C3%A3o&color=ff2e45&labelColor=12141a" alt="Versão"></a>
<img src="https://img.shields.io/badge/Windows-10%20%7C%2011-ff2e45?style=for-the-badge&logo=windows11&logoColor=white&labelColor=12141a" alt="Windows 10 e 11">
<img src="https://img.shields.io/badge/feito%20com-Rust%20%2B%20Tauri-ff2e45?style=for-the-badge&logo=rust&logoColor=white&labelColor=12141a" alt="Feito com Rust e Tauri">
<a href="LICENSE"><img src="https://img.shields.io/badge/licen%C3%A7a-GPLv2-ff2e45?style=for-the-badge&labelColor=12141a" alt="Licença GPLv2"></a>

<br><br>

<a href="https://github.com/HenryMcDev/liga-borderless/releases/latest"><img src="https://img.shields.io/badge/%E2%AC%87%EF%B8%8F%20%20Baixar%20para%20Windows-ff2e45?style=for-the-badge&logoColor=white" alt="Baixar para Windows" height="44"></a>

<br><br>

**Jogue em tela cheia sem perder o Alt+Tab.**<br>
O Liga Borderless transforma qualquer jogo em janela em **tela cheia sem bordas** com um clique,<br>
lembra a escolha para as próximas vezes e faz tudo isso quietinho na bandeja.

<br>

[Recursos](#recursos) • [Como funciona](#como-funciona) • [Download](#download) • [Capturas](#capturas) • [Lojas](#lojas) • [Personalize](#personalize) • [Privacidade](#privacidade) • [Perguntas](#perguntas) • [Compilar](#compilar)

</div>

<br>

<a id="recursos"></a>
<img src="assets/readme/titulo-recursos.svg" alt="Recursos" width="100%">

<table>
<tr>
<td width="50%" valign="top">

**⚡ Um clique, tela cheia**<br>
O botão **Ativar tela cheia** tira as bordas, ocupa o monitor inteiro e já deixa o jogo programado para abrir assim sempre.

**🎮 Seus jogos aparecem sozinhos**<br>
Steam, Epic, GOG, Ubisoft Connect, EA app, Battle.net e Xbox/Game Pass, com capas.

**▶️ Jogue direto do app**<br>
O botão **Jogar** abre pela loja certa. Se o jogo estiver programado, ele já abre sem bordas.

**🖥️ Do seu jeito em cada jogo**<br>
Monitor fixo, resolução personalizada centralizada e "manter sempre no topo".

**🖱️ Mouse preso na janela**<br>
Em configurações com vários monitores, o cursor não escapa para a outra tela no meio da partida.

**🧩 Modo compatibilidade**<br>
Para jogos teimosos (como os feitos em Unreal Engine 3) que desfazem o modo sem bordas.

</td>
<td width="50%" valign="top">

**🔁 Automático**<br>
Escolha entre desligado, só os favoritos ou todos os jogos detectados.

**⌨️ Atalho global**<br>
<kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>B</kbd> alterna a tela cheia da janela em foco, até em jogos fora da lista. A combinação é configurável.

**🔔 Bandeja inteligente**<br>
O menu perto do relógio lista os jogos abertos e liga ou desliga a tela cheia de cada um.

**📊 Estatísticas**<br>
Tempo em tela cheia, ativações e ranking dos seus jogos.

**🌗 Claro, escuro e automático**<br>
Com uma transição em círculo a cada troca. O automático segue o tema do Windows.

**💾 Backup e idiomas**<br>
Exporte o perfil com capas para outro PC. Painel em português e inglês.

</td>
</tr>
</table>

<br>

<a id="como-funciona"></a>
<img src="assets/readme/titulo-como-funciona.svg" alt="Como funciona" width="100%">

<div align="center">

| 1️⃣ Abra o jogo | 2️⃣ Clique em **Ativar tela cheia** | 3️⃣ Pronto |
|:---:|:---:|:---:|
| Pelo launcher ou pelo botão **▶ Jogar** do card | As bordas somem e o jogo ocupa o monitor | Nas próximas vezes ele abre em tela cheia sozinho |

</div>

> [!TIP]
> Por que sem bordas em vez da tela cheia exclusiva? Porque o <kbd>Alt</kbd> + <kbd>Tab</kbd> fica instantâneo, o segundo monitor continua utilizável e avisos, Discord e overlays aparecem por cima do jogo sem minimizá-lo.

<br>

<a id="download"></a>
<img src="assets/readme/titulo-download.svg" alt="Download e instalação" width="100%">

1. Baixe o instalador **`Liga-Borderless-Setup-<versão>.exe`** na [página de versões](https://github.com/HenryMcDev/liga-borderless/releases/latest).
2. Abra o instalador e clique em **Instalar**. Em **Personalizar** você escolhe a pasta, o atalho na Área de Trabalho e se o app inicia com o Windows.
3. Pronto: o Liga Borderless abre e já mostra seus jogos.

> [!NOTE]
> **O Windows mostrou "O Windows protegeu o computador"?** Isso é o SmartScreen, que avisa sobre qualquer programa novo sem certificado pago de assinatura. O Liga Borderless é de código aberto: todo o código está neste repositório. Clique em **Mais informações** e depois em **Executar assim mesmo**.

| Requisito | |
|---|---|
| Sistema | Windows 10 ou 11, 64 bits |
| Permissões | Nenhuma: instala só para o seu usuário, sem pedir administrador |
| WebView2 | Já vem no Windows 11 e nas versões atuais do Windows 10 |
| Espaço | Cerca de 16 MB |

**Atualizar:** quando houver versão nova, o botão **Atualizar** aparece no menu lateral, acima da troca de tema. Um clique baixa o instalador, fecha o app, atualiza e abre de novo. Quem tem a 0.1.0 precisa rodar o instalador novo manualmente uma vez.

**Desinstalar:** pelo **Configurações > Aplicativos** do Windows. O desinstalador remove o app, os atalhos, o registro, a inicialização automática, o cache e o modo compatibilidade que tiver sido instalado nos jogos. Os seus dados também saem, se você deixar a opção marcada.

<br>

<a id="capturas"></a>
<img src="assets/readme/titulo-capturas.svg" alt="Capturas de tela" width="100%">

<div align="center">

<img src="assets/readme/app-escuro.png" alt="Meus jogos no tema escuro" width="100%">

<table>
<tr>
<td width="50%"><img src="assets/readme/app-claro.png" alt="Meus jogos no tema claro"></td>
<td width="50%"><img src="assets/readme/app-configuracoes.png" alt="Configurações"></td>
</tr>
<tr>
<td width="50%"><img src="assets/readme/app-estatisticas.png" alt="Estatísticas"></td>
<td width="50%"><img src="assets/readme/instalador.png" alt="Instalador do Liga Borderless"></td>
</tr>
</table>

<sub>Os jogos das capturas são exemplos fictícios.</sub>

</div>

<br>

<a id="lojas"></a>
<img src="assets/readme/titulo-lojas.svg" alt="Lojas suportadas" width="100%">

<div align="center">

| Loja | Detecta os jogos | Botão ▶ Jogar | Capa automática |
|---|:---:|:---:|:---:|
| **Steam** | ✅ | ✅ pela Steam | ✅ |
| **Epic Games** | ✅ | ✅ pela Epic | ✅ com Capas online |
| **GOG** | ✅ | ✅ | ✅ com Capas online |
| **Ubisoft Connect** | ✅ | ✅ pelo Ubisoft Connect | ✅ com Capas online |
| **EA app** | ✅ | ✅ | ✅ com Capas online |
| **Battle.net** | ✅ | ✅ | ✅ com Capas online |
| **Xbox / PC Game Pass** | ✅ | ✅ | ✅ com Capas online |
| **Qualquer outro jogo** | Ao abrir, ou por **Adicionar jogo** | ✅ | Escolha a sua |

</div>

<br>

<a id="personalize"></a>
<img src="assets/readme/titulo-personalize.svg" alt="Personalize" width="100%">

No menu **⋯** de cada jogo:

| Opção | O que faz |
|---|---|
| **Modo de janela** | Preencher o monitor, manter o tamanho, preencher e manter no topo ou **resolução personalizada** centralizada |
| **Monitor** | Fixa em qual tela o jogo fica |
| **Prender o mouse** | O cursor não sai da janela enquanto o jogo está em foco |
| **Escolher capa** | Qualquer imagem PNG ou JPEG |
| **Modo compatibilidade** | Para jogos que desfazem o modo sem bordas |
| **Ocultar jogo** | Tira da lista algo detectado por engano |

Em **Configurações**: iniciar com o Windows, o que o **X** faz (ir para a bandeja ou fechar o app), avisos, atalho global, idioma, tema, capas e backup do perfil.

<br>

<a id="privacidade"></a>
<img src="assets/readme/titulo-privacidade.svg" alt="Privacidade e segurança" width="100%">

- **Sem conta, sem anúncios, sem telemetria.** Tudo fica no seu PC, em `%LOCALAPPDATA%\LigaGame`.
- **O app usa a internet** para baixar capas (Steam, ou Capas online, que vem desligado) e para consultar no GitHub se existe versão nova (ao abrir e uma vez por dia). A atualização só é baixada quando você clica. Nas capas online, só o nome do jogo é enviado.
- **Não mexe dentro dos jogos.** O modo sem bordas muda só o estilo da janela, pelo próprio Windows.
- **O modo compatibilidade é a única exceção** e tem travas no código: só é instalado quando você pede, é recusado em jogos online e em qualquer jogo com anti-cheat (Easy Anti-Cheat, BattlEye, Vanguard e outros) e só remove arquivos com a marca do Liga Borderless.
- **Instala sem administrador** e o desinstalador apaga só o que o instalador criou.

<br>

<a id="perguntas"></a>
<img src="assets/readme/titulo-perguntas.svg" alt="Perguntas frequentes" width="100%">

<details>
<summary><b>Posso usar em jogos online?</b></summary>
<br>
O modo sem bordas só muda o estilo da janela pelo Windows, como você faria arrastando e redimensionando, sem tocar nos arquivos ou na memória do jogo. O modo compatibilidade, que coloca um arquivo na pasta do jogo, é bloqueado em jogos online e com anti-cheat.
</details>

<details>
<summary><b>O jogo voltou a ter bordas sozinho. E agora?</b></summary>
<br>
Alguns jogos refazem a janela o tempo todo. Abra o menu <b>⋯</b> do card e use o <b>Modo compatibilidade</b> (só para jogos single-player).
</details>

<details>
<summary><b>Para que serve deixar o app na bandeja?</b></summary>
<br>
A tela cheia automática acontece quando o jogo abre, e para isso o Liga Borderless precisa estar rodando. Na bandeja ele fica leve e fora do caminho. Se preferir, em <b>Configurações > Ao clicar no X</b> você escolhe <b>Fechar o app</b>.
</details>

<details>
<summary><b>Onde ficam meus dados e como levo para outro PC?</b></summary>
<br>
Em <code>%LOCALAPPDATA%\LigaGame</code>. Use <b>Configurações > Backup > Exportar</b> e depois <b>Importar</b> no outro PC.
</details>

<details>
<summary><b>Como consigo mais capas para jogos fora da Steam?</b></summary>
<br>
Ative <b>Capas online</b> em Configurações. Para ir além do que a Steam tem, crie uma conta grátis na <a href="https://www.steamgriddb.com">SteamGridDB</a>, clique em <b>Pegar chave</b> e cole a sua chave no app.
</details>

<br>

<a id="compilar"></a>
<img src="assets/readme/titulo-compilar.svg" alt="Compilar o código" width="100%">

O app é **Rust + Tauri 2**, com o painel em HTML, CSS e JavaScript puros, sem frameworks. Com o Rust e o MinGW-w64 instalados:

```powershell
git clone https://github.com/HenryMcDev/liga-borderless.git
cd liga-borderless
.\build.ps1
```

O app sai em `dist\liga-borderless\` e o instalador em `dist\Liga-Borderless-Setup-<versão>.exe`. A estrutura do código, os testes e os detalhes de cada parte estão na [documentação técnica](docs/TECNICO.md).

<br>

<a id="licenca"></a>
<img src="assets/readme/titulo-licenca.svg" alt="Licença" width="100%">

Distribuído sob a [GNU General Public License v2.0](LICENSE). Você pode usar, estudar, modificar e redistribuir, desde que mantenha o código aberto sob a mesma licença.

<br>

<details>
<summary>🇺🇸 <b>English</b></summary>
<br>

**Liga Borderless** turns any windowed game into **borderless fullscreen** with one click and remembers it for next time. It finds your games from Steam, Epic, GOG, Ubisoft Connect, EA app, Battle.net and Xbox, launches them, and can pin a game to a monitor, use a custom resolution or keep the mouse inside the window. It lives quietly in the tray, has a global shortcut (<kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>B</kbd>), light, dark and automatic themes, and a fully English interface (**Settings > Language**).

[Download the installer](https://github.com/HenryMcDev/liga-borderless/releases/latest): it installs for your user only, without administrator rights. Windows may show a SmartScreen warning because the app isn't signed with a paid certificate; click **More info > Run anyway**. The source is all here, under GPLv2.

</details>

<div align="center">
<br>
<sub>Feito com ❤️ e muitas horas de jogo · <a href="https://github.com/HenryMcDev/liga-borderless/issues">Reportar um problema</a></sub>
</div>
