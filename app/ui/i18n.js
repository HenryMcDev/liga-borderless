"use strict";

// Tradução do painel. O texto em português é a chave; sem tradução, ele aparece como está.
(() => {
  const stored = localStorage.getItem("ligagame.lang");
  const detected = (navigator.language || "pt").toLowerCase().startsWith("pt") ? "pt" : "en";
  const lang = stored === "pt" || stored === "en" ? stored : detected;

  const en = {
    // Navegação e cabeçalhos
    "Meus jogos": "My games",
    "Estatísticas": "Statistics",
    "Configurações": "Settings",
    "Menu principal": "Main menu",
    "Um clique em Ativar tela cheia deixa o jogo sem bordas agora e em todas as próximas aberturas.":
      "One click on Go fullscreen makes the game borderless now and every time it opens.",
    "Quanto tempo cada jogo passou em tela cheia sem bordas.": "How long each game has spent in borderless fullscreen.",
    "Ajuste a inicialização, o atalho, o idioma e o seu perfil.": "Adjust startup, shortcut, language and your profile.",
    "Adicionar jogo": "Add game",
    "Jogos": "Games",
    "Buscar jogos pelo nome": "Search games by name",
    "Buscar jogos": "Search games",
    "Automático": "Automatic",
    "Modo sem bordas automático": "Automatic borderless mode",
    "Desativado": "Off",
    "Você ativa manualmente.": "You turn it on manually.",
    "Só favoritos": "Favorites only",
    "Usa o modo de janela escolhido para cada favorito.": "Uses the window mode chosen for each favorite.",
    "Todos os jogos detectados": "All detected games",
    "Preenche o monitor com a janela sem bordas.": "Fills the monitor with the borderless window.",
    "Ordenar": "Sort",
    "Ordenar jogos": "Sort games",
    "Abertos e favoritos primeiro": "Open and favorites first",
    "Nome (A–Z)": "Name (A–Z)",
    "Nome (Z–A)": "Name (Z–A)",
    "Ativados mais recentemente": "Most recently activated",
    "Ativados há mais tempo": "Least recently activated",
    "Em execução": "Running",
    "Fechados": "Closed",

    // Cards
    "Jogar": "Play",
    "Jogar · {0}": "Play · {0}",
    "Tela cheia ativa": "Fullscreen on",
    "Aplicando…": "Applying…",
    "Aberto em janela": "Open in a window",
    "Tela cheia ao abrir": "Fullscreen on launch",
    "Regra geral ao abrir": "General rule on launch",
    "Instalado": "Installed",
    "Fechado": "Closed",
    "Sair da tela cheia": "Exit fullscreen",
    "Ativar tela cheia": "Go fullscreen",
    "Desativar": "Turn off",
    "Automático pela regra geral": "Automatic by general rule",
    "Coloca em tela cheia agora e nas próximas aberturas": "Goes fullscreen now and on every launch",
    "Este jogo vai abrir sempre em tela cheia": "This game will always open in fullscreen",
    "Favorito · {0}": "Favorite · {0}",
    "Remover dos favoritos": "Remove from favorites",
    "Adicionar aos favoritos": "Add to favorites",
    "Opções de {0}": "Options for {0}",
    "Opções": "Options",
    "{0} em tela cheia": "{0} fullscreen",
    "1 jogo": "1 game",
    "{0} jogos": "{0} games",
    "Nenhum jogo encontrado com esse nome.": "No game found with that name.",
    "Buscando jogos instalados…": "Looking for installed games…",
    "Abra um jogo ou use Adicionar jogo para localizar seu executável.": "Open a game or use Add game to find its executable.",

    // Mensagens de ações
    "Tela cheia desativada.": "Fullscreen turned off.",
    "{0} em tela cheia. Na próxima abertura será automático.": "{0} is fullscreen. Next launch will be automatic.",
    "Tela cheia automática desligada.": "Automatic fullscreen turned off.",
    "{0} vai abrir em tela cheia.": "{0} will open in fullscreen.",
    "Abrindo {0}…": "Opening {0}…",
    "Removido dos favoritos.": "Removed from favorites.",
    "Adicionado aos favoritos.": "Added to favorites.",
    "{0} foi adicionado aos favoritos.": "{0} was added to favorites.",
    "Automação atualizada.": "Automation updated.",
    "Capa atualizada.": "Cover updated.",
    "Modo salvo para a próxima ativação.": "Mode saved for the next activation.",
    "Resolução {0}×{1} salva para a próxima ativação.": "Resolution {0}×{1} saved for the next activation.",
    "Monitor salvo para a próxima ativação.": "Monitor saved for the next activation.",
    "O mouse ficará preso na janela do jogo.": "The mouse will stay inside the game window.",
    "O mouse está livre de novo.": "The mouse is free again.",
    "{0} foi ocultado. Mostre de novo em Configurações.": "{0} was hidden. Show it again in Settings.",
    "{0} voltou para a lista.": "{0} is back on the list.",
    "Mod instalado. Abra o jogo novamente para aplicar.": "Mod installed. Reopen the game to apply it.",
    "Mod removido da pasta do jogo.": "Mod removed from the game folder.",
    "Atalho alterado para {0}.": "Shortcut changed to {0}.",
    "Atalho padrão restaurado.": "Default shortcut restored.",
    "Perfil exportado.": "Profile exported.",
    "Perfil importado.": "Profile imported.",

    // Opções do jogo
    "Fechar opções": "Close options",
    "{0} ativações": "{0} activations",
    "Modo de janela na próxima ativação": "Window mode on next activation",
    "Preencher o monitor": "Fill the monitor",
    "Ocupa toda a tela e permite alternar entre apps.": "Covers the whole screen and lets you switch between apps.",
    "Manter o tamanho da janela": "Keep the window size",
    "Remove as bordas e mantém o tamanho atual.": "Removes the borders and keeps the current size.",
    "Preencher e manter no topo": "Fill and keep on top",
    "Ocupa toda a tela e fica acima das janelas comuns.": "Covers the whole screen and stays above regular windows.",
    "Resolução personalizada": "Custom resolution",
    "Remove as bordas e centraliza no tamanho que você escolher.": "Removes the borders and centers it at the size you choose.",
    "Largura": "Width",
    "Altura": "Height",
    "Salvar": "Save",
    "Monitor": "Monitor",
    "Onde a janela estiver": "Wherever the window is",
    "Monitor {0}": "Monitor {0}",
    "principal": "primary",
    "{0} (desconectado)": "{0} (disconnected)",
    "Prender o mouse na janela": "Keep the mouse inside the window",
    "O cursor não escapa para outro monitor enquanto o jogo está em foco.": "The cursor can't slip to another monitor while the game is focused.",
    "Escolher capa": "Choose cover",
    "Ocultar jogo": "Hide game",
    "Modo compatibilidade": "Compatibility mode",
    "Este é um jogo single-player. Entendo que o mod fica na pasta do jogo e nunca deve ser usado em jogos online.":
      "This is a single-player game. I understand the mod stays in the game folder and must never be used in online games.",
    "O mod está na pasta do jogo e mantém a janela sem bordas por dentro dele. Remova se o jogo apresentar problemas.":
      "The mod is in the game folder and keeps the window borderless from inside the game. Remove it if the game has problems.",
    "Para jogos que desfazem o modo sem bordas, como os feitos em Unreal Engine 3. Instala um mod na pasta do jogo, que passa a abrir sempre em tela cheia sem bordas. Jogos online e com anti-cheat são bloqueados.":
      "For games that undo borderless mode, such as Unreal Engine 3 games. Installs a mod in the game folder so it always opens in borderless fullscreen. Online games and games with anti-cheat are blocked.",
    "Remover mod": "Remove mod",
    "Instalar mod": "Install mod",

    // Estatísticas
    "Tempo em tela cheia": "Time in fullscreen",
    "Ativações": "Activations",
    "Jogos usados": "Games used",
    "Mais jogado": "Most played",
    "Tempo por jogo": "Time per game",
    "Use a tela cheia em algum jogo para ver as estatísticas.": "Use fullscreen in a game to see statistics.",

    // Configurações
    "Geral": "General",
    "Iniciar com o Windows": "Start with Windows",
    "Abre ao entrar na sua conta.": "Opens when you sign in.",
    "Iniciar na bandeja": "Start in the tray",
    "Começa oculto, perto do relógio.": "Starts hidden, near the clock.",
    "Ao clicar no X": "When clicking X",
    "Na bandeja, os jogos continuam sendo detectados.": "In the tray, games keep being detected.",
    "Ir para a bandeja": "Go to the tray",
    "Fechar o app": "Quit the app",
    "O X agora leva o app para a bandeja.": "The X now sends the app to the tray.",
    "O X agora fecha o app.": "The X now quits the app.",
    "Avisos do Windows": "Windows notifications",
    "Avisa quando a automação ativa a tela cheia.": "Lets you know when automation turns on fullscreen.",
    "Atalho global": "Global shortcut",
    "Clique e pressione a combinação.": "Click and press the combination.",
    "Padrão": "Default",
    "Pressione a combinação…": "Press the combination…",
    "Use Ctrl, Alt ou Shift com uma tecla": "Use Ctrl, Alt or Shift with a key",
    "Idioma": "Language",
    "Aparência": "Appearance",
    "Tema": "Theme",
    "Automático segue o tema do Windows.": "Automatic follows the Windows theme.",
    "Claro": "Light",
    "Escuro": "Dark",    "Capas da Steam": "Steam covers",
    "Arte oficial dos jogos da Steam.": "Official art for Steam games.",
    "Capas online": "Online covers",
    "Busca capas de outras lojas pelo nome do jogo.": "Finds covers for other stores by game name.",
    "Chave da SteamGridDB": "SteamGridDB key",
    "opcional": "optional",
    "Encontra capas que não estão na Steam.": "Finds covers that aren't on Steam.",
    "Cole a chave aqui": "Paste the key here",
    "Chave salva ••••••••": "Key saved ••••••••",
    "Remover": "Remove",
    "Pegar chave": "Get key",
    "Conferindo a chave…": "Checking the key…",
    "Chave da SteamGridDB salva. Buscando as capas que faltavam…": "SteamGridDB key saved. Fetching missing covers…",
    "Chave da SteamGridDB removida.": "SteamGridDB key removed.",
    "Essa não parece uma chave da SteamGridDB. Copie a chave inteira da página de API.":
      "That doesn't look like a SteamGridDB key. Copy the whole key from the API page.",
    "A SteamGridDB recusou essa chave. Confira se copiou a chave inteira.": "SteamGridDB rejected that key. Check that you copied all of it.",
    "Mostra seu progresso no menu lateral.": "Shows your progress in the sidebar.",
    "Biblioteca e perfil": "Library and profile",
    "Jogos instalados": "Installed games",
    "A lista se atualiza sozinha.": "The list refreshes on its own.",
    "Procurar agora": "Scan now",
    "Buscando…": "Searching…",
    "Jogos ocultos": "Hidden games",
    "Nenhum. Oculte pelo menu ⋯ do card.": "None. Hide one from a card's ⋯ menu.",
    "1 jogo oculto.": "1 hidden game.",
    "{0} jogos ocultos.": "{0} hidden games.",
    "Mostrar": "Show",
    "Backup": "Backup",
    "Jogos, preferências e capas em um arquivo.": "Games, preferences and covers in one file.",
    "Exportar": "Export",
    "Importar": "Import",
    "Versão": "Version",
    "Verificar": "Check",
    "Atualizar": "Update",
    "Atualizar agora": "Update now",
    "Depois": "Later",
    "Abrir página": "Open page",
    "Baixando a atualização…": "Downloading the update…",
    "O download veio corrompido. Tente de novo.": "The download was corrupted. Try again.",
    "Não foi possível conferir o instalador. Baixe pela página de releases.": "Couldn't verify the installer. Download it from the releases page.",
    "Verificando…": "Checking…",
    "Nenhuma versão publicada ainda.": "No release published yet.",
    "Nova versão {0} disponível.": "New version {0} available.",
    "Você está na versão mais recente.": "You're on the latest version.",
    "Não foi possível verificar: {0}": "Couldn't check: {0}",
    "Sair do app": "Quit the app",
    "Restaura as janelas e fecha a bandeja.": "Restores the windows and closes the tray.",
    "Sair": "Quit",
    "{0} na janela em foco": "{0} on the focused window",
    "Atalho global indisponível": "Global shortcut unavailable",

    // Erros do motor
    "Abra a janela antes de ativar o modo sem borda.": "Open the window before turning on borderless mode.",
    "A janela ou o perfil não está mais disponível.": "The window or profile is no longer available.",
    "A janela do jogo está ocupada. Aguarde o carregamento e tente novamente.": "The game window is busy. Wait for it to load and try again.",
    "A janela foi fechada.": "The window was closed.",
    "Atualize a lista para localizar este jogo.": "Refresh the list to find this game.",
    "Selecione um executável na pasta deste jogo.": "Select an executable in this game's folder.",
    "O executável deste jogo não foi encontrado. Use Adicionar jogo para localizá-lo.": "This game's executable wasn't found. Use Add game to locate it.",
    "O executável deste jogo não foi identificado. Use Adicionar jogo para localizá-lo.": "This game's executable couldn't be identified. Use Add game to locate it.",
    "Atalho inválido. Use ao menos Ctrl, Alt ou Shift com uma tecla.": "Invalid shortcut. Use at least Ctrl, Alt or Shift with a key.",
    "Esse atalho já está em uso por outro programa. Escolha outra combinação.": "That shortcut is already used by another program. Pick another combination.",
    "Use uma resolução entre 320×200 e 16384×16384.": "Use a resolution between 320×200 and 16384×16384.",
    "O arquivo não é um perfil do Liga Borderless.": "The file isn't a Liga Borderless profile.",
    "O arquivo é grande demais para ser um perfil.": "The file is too large to be a profile.",
    "O Windows negou o ajuste da janela. Verifique se o jogo e o Liga Borderless foram abertos com o mesmo nível de privilégio.":
      "Windows denied the window change. Check that the game and Liga Borderless run with the same privilege level.",
  };

  const format = (value, args) => value.replace(/\{(\d+)\}/g, (match, index) => (args[index] ?? match));

  function t(value, ...args) {
    const source = String(value);
    return format(lang === "en" ? en[source] ?? source : source, args);
  }

  function translateTree(root) {
    if (lang !== "en") return;
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    const nodes = [];
    while (walker.nextNode()) nodes.push(walker.currentNode);
    for (const node of nodes) {
      const trimmed = node.nodeValue.trim();
      if (trimmed && en[trimmed]) node.nodeValue = node.nodeValue.replace(trimmed, en[trimmed]);
    }
    for (const element of root.querySelectorAll("[placeholder], [aria-label], [title]")) {
      for (const attribute of ["placeholder", "aria-label", "title"]) {
        const current = element.getAttribute(attribute);
        if (current && en[current]) element.setAttribute(attribute, en[current]);
      }
    }
  }

  document.documentElement.lang = lang === "en" ? "en" : "pt-BR";
  window.i18n = {
    t,
    translateTree,
    language: () => lang,
    setLanguage: (value) => localStorage.setItem("ligagame.lang", value),
  };
})();
