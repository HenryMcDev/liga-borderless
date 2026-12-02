"use strict";

const { invoke } = window.__TAURI__.core;
const byId = (id) => document.getElementById(id);
const english = !(navigator.language || "pt").toLowerCase().startsWith("pt");

const en = {
  "Tela cheia sem bordas em um clique.": "Borderless fullscreen in one click.",
  "Instalar Liga Borderless": "Install Liga Borderless",
  "Desinstalar Liga Borderless": "Uninstall Liga Borderless",
  "Bem-vindo": "Welcome",
  "Atualização": "Update",
  "Instale o Liga Borderless": "Install Liga Borderless",
  "Atualize para a versão {0}": "Update to version {0}",
  "Instalar": "Install",
  "Atualizar": "Update",
  "Um clique, tela cheia": "One click, fullscreen",
  "Remove as bordas e ocupa o monitor inteiro, sem trocar a resolução.": "Removes the borders and fills the whole monitor without changing the resolution.",
  "Encontra seus jogos": "Finds your games",
  "Steam, Epic, GOG, Ubisoft, EA, Battle.net e Xbox.": "Steam, Epic, GOG, Ubisoft, EA, Battle.net and Xbox.",
  "Leve e de código aberto": "Lightweight and open source",
  "Sem anúncios e sem coleta de dados.": "No ads and no data collection.",
  "O Liga Borderless está aberto. Feche pelo menu Sair da bandeja antes de continuar.": "Liga Borderless is open. Close it from the tray's Quit menu before continuing.",
  "Ao instalar, você aceita a": "By installing, you accept the",
  "Personalizar": "Customize",
  "Do seu jeito": "Your way",
  "Pasta de instalação": "Install folder",
  "Alterar": "Change",
  "Atalho na Área de Trabalho": "Desktop shortcut",
  "Iniciar com o Windows": "Start with Windows",
  "Abrir ao concluir": "Open when finished",
  "Instala só para você, sem pedir administrador · {0} MB": "Installs just for you, no administrator needed · {0} MB",
  "Voltar": "Back",
  "Código aberto": "Open source",
  "Licença GPLv2": "GPLv2 license",
  "Ver o código no GitHub": "View the code on GitHub",
  "Desinstalar": "Uninstall",
  "Remover o Liga Borderless?": "Remove Liga Borderless?",
  "Seus jogos não são afetados. Janelas em tela cheia voltam ao normal quando o app fecha.": "Your games aren't affected. Fullscreen windows go back to normal when the app closes.",
  "Apagar também meus dados": "Also delete my data",
  "Lista de jogos, preferências, estatísticas e capas.": "Game list, preferences, statistics and covers.",
  "Cancelar": "Cancel",
  "Instalando": "Installing",
  "Atualizando": "Updating",
  "Desinstalando": "Uninstalling",
  "Preparando": "Preparing",
  "Copiando arquivos": "Copying files",
  "Criando desinstalador": "Creating uninstaller",
  "Criando atalhos": "Creating shortcuts",
  "Registrando no Windows": "Registering with Windows",
  "Removendo arquivos": "Removing files",
  "Removendo atalhos": "Removing shortcuts",
  "Limpando o registro": "Cleaning the registry",
  "Removendo o modo compatibilidade dos jogos": "Removing compatibility mode from games",
  "Apagando cache e dados": "Deleting cache and data",
  "O app e o desinstalador": "The app and the uninstaller",
  "Atalhos do Menu Iniciar e da Área de Trabalho": "Start Menu and Desktop shortcuts",
  "Registro no Windows e inicialização automática": "Windows registration and automatic startup",
  "Cache do painel e do instalador": "Panel and installer cache",
  "Modo compatibilidade em 1 jogo": "Compatibility mode in 1 game",
  "Modo compatibilidade em {0} jogos": "Compatibility mode in {0} games",
  "Lista de jogos, preferências, estatísticas e capas · {0} MB": "Game list, preferences, statistics and covers · {0} MB",
  "Tudo pronto!": "All set!",
  "Abra um jogo e clique em Ativar tela cheia. O Liga Borderless cuida do resto.": "Open a game and click Go fullscreen. Liga Borderless takes care of the rest.",
  "Abrir o Liga Borderless": "Open Liga Borderless",
  "Concluir": "Finish",
  "Desinstalado": "Uninstalled",
  "O Liga Borderless foi removido deste computador. Obrigado por usar!": "Liga Borderless was removed from this computer. Thanks for using it!",
  "Fechar": "Close",
  "Não foi possível continuar": "Couldn't continue",
  "Algo deu errado": "Something went wrong",
  "Tentar de novo": "Try again",
  "Minimizar": "Minimize",
  "O Liga Borderless está aberto. Feche pelo menu Sair da bandeja e tente de novo.": "Liga Borderless is open. Close it from the tray's Quit menu and try again.",
  "Escolha uma pasta dentro de um disco, não a raiz dele.": "Choose a folder inside a drive, not the drive root.",
  "Escolha uma pasta fora da pasta do Windows.": "Choose a folder outside the Windows folder.",
  "Não encontrei o Liga Borderless instalado nesta pasta.": "Liga Borderless isn't installed in this folder.",
  "Pacote corrompido. Baixe o instalador de novo.": "The package is corrupted. Download the installer again.",
  "Pacote ausente.": "This installer doesn't contain the app files. Build it with build.ps1.",
};
const t = (text, ...args) => (english ? en[text] ?? text : text)
  .replace(/\{(\d+)\}/g, (match, index) => args[index] ?? match);

const steps = {
  install: ["Preparando", "Copiando arquivos", "Criando desinstalador", "Criando atalhos", "Registrando no Windows"],
  uninstall: ["Preparando", "Removendo arquivos", "Removendo o modo compatibilidade dos jogos", "Removendo atalhos", "Limpando o registro", "Apagando cache e dados"],
};
let info;
let current = "welcome";
let previous = "welcome";
let lastAction;

function translate() {
  document.documentElement.lang = english ? "en" : "pt-BR";
  for (const node of document.querySelectorAll("[data-i18n]")) node.textContent = t(node.dataset.i18n);
  for (const node of document.querySelectorAll("[aria-label]")) node.setAttribute("aria-label", t(node.getAttribute("aria-label")));
}

function show(page) {
  if (page === "back") page = previous;
  if (page !== current) previous = current;
  current = page;
  for (const section of document.querySelectorAll(".page")) section.hidden = section.dataset.page !== page;
  document.querySelector(`.page[data-page="${page}"] .button.primary, .page[data-page="${page}"] .button.danger`)?.focus();
}

function fail(message) {
  byId("error-text").textContent = t(String(message));
  byId("retry").hidden = !lastAction;
  show("error");
}

async function refreshRunning() {
  const running = await invoke("running");
  byId("running-notice").hidden = !running;
  byId("running-notice-uninstall").hidden = !running;
  return running;
}

function renderSteps(mode) {
  byId("steps").replaceChildren(...steps[mode].map((label) => {
    const item = document.createElement("li");
    item.textContent = t(label);
    return item;
  }));
}

// Acompanha o progresso do app. O número e a barra andam em velocidade suave (no máximo
// ~35% por segundo) em direção ao valor real, e a tela final só aparece depois de 100%.
async function follow(mode) {
  show("progress");
  renderSteps(mode);
  const items = [...byId("steps").children];
  let target = 0;
  let shown = 0;
  let last = performance.now();
  let result;
  await new Promise((resolve) => {
    const frame = (now) => {
      const elapsed = Math.min(100, now - last) / 1000;
      last = now;
      // Velocidade proporcional ao que falta, entre 6% e 35% por segundo.
      const gap = target - shown;
      const speed = Math.min(35, Math.max(6, gap * 4));
      shown = Math.min(target, shown + speed * elapsed);
      byId("percent").textContent = String(Math.floor(shown));
      byId("bar").style.width = `${shown}%`;
      if (result && (result.error || shown >= 99.9)) resolve();
      else requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);
    const poll = async () => {
      const progress = await invoke("progress");
      target = Math.max(target, progress.percent);
      items.forEach((item, index) => {
        item.classList.toggle("done", index < progress.step);
        item.classList.toggle("active", index === progress.step && !progress.done);
      });
      if (progress.done) result = progress;
      else setTimeout(poll, 80);
    };
    void poll();
  });
  if (result.error) return fail(result.error);
  items.forEach((item) => { item.classList.add("done"); item.classList.remove("active"); });
  // Um instante com tudo marcado antes da tela final.
  await new Promise((resolve) => setTimeout(resolve, 550));
  finish(mode);
}

function finish(mode) {
  const installed = mode === "install";
  byId("done-title").textContent = installed ? t("Tudo pronto!") : t("Desinstalado");
  byId("done-text").textContent = installed
    ? t("Abra um jogo e clique em Ativar tela cheia. O Liga Borderless cuida do resto.")
    : t("O Liga Borderless foi removido deste computador. Obrigado por usar!");
  byId("finish").textContent = installed && byId("opt-open").checked ? t("Abrir o Liga Borderless") : t("Concluir");
  show("done");
}

async function install() {
  lastAction = install;
  if (await refreshRunning()) return fail("O Liga Borderless está aberto. Feche pelo menu Sair da bandeja e tente de novo.");
  try {
    await invoke("install", { options: { desktop: byId("opt-desktop").checked, startup: byId("opt-startup").checked } });
    await follow("install");
  } catch (error) {
    fail(error);
  }
}

async function uninstall() {
  lastAction = uninstall;
  if (await refreshRunning()) return fail("O Liga Borderless está aberto. Feche pelo menu Sair da bandeja e tente de novo.");
  try {
    await invoke("uninstall", { removeData: byId("remove-data").checked });
    await follow("uninstall");
  } catch (error) {
    fail(error);
  }
}

const actions = {
  install: () => void install(),
  uninstall: () => void uninstall(),
  retry: () => lastAction && void lastAction(),
  close: () => invoke("window_close"),
  finish: async () => {
    if (info.mode === "install" && byId("opt-open").checked) await invoke("open_app").catch(() => {});
    invoke("window_close");
  },
};

document.addEventListener("click", (event) => {
  const target = event.target.closest("[data-go], [data-action]");
  if (!target) return;
  if (target.dataset.go) show(target.dataset.go);
  else actions[target.dataset.action]?.();
});
byId("titlebar").addEventListener("mousedown", (event) => {
  if (event.button === 0 && !event.target.closest("button")) invoke("window_drag");
});
byId("minimize").addEventListener("click", () => invoke("window_minimize"));
byId("close").addEventListener("click", () => {
  // Fechar no meio da cópia deixaria a instalação pela metade.
  if (current !== "progress") invoke("window_close");
});
byId("change-directory").addEventListener("click", async () => {
  const chosen = await invoke("choose_directory");
  if (chosen) byId("directory").value = chosen;
});
byId("repository").addEventListener("click", () => invoke("open_repository"));
document.querySelector('[data-go="license"]').addEventListener("click", async () => {
  const pre = byId("license-text");
  if (!pre.textContent) pre.textContent = await invoke("license");
});
document.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && ["options", "license"].includes(current)) show("back");
});
document.addEventListener("contextmenu", (event) => event.preventDefault());

async function start() {
  translate();
  info = await invoke("info");
  byId("version").textContent = `v${info.version}`;
  byId("directory").value = info.directory;
  byId("opt-startup").checked = info.startup;
  byId("size-hint").textContent = t("Instala só para você, sem pedir administrador · {0} MB", info.sizeMb.toLocaleString(english ? "en-US" : "pt-BR"));
  const updating = Boolean(info.installedVersion);
  const label = updating ? t("Atualizar") : t("Instalar");
  byId("welcome-install").textContent = label;
  byId("options-install").textContent = label;
  byId("welcome-eyebrow").textContent = updating ? t("Atualização") : t("Bem-vindo");
  byId("welcome-title").textContent = updating ? t("Atualize para a versão {0}", info.version) : t("Instale o Liga Borderless");
  byId("progress-eyebrow").textContent = info.mode === "uninstall" ? t("Desinstalando") : updating ? t("Atualizando") : t("Instalando");
  byId("window-title").textContent = info.mode === "uninstall" ? t("Desinstalar Liga Borderless") : t("Instalar Liga Borderless");
  void refreshRunning();
  if (info.mode === "uninstall") {
    const summary = await invoke("uninstall_summary");
    const mods = byId("removal-mods");
    mods.hidden = summary.mods === 0;
    mods.textContent = summary.mods === 1
      ? t("Modo compatibilidade em 1 jogo")
      : t("Modo compatibilidade em {0} jogos", summary.mods);
    if (summary.dataMb > 0) {
      byId("data-hint").textContent = t("Lista de jogos, preferências, estatísticas e capas · {0} MB",
        summary.dataMb.toLocaleString(english ? "en-US" : "pt-BR"));
    }
  }
  if (info.packageError) {
    fail(info.packageError);
  } else {
    show(info.mode === "uninstall" ? "confirm" : "welcome");
  }
}

void start();
