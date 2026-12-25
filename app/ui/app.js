"use strict";

const byId = (id) => document.getElementById(id);
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const { t, language, setLanguage, translateTree } = window.i18n;
const locale = language() === "en" ? "en-US" : "pt-BR";
const DEFAULT_SHORTCUT = "Ctrl+Alt+B";
const cardElements = new Map();
const iconCache = new Map();
const coverCache = new Map();
const animations = new WeakMap();
let panel = null;
let installed = [];
let catalogueStatus = "idle";
let catalogueError = "";
let dashboard;
let dialogEntry;
let pending = false;
let refreshing = false;
let revision = 0;
let displayedError;
let announcement;
let languageSynced = false;
// Muda quando a chave da SteamGridDB muda, para buscar de novo as capas que faltavam.
let coverEpoch = 0;

translateTree(document.body);
translateTree(byId("card-template").content);

function picker(id, onSelect) {
  const control = byId(id);
  const trigger = control.querySelector(".picker-trigger");
  const panel = control.querySelector(".picker-options");
  const options = [...panel.querySelectorAll("[data-value]")];
  const setOpen = (open) => {
    trigger.setAttribute("aria-expanded", String(open));
    panel.inert = !open;
  };
  trigger.addEventListener("click", () => setOpen(panel.inert));
  const select = (value) => {
    const selected = options.find((option) => option.dataset.value === String(value)) ?? options[0];
    text(trigger.querySelector("[data-selection]"), selected.firstChild.textContent.trim());
    for (const option of options) {
      option.setAttribute("aria-pressed", String(option === selected));
    }
    return selected.dataset.value;
  };
  for (const option of options) {
    option.addEventListener("click", () => {
      setOpen(false);
      trigger.focus();
      onSelect(option.dataset.value);
    });
  }
  document.addEventListener("click", (event) => {
    if (!control.contains(event.target)) setOpen(false);
  });
  control.addEventListener("focusout", (event) => {
    if (!control.contains(event.relatedTarget)) setOpen(false);
  });
  control.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && !panel.inert) {
      event.preventDefault();
      setOpen(false);
      trigger.focus();
    }
  });
  return select;
}

function sessionTime(item) {
  const value = /^\/Date\((-?\d+)(?:[+-]\d{4})?\)\/$/.exec(item?.lastSession ?? "");
  return value ? Number(value[1]) : null;
}

function formatSession(item) {
  const timestamp = sessionTime(item);
  const session = timestamp === null ? null : new Date(timestamp);
  return session && Number.isFinite(session.valueOf()) ? session.toLocaleString(locale) : "";
}

function formatDuration(seconds) {
  const minutes = Math.floor(seconds / 60);
  const hours = Math.floor(minutes / 60);
  return hours > 0 ? `${hours} h ${minutes % 60} min` : `${minutes} min`;
}

function text(node, value) {
  if (node.textContent !== String(value)) node.textContent = value;
}

function notify(message, error = false) {
  const output = byId("message");
  clearTimeout(announcement);
  text(output, error ? t(message) : message);
  // Com o menu do jogo aberto, o erro aparece também dentro dele.
  if (error && byId("card-dialog").open) text(byId("dialog-message"), t(message));
  output.classList.toggle("error", error);
  if (message) announcement = setTimeout(() => text(output, ""), error ? 8000 : 3500);
}

function currentCard(id) {
  return [...dashboard.live, ...dashboard.library].find((card) => card.id === id);
}

function dialogItem() {
  const saved = dialogEntry?.item;
  return (saved && currentCard(saved.id)) ?? saved;
}

async function refresh() {
  if (refreshing || pending || document.hidden) return;
  refreshing = true;
  const requestedRevision = revision;
  try {
    const next = await invoke("dashboard");
    if (requestedRevision !== revision) return;
    dashboard = next;
    syncLanguage();
    render();
    if (next.error && displayedError !== next.error) {
      displayedError = next.error;
      notify(next.error, true);
    }
  } catch (error) {
    if (requestedRevision === revision) notify(String(error), true);
  } finally {
    refreshing = false;
  }
}

// O tema fica no perfil (para a barra de título ao abrir) e no navegador (primeira pintura).
// Na primeira leitura do perfil, o perfil vence; sem tema salvo, o do navegador é enviado.
let themeSynced = false;
function syncTheme() {
  window.theme.setSystem(dashboard.systemTheme);
  if (!themeSynced) {
    themeSynced = true;
    if (dashboard.theme && dashboard.theme !== window.theme.mode()) window.theme.set(dashboard.theme);
    else if (!dashboard.theme) void invoke("change", { action: { type: "theme", value: window.theme.mode() } }).catch(() => {});
  }
  for (const button of document.querySelectorAll("[data-theme-option]")) {
    button.setAttribute("aria-pressed", String(button.dataset.themeOption === window.theme.mode()));
  }
}

// O idioma fica no perfil (para a bandeja e os avisos) e no navegador (para a primeira
// pintura). Se os dois divergirem, o perfil vence.
function syncLanguage() {
  if (languageSynced) return;
  languageSynced = true;
  if (dashboard.language && dashboard.language !== language()) {
    setLanguage(dashboard.language);
    location.reload();
  } else if (!dashboard.language) {
    void invoke("change", { action: { type: "language", value: language() } }).catch(() => {});
  }
}

// Executa os comandos em ordem, como uma única operação: para no primeiro erro.
async function sequence(steps, success) {
  if (pending) return;
  pending = true;
  revision += 1;
  let next;
  try {
    for (const [command, payload] of steps.filter(Boolean)) {
      const result = await invoke(command, payload);
      if (result) {
        next = result;
        dashboard = next;
        render();
      }
    }
    if (success && next) notify(success);
    return next;
  } catch (error) {
    notify(String(error), true);
  } finally {
    pending = false;
    void refresh();
  }
}

function request(command, payload, success) {
  return sequence([[command, payload]], success);
}

function change(action, success) {
  return request("change", { action }, success);
}

const changeStep = (action) => ["change", { action }];

// Um clique faz tudo: liga a tela cheia agora (se o jogo estiver aberto) e
// memoriza a escolha para as próximas aberturas. O mesmo botão desfaz ambos.
// Só fica sem bordas com o mod: já se sabia (needsCompat) ou o jogo desfez tudo (stuck).
// A Compatibilidade só libera depois de a pessoa confirmar que joga offline.
function updateAsk() {
  const mod = byId("ask-compat").checked || byId("ask-window").checked;
  byId("ask-risk").hidden = !mod;
  byId("ask-activate").disabled = mod && !byId("ask-offline").checked;
}

// Modo janela e tela cheia automática andam juntos: o mod abre o jogo sem bordas e a
// automação deixa o app cuidar do que depende dele, como prender o mouse.
function windowModeSteps(item, autoId, value) {
  return [
    changeStep({ type: "windowMode", id: item.id, value }),
    value
      ? !autoId && changeStep({ type: "gameAutomation", id: item.id, value: true })
      : autoId && changeStep({ type: "gameAutomation", id: autoId, value: false }),
  ];
}

function needsHelp(item) {
  return Boolean(item && !item.compat && (item.needsCompat || item.stuck));
}

const modeKey = (item) => `ligagame.mode.${normalizePath(item.path) ?? item.key}`;
const chosenMode = (item) => localStorage.getItem(modeKey(item));

async function oneClick(entry) {
  let { row } = entry;
  // Registra o jogo instalado antes, para saber se ele precisa do mod.
  if (!row.item && row.game) {
    await request("add_installed_game", { id: row.game.id, optionsOnly: true });
    row = cardElements.get(row.id)?.row ?? row;
    if (!row.item) return;
  }
  const item = row.item && (currentCard(row.item.id) ?? row.item);
  if (needsHelp(item)) {
    void openOptions(row);
    return;
  }
  // Com o mod ligado, o mesmo botão o desliga.
  if (item?.windowMode === true) {
    entry.node.setAttribute("aria-busy", "true");
    try {
      await sequence(windowModeSteps(item, row.autoId, false), t("Modo janela desligado. O jogo volta a abrir como antes."));
    } finally {
      entry.node.removeAttribute("aria-busy");
    }
    return;
  }
  // Na primeira ativação, pergunta o modo quando o mod pode ser instalado no jogo.
  const deactivating = item?.open ? item.managed : Boolean(item && row.autoId);
  if (item && !deactivating && !item.compat && (item.windowMode === false
      ? chosenMode(item) !== "standard"
      : !chosenMode(item) && await invoke("compat_available", { id: item.id }).catch(() => false))) {
    await openOptions(row, true);
    return;
  }
  entry.node.setAttribute("aria-busy", "true");
  try {
    if (item?.emulator && !item.playing && !item.managed) {
      // Sem jogo, só liga ou desliga a regra: o menu do emulador continua em janela.
      await change({ type: "gameAutomation", id: row.autoId ?? item.id, value: !row.autoId },
        row.autoId ? t("Tela cheia automática desligada.") : t("Os jogos do {0} vão abrir em tela cheia.", row.title));
    } else if (item?.open && item.managed) {
      await sequence([
        changeStep({ type: "toggle", id: item.id }),
        row.autoId && changeStep({ type: "gameAutomation", id: row.autoId, value: false }),
      ], t("Tela cheia desativada."));
    } else if (item?.open) {
      await sequence([
        changeStep({ type: "toggle", id: item.id }),
        !row.autoId && changeStep({ type: "gameAutomation", id: item.id, value: true }),
      ], t("{0} em tela cheia. Na próxima abertura será automático.", row.title));
    } else if (item) {
      await change({ type: "gameAutomation", id: row.autoId ?? item.id, value: !row.autoId },
        row.autoId ? t("Tela cheia automática desligada.") : t("{0} vai abrir em tela cheia.", row.title));
    } else if (row.game) {
      await request("add_installed_game", { id: row.game.id, configureAutomation: true },
        t("{0} vai abrir em tela cheia.", row.title));
    }
    // O jogo lê a resolução só ao abrir.
    const updated = item && currentCard(item.id);
    if (item?.open && !item.managed && updated?.resolutionPending) {
      notify(t("Feche o jogo e abra de novo para ele usar a resolução do monitor."));
    }
  } finally {
    entry.node.removeAttribute("aria-busy");
  }
}

async function launch(entry) {
  const { item, game, title } = entry.row;
  entry.play.disabled = true;
  entry.launching = true;
  try {
    await invoke("launch_game", { gameId: game?.id ?? null, itemId: item?.id ?? null });
    notify(t("Abrindo {0}…", title));
  } catch (error) {
    notify(String(error), true);
  } finally {
    setTimeout(() => {
      entry.launching = false;
      entry.play.disabled = Boolean(entry.row.item?.open);
    }, 3000);
  }
}

async function openOptions(row, choosing = false, windowChosen = false) {
  // Jogo instalado que nunca foi usado: registra no perfil para ter o que configurar.
  if (!row.item && row.game) {
    await request("add_installed_game", { id: row.game.id, optionsOnly: true });
    row = cardElements.get(row.id)?.row ?? row;
  }
  const { item, title } = row;
  dialogEntry = row;
  text(byId("dialog-title"), title);
  renderHero(row);
  const stuck = Boolean(item && (choosing || needsHelp(dialogItem())));
  byId("card-dialog").classList.toggle("asking", stuck);
  if (stuck) {
    text(byId("dialog-title"), choosing ? t("Ativar tela cheia") : t("Este jogo requer o modo Compatibilidade"));
    text(byId("ask-game"), title);
    byId("ask-options").hidden = !choosing;
    // Jogos que aceitam o Modo janela recebem essa escolha no lugar da Compatibilidade.
    const windowChoice = choosing && dialogItem().windowMode === false;
    byId("ask-window-option").hidden = !windowChoice;
    byId("ask-compat-option").hidden = windowChoice;
    byId(windowChosen ? "ask-window" : choosing ? "ask-standard" : "ask-compat").checked = true;
    byId("ask-offline").checked = false;
    byId("ask-form").hidden = false;
    byId("ask-done").hidden = true;
    byId("card-dialog").querySelector(".ask-help").open = false;
    updateAsk();
  }
  text(byId("stuck-result"), "");
  byId("stuck").hidden = !stuck;
  byId("game-fields").hidden = !item || stuck;
  byId("choose-cover").hidden = !item;
  if (item) {
    const current = dialogItem();
    byId("cursor-lock").checked = current.lockCursor;
  }
  renderNative();
  renderCompat();
  renderExtras();
  if (stuck) byId("compat").hidden = byId("window-choice").hidden = true;
  const popover = byId("card-dialog");
  // Reabrir do zero para a animação de surgimento tocar de novo.
  if (popover.open) popover.close();
  popover.show();
  placeOptions();
  // Enter confirma a opção já marcada.
  if (stuck) byId(choosing ? (windowChosen ? "ask-window" : "ask-standard") : "ask-offline").focus();
  else popover.focus();
}

// Junto ao botão de ajustes, sem sair da janela.
function placeOptions() {
  const popover = byId("card-dialog");
  if (!popover.open || !dialogEntry) return;
  const anchor = cardElements.get(dialogEntry.id)?.options;
  const width = popover.offsetWidth;
  const height = popover.offsetHeight;
  const box = anchor?.getBoundingClientRect()
    ?? { left: innerWidth / 2, right: (innerWidth + width) / 2, top: 60, bottom: 60, width: 0 };
  const left = Math.max(8, Math.min(box.right - width, innerWidth - width - 8));
  const up = box.bottom + 6 + height > innerHeight - 8;
  const top = Math.max(8, Math.min(up ? box.top - height - 6 : box.bottom + 6, innerHeight - height - 8));
  popover.style.left = `${left}px`;
  popover.style.top = `${top}px`;
  popover.style.transformOrigin = `${box.left + box.width / 2 - left}px ${up ? "bottom" : "top"}`;
}
new ResizeObserver(placeOptions).observe(byId("card-dialog"));
addEventListener("resize", placeOptions);

function renderNative() {
  const value = dialogItem()?.nativeResolution;
  byId("native-row").hidden = value === null || value === undefined;
  byId("native-resolution").checked = value === true;
}

function renderCompat() {
  const item = dialogItem();
  const section = byId("compat");
  section.hidden = !item?.path || (item.windowMode === true && !item.compat);
  if (section.hidden) return;
  byId("compat-switch").checked = item.compat;
  byId("compat-switch").disabled = false;
  byId("compat-action").disabled = false;
  byId("compat-action").hidden = item.compat;
  byId("compat-note").hidden = !item.compat;
  text(byId("compat-text"), item.compat
    ? t("Mod instalado na pasta do jogo. Desligue a chave para remover.")
    : t("Instala um mod na pasta do jogo para mantê-lo sem bordas. Nunca use em jogos online: a conta pode ser banida."));
}

// A chave do bloco já liga e desliga o Modo janela; aqui só aparece o convite para quem
// ainda não usa o mod.
function renderExtras() {
  const item = dialogItem();
  byId("window-choice").hidden = !item?.path || item.windowMode !== false || Boolean(item.compat);
  byId("sheet-mod").hidden = !item?.windowMode;
}

function renderHero(row) {
  const cover = cardElements.get(row.id)?.node.querySelector(".game-cover");
  const source = cover && !cover.hidden ? cover.getAttribute("src") : null;
  const image = byId("sheet-cover");
  image.hidden = !source;
  if (source) image.src = source;
  else image.removeAttribute("src");
  text(byId("sheet-monogram"), Array.from(row.title).slice(0, 2).join("").toUpperCase());
  text(byId("sheet-tag"), row.tag ?? "");
  byId("sheet-tag").hidden = !row.tag;
  text(byId("dialog-message"), "");
}

function loadIcon(id) {
  if (!iconCache.has(id)) {
    if (iconCache.size >= 256) iconCache.delete(iconCache.keys().next().value);
    iconCache.set(id, invoke("window_icon", { id }).catch(() => null));
  }
  return iconCache.get(id);
}

function normalizePath(path) {
  return path?.replaceAll("/", "\\").replace(/^\\\\\?\\/, "").replace(/\\+$/, "").toLowerCase();
}

function installedFor(item) {
  const path = normalizePath(item.path);
  if (!path) return null;
  return installed.find((game) => path.startsWith(normalizePath(game.directory) + "\\"));
}

function updateCover(entry, item, game, row) {
  const steamAppId = dashboard.hideStoreCovers ? null : Number(/^steam:(\d+)$/.exec(game?.id ?? "")?.[1]) || null;
  const [customIndex, revision] = item?.customCover ?? [null, 0];
  // Capa online só para jogos de outras lojas sem capa própria; jogos da Steam seguem a
  // opção "Capas da Steam".
  const online = dashboard.onlineCovers && steamAppId === null && customIndex === null
    && !game?.id?.startsWith("steam:") ? row.id : null;
  const key = `${customIndex}:${revision}:${steamAppId}:${online}:${coverEpoch}`;
  if (entry.coverKey === key) return;
  entry.coverKey = key;
  const image = entry.node.querySelector(".game-cover");
  const poster = image.parentElement;
  poster.classList.remove("has-cover");
  entry.node.style.removeProperty("--cover");
  image.hidden = true;
  image.removeAttribute("src");
  if (steamAppId === null && customIndex === null && online === null) return;

  if (!coverCache.has(key)) {
    if (coverCache.size >= 96) coverCache.delete(coverCache.keys().next().value);
    coverCache.set(key, (online !== null
      ? invoke("online_cover", { key: online, title: row.title })
      : invoke("game_cover", { customIndex, steamAppId })).catch(() => null));
  }
  const remote = steamAppId ? `https://shared.steamstatic.com/store_item_assets/steam/apps/${steamAppId}/library_600x900.jpg` : null;
  image.onload = () => {
    if (entry.coverKey !== key) return;
    poster.classList.add("has-cover");
    entry.node.style.setProperty("--cover", `url("${image.currentSrc || image.src}")`);
  };
  image.onerror = () => {
    if (entry.coverKey !== key) return;
    if (remote && image.src !== remote) image.src = remote;
    else image.hidden = true;
  };
  void coverCache.get(key).then((local) => {
    if (entry.coverKey !== key || (!local && !remote)) return;
    image.src = local ?? remote;
    image.hidden = false;
  });
}

function createCard() {
  const node = byId("card-template").content.firstElementChild.cloneNode(true);
  const entry = {
    node, button: node.querySelector(".toggle"), options: node.querySelector(".options"), live: node.querySelector(".live-badge"),
    favorite: node.querySelector(".favorite-star"), play: node.querySelector(".play-button"),
    title: node.querySelector("h2"), state: node.querySelector(".state-text"),
    process: node.querySelector(".process"), tag: node.querySelector(".api-tag"), monogram: node.querySelector(".monogram"),
    image: document.createElement("img"),
  };
  entry.image.alt = "";
  entry.image.hidden = true;
  entry.image.className = "app-icon";
  entry.monogram.after(entry.image);
  // A chave só muda de verdade quando o app confirma: o desenho seguinte a corrige.
  entry.button.addEventListener("change", async () => {
    try {
      // Ligada pela regra geral: a chave do jogo não manda nela, então explica quem manda.
      if (entry.node.hasAttribute("data-rule")) {
        notify(t(dashboard.autoFullscreenAll
          ? "Ligado pelo Automático. Para desligar, mude o Automático no topo."
          : "Ligado porque é favorito. Para desligar, tire a estrela ou mude o Automático no topo."));
      } else await oneClick(entry);
    } finally {
      entry.signature = null;
      render();
    }
  });
  // A animação de entrada é só para blocos novos: mudar de grupo não pode piscar.
  node.classList.add("new");
  node.addEventListener("animationend", () => node.classList.remove("new"), { once: true });
  entry.play.addEventListener("click", () => void launch(entry));
  entry.favorite.addEventListener("click", () => {
    const { item, game, title, favoriteId } = entry.row;
    if (item) {
      void change({ type: "favorite", id: favoriteId ?? item.id },
        entry.row.favorite ? t("Removido dos favoritos.") : t("Adicionado aos favoritos."));
    } else if (game) {
      void request("add_installed_game", { id: game.id }, t("{0} foi adicionado aos favoritos.", title));
    }
  });
  entry.options.addEventListener("click", () => {
    const popover = byId("card-dialog");
    if (popover.open && dialogEntry?.id === entry.row.id) popover.close();
    else void openOptions(entry.row);
  });
  return entry;
}

function updateCard(entry, row) {
  entry.row = row;
  const { item, game, title } = row;
  text(entry.tag, row.tag ?? "");
  entry.tag.hidden = !row.tag;
  const personal = Boolean(row.autoId);
  const global = !dashboard.disableAutoApply && (dashboard.autoFullscreenAll || row.favorite);
  const launchable = !item?.open && Boolean(game || item?.path);
  const stuck = needsHelp(item) && Boolean(item.stuck || item.open || row.autoId);
  const reopen = Boolean(item?.resolutionPending);
  // No emulador, a segunda linha é só o nome do jogo aberto.
  const playing = item?.emulator ? item.playing ?? "" : null;
  const mismatch = item?.mismatch ?? null;
  const signature = JSON.stringify([mismatch, item?.windowMode, playing, reopen, stuck, title, item?.id, item?.applied, item?.managed, item?.open, row.favorite, game?.source, personal, global, launchable]);
  if (entry.signature !== signature) {
    entry.signature = signature;
    // applied: tela cheia confirmada · pending: aplicando · open: aberto em janela
    // armed: vai abrir em tela cheia · idle: fechado, sem automação
    // Emulador aberto sem jogo conta como fechado: o botão só liga ou desliga a regra.
      const waiting = Boolean(item?.emulator && !item.playing);
      const modded = item?.windowMode === true;
      const state = stuck ? "stuck" : item?.applied ? "applied" : item?.managed ? "pending"
        : modded ? "armed"
        : item?.open && !waiting ? "open"
        : personal || global ? "armed" : "idle";
      const onlyGlobal = state === "armed" && !personal && !modded;
      entry.node.dataset.state = state;
      entry.node.toggleAttribute("data-rule", onlyGlobal);
      entry.node.toggleAttribute("data-mod", modded);
      entry.node.toggleAttribute("data-emulator", Boolean(item?.emulator));
      entry.live.hidden = !item?.open;
      text(entry.monogram, Array.from(title).slice(0, 2).join("").toUpperCase());
      text(entry.title, title);
      entry.title.title = title;
      const label = t({
        stuck: "Falta um passo",
        applied: "Sem bordas",
        pending: "Aplicando…",
        open: "Em janela",
        armed: onlyGlobal ? "Regra geral" : item?.emulator && !modded ? "Automático" : "Sem bordas",
        idle: waiting && item.open ? "Sem jogo" : "Desligado",
      }[state]);
      text(entry.state, reopen && state === "applied" ? t("Reabra o jogo") : label);
      entry.state.title = reopen && state === "applied" ? t("Reabra o jogo para ficar nítido")
        : [game?.source, state === "armed" ? t("Vai abrir sem bordas") : ""].filter(Boolean).join(" · ");
      // No emulador, a linha extra é o nome do jogo aberto.
      const size = mismatch && `${mismatch.width}×${mismatch.height}`;
      const monitor = mismatch && `${mismatch.monitorWidth}×${mismatch.monitorHeight}`;
      text(entry.process, mismatch
        ? t(mismatch.exact ? "⚠ Jogo em {0}" : "⚠ Confira: {0}", size) : playing ?? "");
      entry.process.classList.toggle("warning", Boolean(mismatch));
      entry.process.title = mismatch ? t("Mude para {0} nas opções de vídeo do jogo.", monitor) : "";
      entry.process.hidden = !playing && !mismatch;
      text(entry.favorite, row.favorite ? "★" : "☆");
      entry.favorite.setAttribute("aria-pressed", String(row.favorite));
      entry.favorite.setAttribute("aria-label", t("Favorito · {0}", title));
      entry.favorite.title = row.favorite ? t("Remover dos favoritos") : t("Adicionar aos favoritos");
      // Aberto, o botão fica no lugar sem clique, para os blocos manterem o mesmo desenho.
      const showPlay = launchable || Boolean(item?.open) || Boolean(item?.emulator && item.path);
      entry.play.hidden = !showPlay;
      entry.play.disabled = Boolean(item?.open || entry.launching);
      // Emulador não se "joga": o botão abre o programa.
      const playLabel = item?.open ? t(item.emulator ? "Executando" : "Aberto")
        : item?.emulator ? t("Abrir") : t("Jogar");
      text(entry.play.lastChild, playLabel);
      entry.play.setAttribute("aria-label", `${playLabel} · ${title}`);
      entry.button.checked = ["applied", "pending", "armed"].includes(state);
      entry.button.title = state === "open" ? t("Coloca em tela cheia agora e nas próximas aberturas")
        : state === "idle" ? (item?.emulator ? t("Os jogos do {0} vão abrir em tela cheia.", title)
          : t("Este jogo vai abrir sempre em tela cheia")) : "";
      entry.button.setAttribute("aria-label", `${t("Sem bordas")} · ${title}`);
      entry.options.setAttribute("aria-label", t("Opções de {0}", title));
      entry.options.title = t("Opções");
  }
  if (item?.emulator) entry.play.title = item.open ? t("O emulador já está aberto") : "";
  if (entry.iconId !== item?.id) {
    const id = item?.id;
    entry.iconId = id;
    entry.image.hidden = true;
    entry.monogram.hidden = false;
    if (id) void loadIcon(id).then((icon) => {
      if (!icon || entry.iconId !== id) return;
      entry.image.src = icon;
      entry.image.hidden = false;
      entry.monogram.hidden = true;
    });
  }
  updateCover(entry, item ? { ...item, title, customCover: row.customCover } : null, game, row);
}

async function scanInstalled(refresh = false) {
  if (catalogueStatus === "loading") return;
  catalogueStatus = "loading";
  catalogueError = "";
  render();
  try {
    installed = await invoke("installed_games", { refresh });
    catalogueStatus = "ready";
  } catch (error) {
    catalogueStatus = "error";
    catalogueError = t(String(error));
  }
  render();
}

// Selo do card: a versão do DirectX. Se dois jogos de mesmo nome continuarem iguais, o nome
// do executável é o que os separa.
function tagVersions(rows) {
  const same = new Map();
  for (const row of rows) {
    row.tag = row.item?.emulator ? t("Emulador") : row.item?.graphics ?? null;
    const name = `${row.title.toLocaleLowerCase(locale)}|${row.tag}`;
    same.set(name, [...(same.get(name) ?? []), row]);
  }
  for (const group of same.values()) {
    if (group.length < 2) continue;
    for (const row of group) {
      const file = row.item?.path?.split(/[\\/]/).pop()?.replace(/\.exe$/i, "");
      if (file) row.tag = [row.tag, file].filter(Boolean).join(" · ");
    }
  }
}

function gameRows() {
  const hiddenInstalled = new Set(dashboard.hiddenInstalled);
  const rows = new Map(installed
    .filter((game) => !hiddenInstalled.has(game.id))
    .map((game) => [game.id, { id: game.id, title: game.title, game, favorite: false }]));
  const known = new Map();
  for (const item of [...dashboard.library, ...dashboard.live]) {
    const path = normalizePath(item.path);
    if (!path) continue;
    const key = item.key.toLowerCase();
    if (!known.has(key)) known.set(key, new Set());
    known.get(key).add(path);
  }
  for (const item of [...dashboard.library, ...dashboard.live]) {
    const options = known.get(item.key.toLowerCase());
    const path = normalizePath(item.path) ?? (options?.size === 1 ? options.values().next().value : null);
    const game = installedFor({ path });
    const identity = game?.id ?? path ?? `process:${item.key.toLowerCase()}`;
    const row = rows.get(identity) ?? { id: identity, title: item.title, game, favorite: false };
    if (!row.item || (item.open && (!row.item.open || (item.managed && !row.item.managed) || (item.applied && !row.item.applied)))) row.item = item;
    row.favorite ||= item.favorite;
    if (item.favorite) row.favoriteId ??= item.id;
    if (item.autoApply) row.autoId ??= item.id;
    if (item.emulator) row.title = item.emulator;
    const timestamp = sessionTime(item);
    if (timestamp !== null) row.lastActivation = Math.max(row.lastActivation ?? timestamp, timestamp);
    row.customCover ??= item.customCover;
    rows.set(identity, row);
  }
  tagVersions([...rows.values()]);
  return [...rows.values()].sort((a, b) => {
    const byName = a.title.localeCompare(b.title, locale, { numeric: true })
      || (a.tag ?? "").localeCompare(b.tag ?? "", locale, { numeric: true });
    if (sortOrder === "az") return byName;
    if (sortOrder === "za") return -byName;
    if (sortOrder === "recent" || sortOrder === "oldest") {
      if (a.lastActivation === undefined) return b.lastActivation === undefined ? byName : 1;
      if (b.lastActivation === undefined) return -1;
      const byDate = a.lastActivation - b.lastActivation;
      return (sortOrder === "recent" ? -byDate : byDate) || byName;
    }
    return Number(!!b.item?.applied) - Number(!!a.item?.applied)
      || Number(b.favorite) - Number(a.favorite) || byName;
  });
}

// Lista só é refeita quando muda, para não piscar nem tirar o foco a cada atualização.
function renderSuggestions() {
  const suggestions = dashboard.suggestions ?? [];
  byId("suggestions").hidden = suggestions.length === 0 || byId("search").value.trim() !== "";
  byId("run-empty").hidden = suggestions.length > 0;
  const key = JSON.stringify(suggestions);
  const chips = byId("suggestion-list");
  if (chips.dataset.state === key) return;
  chips.dataset.state = key;
  const accept = (id, title) => () => void change({ type: "suggestion", id, accept: true },
    t("{0} foi adicionado.", title));
  const iconFor = (id) => {
    const icon = document.createElement("img");
    icon.alt = "";
    icon.hidden = true;
    void loadIcon(id).then((source) => {
      if (!source) return;
      icon.src = source;
      icon.hidden = false;
    });
    return icon;
  };
  const button = (className, label, hint, action) => {
    const node = document.createElement("button");
    node.type = "button";
    node.className = className;
    text(node, label);
    node.title = hint;
    node.setAttribute("aria-label", hint);
    node.addEventListener("click", action);
    return node;
  };
  chips.replaceChildren(...suggestions.map(({ id, title }) => {
    const item = document.createElement("li");
    const add = button("chip", "", `${t("Adicionar")} · ${title}`, accept(id, title));
    const name = document.createElement("span");
    text(name, title);
    add.append(iconFor(id), name, "+");
    item.append(add, button("chip-dismiss", "×", `${t("Não é um jogo")} · ${title}`,
      () => void change({ type: "suggestion", id, accept: false })));
    return item;
  }));
  byId("run-list").replaceChildren(...suggestions.map(({ id, title }) => {
    const item = document.createElement("li");
    const name = document.createElement("strong");
    text(name, title);
    const add = button("button", t("Adicionar"), `${t("Adicionar")} · ${title}`, accept(id, title));
    item.append(iconFor(id), name, add);
    return item;
  }));
}

function renderCollection() {
  renderSuggestions();
  const query = byId("search").value.trim().toLocaleLowerCase(locale);
  const games = gameRows();
  const visible = games.filter((row) => row.title.toLocaleLowerCase(locale).includes(query));
  const retained = new Set(visible.map((row) => row.id));
  for (const [id, entry] of cardElements) {
    if (!retained.has(id)) {
      entry.node.remove();
      cardElements.delete(id);
    }
  }
  const groups = [byId("running"), byId("enabled"), byId("disabled")];
  const grids = groups.map((section) => section.querySelector(".cards"));
  const counts = [0, 0, 0];
  // Posições antes de redesenhar, para o card deslizar quando mudar de grupo.
  const before = new Map([...cardElements.values()]
    .filter((entry) => entry.node.isConnected)
    .map((entry) => [entry, { grid: entry.node.parentElement, box: entry.node.getBoundingClientRect() }]));
  const focused = document.activeElement;
  for (const row of visible) {
    let entry = cardElements.get(row.id);
    if (!entry) {
      entry = createCard();
      cardElements.set(row.id, entry);
    }
    updateCard(entry, row);
    const state = entry.node.dataset.state;
    const enabled = ["applied", "pending", "armed"].includes(state);
    // "Falta um passo" não é apagado: está pedindo atenção.
    entry.node.toggleAttribute("data-off", !enabled && state !== "stuck");
    const group = row.item?.open ? 0 : enabled ? 1 : 2;
    const grid = grids[group];
    const index = counts[group]++;
    if (grid.children[index] !== entry.node) grid.insertBefore(entry.node, grid.children[index] ?? null);
  }
  groups.forEach((section, index) => {
    section.hidden = counts[index] === 0;
    text(section.querySelector(".group-count"), counts[index]);
  });
  if ([...before].some(([entry, old]) => entry.node.isConnected && entry.node.parentElement !== old.grid)) {
    slide(before);
  }
  // Mover o card tira o foco; devolve a quem estava.
  if (focused !== document.activeElement && focused?.isConnected) focused.focus({ preventScroll: true });
  const borderless = [...retained].filter((id) => cardElements.get(id).button.checked).length;
  text(byId("active-count"), t("{0} sem bordas", borderless));
  const live = visible.filter((row) => row.item?.open && row.item.applied).length;
  const liveCount = byId("running").querySelector(".live-count");
  liveCount.hidden = live === 0;
  text(liveCount, t("{0} em tela cheia", live));

  text(byId("game-count"), visible.length === 1 ? t("1 jogo") : t("{0} jogos", visible.length));
  const empty = byId("empty");
  empty.hidden = visible.length > 0;
  if (!empty.hidden) {
    text(empty, query ? t("Nenhum jogo encontrado com esse nome.")
      : catalogueStatus === "loading" ? t("Buscando jogos instalados…")
      : catalogueStatus === "error" ? catalogueError
      : t("Abra um jogo ou use Adicionar jogo para localizar seu executável."));
  }
}

function slide(before) {
  if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  for (const [entry, old] of before) {
    if (!entry.node.isConnected) continue;
    const box = entry.node.getBoundingClientRect();
    const x = old.box.left - box.left;
    const y = old.box.top - box.top;
    if (x || y) {
      entry.node.animate([{ translate: `${x}px ${y}px` }, { translate: "0 0" }],
        { duration: 320, easing: "cubic-bezier(.16,1,.3,1)" });
    }
  }
}

function renderHidden() {
  const entries = new Map();
  for (const game of dashboard.hidden) {
    entries.set(game.title.toLowerCase(), { title: game.title, profileId: game.id });
  }
  for (const id of dashboard.hiddenInstalled) {
    const title = installed.find((game) => game.id === id)?.title ?? id;
    const entry = entries.get(title.toLowerCase()) ?? { title };
    entry.installedId = id;
    entries.set(title.toLowerCase(), entry);
  }
  const key = JSON.stringify([...entries.values()]);
  const list = byId("hidden-list");
  text(byId("hidden-empty"), entries.size === 0 ? t("Nenhum. Oculte pelo ícone de ajustes do card.")
    : entries.size === 1 ? t("1 jogo oculto.") : t("{0} jogos ocultos.", entries.size));
  if (list.dataset.state === key) return;
  list.dataset.state = key;
  list.replaceChildren(...[...entries.values()].map((entry) => {
    const item = document.createElement("li");
    item.className = "setting";
    const name = document.createElement("strong");
    text(name, entry.title);
    const button = document.createElement("button");
    button.type = "button";
    button.className = "button";
    text(button, t("Mostrar"));
    button.addEventListener("click", () => void sequence([
      entry.profileId && changeStep({ type: "hide", id: entry.profileId, value: false }),
      entry.installedId && changeStep({ type: "hideInstalled", id: entry.installedId, value: false }),
    ], t("{0} voltou para a lista.", entry.title)));
    item.append(name, button);
    return item;
  }));
}

function renderSettings() {
  document.querySelector('[data-setting="startup"]').checked = dashboard.startupEnabled;
  const trayStartup = document.querySelector('[data-setting="startupTray"]');
  trayStartup.checked = dashboard.startupTray;
  trayStartup.disabled = !dashboard.startupEnabled;
  document.querySelector('[data-setting="storeCovers"]').checked = !dashboard.hideStoreCovers;
  for (const button of document.querySelectorAll("[data-close-option]")) {
    button.setAttribute("aria-pressed", String((button.dataset.closeOption === "tray") === dashboard.minimizeToTray));
  }
  document.querySelector('[data-setting="notifications"]').checked = dashboard.notifications;  const onlineCovers = document.querySelector('[data-setting="onlineCovers"]');
  onlineCovers.checked = dashboard.onlineCovers;
  byId("grid-form").hidden = !dashboard.onlineCovers;
  const gridKey = byId("grid-key");
  gridKey.placeholder = dashboard.steamgriddbKey ? t("Chave salva ••••••••") : t("Cole a chave aqui");
  byId("grid-remove").hidden = !dashboard.steamgriddbKey;
  const shortcut = byId("shortcut-input");
  if (document.activeElement !== shortcut) shortcut.value = dashboard.shortcut;
  byId("shortcut-reset").disabled = dashboard.shortcut === DEFAULT_SHORTCUT;
  byId("language").value = language();
  text(byId("version"), dashboard.version);
  renderHidden();
}

function render() {
  byId("scan").disabled = catalogueStatus === "loading";
  text(byId("scan"), catalogueStatus === "loading" ? t("Buscando…") : t("Procurar agora"));
  if (!dashboard) return;

  syncTheme();
  text(byId("shortcut"), dashboard.hotkey
    ? t("{0} na janela em foco", dashboard.shortcut.replaceAll("+", " + "))
    : t("Atalho global indisponível"));
  selectAutomation(dashboard.disableAutoApply ? 0 : dashboard.autoFullscreenAll ? 2 : 1);
  renderCollection();
  placeOptions();
  explainStuck();
  if (panel === "settings") renderSettings();
}

// Configurações e Adicionar são painéis laterais; só um fica aberto.
const panels = { settings: "open-settings", "add-panel": "add" };
function openPanel(name) {
  panel = name;
  byId("card-dialog").close();
  for (const [id, trigger] of Object.entries(panels)) {
    byId(id).hidden = id !== name;
    byId(trigger).setAttribute("aria-expanded", String(id === name));
  }
  byId("shade").hidden = !name;
  render();
  if (name) byId(name).querySelector("[data-close-panel]").focus();
}

// Abre a explicação sozinho, uma vez por janela de jogo, sem interromper outro diálogo.
const explained = new Set();
function explainStuck() {
  if (panel || document.hidden || byId("card-dialog").open) return;
  for (const entry of cardElements.values()) {
    const item = entry.row.item;
    if (item?.open && needsHelp(item) && (item.stuck || entry.row.autoId) && !explained.has(item.id)) {
      explained.add(item.id);
      void openOptions(entry.row);
      return;
    }
  }
}

// Converte a tecla pressionada para o formato do atalho global (ex.: Ctrl+Alt+B).
function keyName(code) {
  if (/^(Control|Alt|Shift|Meta|OS)(Left|Right)?$/.test(code)) return null;
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit\d$/.test(code)) return code.slice(5);
  return code;
}

function showUpdate(version) {
  byId("download-update").hidden = !version;
  byId("update-now").hidden = !version;
  if (!version) return;
  const message = t("Nova versão {0} disponível.", version);
  text(byId("update-status"), message);
  byId("update-now").title = message;
  byId("update-now").setAttribute("aria-label", message);
}

async function checkUpdate() {
  const status = byId("update-status");
  const button = byId("check-update");
  button.disabled = true;
  text(status, t("Verificando…"));
  try {
    const version = await invoke("check_update");
    showUpdate(version);
    if (!version) text(status, t("Você está na versão mais recente."));
  } catch (error) {
    text(status, t("Não foi possível verificar: {0}", String(error)));
  } finally {
    button.disabled = false;
  }
}

// O instalador espera o clique do usuário; se ele for fechado, dá para abrir de novo.
async function installUpdate() {
  const buttons = [byId("update-now"), byId("download-update")];
  buttons.forEach((button) => { button.disabled = true; });
  notify(t("Baixando a atualização…"));
  try {
    await invoke("install_update");
    notify(t("Instalador aberto. Clique em Atualizar nele para continuar."));
  } catch (error) {
    notify(String(error), true);
    byId("update-releases").hidden = false;
  } finally {
    buttons.forEach((button) => { button.disabled = false; });
  }
}
document.addEventListener("keydown", (event) => {
  // Um seletor aberto consome o Esc antes (preventDefault).
  if (event.key !== "Escape" || event.defaultPrevented) return;
  if (byId("card-dialog").open) byId("card-dialog").close();
  else if (panel) openPanel(null);
});
// Clicar fora fecha o menu do jogo; durante uma pergunta, só Cancelar ou X.
document.addEventListener("pointerdown", (event) => {
  const popover = byId("card-dialog");
  if (popover.open && !popover.classList.contains("asking")
    && !event.target.closest("#card-dialog, .options")) popover.close();
});
document.querySelector("main").addEventListener("scroll", () => {
  const popover = byId("card-dialog");
  if (popover.open && !popover.classList.contains("asking")) popover.close();
});
for (const [id, trigger] of Object.entries(panels)) {
  byId(trigger).addEventListener("click", () => openPanel(panel === id ? null : id));
}
for (const button of document.querySelectorAll("[data-close-panel]")) {
  button.addEventListener("click", () => openPanel(null));
}
byId("shade").addEventListener("click", () => openPanel(null));
byId("window-choice").addEventListener("click", () => void openOptions(dialogEntry, true, true));
document.querySelectorAll("[data-setting]").forEach((input) => {
  input.addEventListener("change", () => void change({ type: "setting", name: input.dataset.setting, value: input.checked }));
});
byId("search").addEventListener("input", render);
document.addEventListener("click", (event) => {
  const button = event.target.closest("[data-close-option]");
  if (!button) return;
  const tray = button.dataset.closeOption === "tray";
  void change({ type: "setting", name: "tray", value: tray },
    tray ? t("O X agora leva o app para a bandeja.") : t("O X agora fecha o app."));
});
document.addEventListener("click", (event) => {
  const button = event.target.closest("[data-theme-option]");
  if (!button) return;
  const value = button.dataset.themeOption;
  const box = button.getBoundingClientRect();
  window.theme.set(value, { x: box.left + box.width / 2, y: box.top + box.height / 2 });
  for (const option of document.querySelectorAll("[data-theme-option]")) {
    option.setAttribute("aria-pressed", String(option.dataset.themeOption === value));
  }
  // O app troca a barra de título da janela e salva a escolha no perfil.
  invoke("change", { action: { type: "theme", value } })
    .then((next) => {
      dashboard = next;
      window.theme.setSystem(next.systemTheme);
    })
    .catch((error) => notify(String(error), true));
});const selectAutomation = picker("automation", (value) => {
  void change({ type: "automation", value: Number(value) }, t("Automação atualizada."));
});
selectAutomation(0);
const selectSort = picker("sort", (value) => {
  sortOrder = selectSort(value);
  localStorage.setItem("ligagame.libraryOrder", sortOrder);
  render();
});
let sortOrder = selectSort(localStorage.getItem("ligagame.libraryOrder"));
byId("scan").addEventListener("click", () => void scanInstalled(true));
byId("browse").addEventListener("click", () => void request("choose_executables"));
// Arrastar e soltar: a janela inteira recebe o jogo ou o atalho. A capa acompanha o cursor
// e a caixa diz o que vai acontecer antes de soltar.
let dropTimer;
let dragToken = 0;
let dragLookup = null;
const droppable = (paths) => (paths ?? []).filter((path) => /\.(exe|lnk|url)$/i.test(path));
function inspectDrop(paths) {
  const key = paths.join("|");
  if (dragLookup?.key !== key) {
    dragLookup = { key, items: invoke("inspect_drop", { paths }).catch(() => []) };
  }
  return dragLookup.items;
}
function showDrop(state, title, hint, art) {
  clearTimeout(dropTimer);
  byId("drop-zone").dataset.state = state;
  text(byId("drop-title"), title);
  text(byId("drop-hint"), hint);
  byId("drop-thumb").hidden = !art;
  if (art) byId("drop-thumb").src = art;
  byId("drop-overlay").classList.add("show");
}
function hideDrop(delay = 0) {
  clearTimeout(dropTimer);
  dropTimer = setTimeout(() => {
    byId("drop-overlay").classList.remove("show");
    byId("drag-ghost").hidden = true;
  }, delay);
}
const refuseDrop = () => showDrop("bad", t("Não encontrei um jogo neste arquivo"), t("Arraste um .exe ou o atalho do jogo"));

function droppedRow(item) {
  const path = normalizePath(item.path);
  return gameRows().find((row) => item.gameId
    ? row.id === item.gameId || row.game?.id === item.gameId
    : normalizePath(row.item?.path) === path);
}
const isHidden = (item) => Boolean(item.hiddenId) || dashboard.hiddenInstalled.includes(item.gameId);
// A capa que o card já mostra vale mais que a do arquivo.
function artOf(item) {
  const card = cardElements.get(droppedRow(item)?.id)?.node;
  const cover = card?.querySelector(".poster.has-cover .game-cover");
  return cover ? { src: cover.src, cover: true } : { src: item.art, cover: item.cover };
}

// Onde o cursor está, em pixels da tela; a página usa pixels CSS.
function moveGhost(position) {
  if (!position) return;
  const ghost = byId("drag-ghost");
  ghost.style.left = `${position.x / devicePixelRatio}px`;
  ghost.style.top = `${position.y / devicePixelRatio}px`;
}
function fillGhost(item, count) {
  const { src, cover } = artOf(item);
  const ghost = byId("drag-ghost");
  ghost.classList.toggle("icon-only", !cover);
  byId("ghost-art").hidden = !src;
  if (src) byId("ghost-art").src = src;
  text(byId("ghost-name"), count > 1 ? `${item.title} +${count - 1}` : item.title);
  ghost.hidden = false;
}

async function previewDrop(paths) {
  const token = ++dragToken;
  byId("drag-ghost").hidden = true;
  showDrop("wait", t("Solte para adicionar"), "");
  const items = await inspectDrop(paths);
  if (token !== dragToken) return;
  if (!items.length) return refuseDrop();
  const item = items[0];
  const exists = items.every((entry) => droppedRow(entry) && !isHidden(entry));
  showDrop(exists ? "exists" : "wait", exists ? t("Já está na biblioteca") : t("Solte para adicionar"),
    item.title, item.art);
  fillGhost(item, items.length);
  // Jogo novo sem capa local: tenta a capa online, se estiver ligada.
  if (!artOf(item).cover && item.path && dashboard.onlineCovers) {
    const src = await invoke("online_cover", { key: normalizePath(item.path), title: item.title }).catch(() => null);
    if (src && token === dragToken) {
      Object.assign(item, { art: src, cover: true });
      fillGhost(item, items.length);
    }
  }
}

function revealCards(items) {
  openPanel(null);
  byId("search").value = "";
  render();
  const cards = items.map((item) => cardElements.get(droppedRow(item)?.id)).filter(Boolean);
  cards[0]?.node.scrollIntoView({ block: "nearest", behavior: "smooth" });
  for (const { node } of cards) {
    node.classList.add("dropped");
    setTimeout(() => node.classList.remove("dropped"), 2400);
  }
}

async function addDropped(paths) {
  const token = ++dragToken;
  const items = await inspectDrop(paths);
  dragLookup = null;
  if (!items.length) {
    refuseDrop();
    return hideDrop(1600);
  }
  // Um jogo de loja que ainda não apareceu na lista: atualiza o catálogo.
  if (items.some((item) => item.gameId && !droppedRow(item) && !isHidden(item))) {
    installed = await invoke("installed_games", { refresh: false }).catch(() => installed);
  }
  const added = [];
  const existing = [];
  const steps = [];
  for (const item of items) {
    if (isHidden(item)) {
      if (item.hiddenId) steps.push(changeStep({ type: "hide", id: item.hiddenId, value: false }));
      if (dashboard.hiddenInstalled.includes(item.gameId)) {
        steps.push(changeStep({ type: "hideInstalled", id: item.gameId, value: false }));
      }
      added.push(item);
    } else if (droppedRow(item)) {
      existing.push(item);
    } else {
      // Sem ligar nada: a pessoa ativa quando quiser.
      if (!item.gameId) steps.push(["add_dropped", { path: item.path, title: item.title }]);
      added.push(item);
    }
  }
  if (steps.length && !await sequence(steps)) return hideDrop();
  if (token !== dragToken) return;
  byId("drag-ghost").hidden = true;
  const names = (list) => list.map((item) => item.title).join(", ");
  // Nada novo: o aviso já apareceu durante o arraste, então some ao soltar.
  if (!added.length) {
    byId("drop-overlay").classList.remove("show");
    return revealCards(existing);
  }
  showDrop("done", added.length === 1 ? t("Jogo adicionado!") : t("Jogos adicionados!"),
    names(added), artOf(added[0]).src);
  if (existing.length) notify(t("Já estava na biblioteca: {0}", names(existing)));
  hideDrop(1400);
  setTimeout(() => revealCards([...added, ...existing]), 1400);
}

void listen("tauri://drag-enter", (event) => {
  const dropped = event.payload.paths ?? [];
  if (!dropped.length) return;
  const popover = byId("card-dialog");
  if (popover.open && !popover.classList.contains("asking")) popover.close();
  moveGhost(event.payload.position);
  const paths = droppable(dropped);
  if (paths.length) void previewDrop(paths);
  else refuseDrop();
});
void listen("tauri://drag-over", (event) => moveGhost(event.payload.position));
void listen("tauri://drag-leave", () => {
  dragToken += 1;
  dragLookup = null;
  hideDrop();
});
void listen("tauri://drag-drop", (event) => {
  const dropped = event.payload.paths ?? [];
  const paths = droppable(dropped);
  if (paths.length) void addDropped(paths);
  else if (dropped.length) {
    refuseDrop();
    hideDrop(1600);
  } else hideDrop();
});
// Capas e ícones não são arrastáveis: só arquivos vindos de fora.
document.addEventListener("dragstart", (event) => event.preventDefault());
byId("quit").addEventListener("click", () => void request("quit"));
byId("ask-standard").addEventListener("change", updateAsk);
byId("ask-compat").addEventListener("change", updateAsk);
byId("ask-offline").addEventListener("change", updateAsk);
byId("ask-window").addEventListener("change", updateAsk);
byId("ask-close").addEventListener("click", () => byId("card-dialog").close());
byId("stuck-cancel").addEventListener("click", () => {
  const item = dialogItem();
  const row = dialogEntry;
  byId("card-dialog").close();
  // Quando só a Compatibilidade funciona, cancelar também desfaz a tentativa pendente.
  if (!needsHelp(item)) return;
  void sequence([
    item.managed && changeStep({ type: "toggle", id: item.id }),
    row.autoId && changeStep({ type: "gameAutomation", id: row.autoId, value: false }),
    changeStep({ type: "retry", id: item.id }),
  ]);
});
byId("ask-form").addEventListener("submit", (event) => {
  event.preventDefault();
  if (byId("ask-compat").checked) {
    if (byId("ask-offline").checked) void enableCompat();
    return;
  }
  if (byId("ask-window").checked) {
    if (byId("ask-offline").checked) void enableWindowMode();
    return;
  }
  const entry = cardElements.get(dialogEntry.id);
  localStorage.setItem(modeKey(dialogItem()), "standard");
  byId("card-dialog").close();
  if (entry) void oneClick(entry);
});
async function enableWindowMode() {
  const row = dialogEntry;
  const item = dialogItem();
  if (!item) return;
  byId("ask-activate").disabled = true;
  const result = await sequence(windowModeSteps(item, row.autoId, true),
    t("Modo janela ligado. Abra o jogo para aplicar."));
  if (result) byId("card-dialog").close();
  else updateAsk();
}

async function enableCompat() {
  const row = dialogEntry;
  const item = dialogItem();
  byId("ask-activate").disabled = true;
  text(byId("stuck-result"), "");
  const result = await sequence([
    item.managed && changeStep({ type: "toggle", id: item.id }),
    changeStep({ type: "compat", id: item.id, value: true }),
    !row.autoId && changeStep({ type: "gameAutomation", id: item.id, value: true }),
  ]);
  if (result && currentCard(item.id)?.compat) {
    localStorage.setItem(modeKey(item), "compat");
    text(byId("ask-done-text"), item.open
      ? t("Modo Compatibilidade ativado. Feche e abra o jogo para concluir.")
      : t("Modo Compatibilidade ativado. Abra o jogo: ele já vai entrar em tela cheia."));
    byId("ask-form").hidden = true;
    byId("ask-done").hidden = false;
    byId("ask-close").focus();
  } else {
    // O aviso do rodapé fica atrás do diálogo, então o motivo da recusa aparece aqui.
    text(byId("stuck-result"), byId("message").textContent);
    updateAsk();
  }
}
byId("choose-cover").addEventListener("click", () => {
  byId("card-dialog").close();
  void request("choose_cover", { id: dialogEntry.item.id }, t("Capa atualizada."));
});
byId("hide-game").addEventListener("click", () => {
  const row = dialogEntry;
  byId("card-dialog").close();
  void sequence([
    row.item && changeStep({ type: "hide", id: row.item.id, value: true }),
    row.game && changeStep({ type: "hideInstalled", id: row.game.id, value: true }),
  ], t("{0} foi ocultado. Mostre de novo em Configurações.", row.title));
});
async function setCompat(value) {
  const saved = dialogEntry?.item;
  const item = dialogItem();
  if (!item) return;
  byId("compat-switch").disabled = true;
  byId("compat-action").disabled = true;
  text(byId("dialog-message"), "");
  await change({ type: "compat", id: item.id, value },
    value ? t("Mod instalado. Abra o jogo novamente para aplicar.") : t("Mod removido da pasta do jogo."));
  if (dialogEntry?.item === saved) renderCompat();
}
byId("compat-switch").addEventListener("change", (event) => {
  // Ligar mostra o aviso e espera a confirmação; desligar remove na hora.
  if (dialogItem()?.compat) void setCompat(false);
  else byId("compat-note").hidden = !event.target.checked;
});
byId("compat-action").addEventListener("click", () => void setCompat(true));
byId("cursor-lock").addEventListener("change", (event) => {
  void change({ type: "cursorLock", id: dialogEntry.item.id, value: event.target.checked },
    event.target.checked ? t("O mouse ficará preso na janela do jogo.") : t("O mouse está livre de novo."));
});
byId("native-resolution").addEventListener("change", async (event) => {
  const value = event.target.checked;
  await change({ type: "nativeResolution", id: dialogEntry.item.id, value },
    value ? t("O jogo vai abrir na resolução do monitor.") : t("Resolução anterior do jogo restaurada."));
  renderNative();
});
const shortcutInput = byId("shortcut-input");
shortcutInput.addEventListener("focus", () => { shortcutInput.value = t("Pressione a combinação…"); });
shortcutInput.addEventListener("blur", () => { shortcutInput.value = dashboard?.shortcut ?? ""; });
shortcutInput.addEventListener("keydown", (event) => {
  if (event.key === "Tab") return;
  event.preventDefault();
  if (event.key === "Escape") {
    shortcutInput.blur();
    return;
  }
  const key = keyName(event.code);
  if (!key) return;
  const modifiers = [event.ctrlKey && "Ctrl", event.altKey && "Alt", event.shiftKey && "Shift"].filter(Boolean);
  if (!modifiers.length && !/^F\d{1,2}$/.test(key)) {
    shortcutInput.value = t("Use Ctrl, Alt ou Shift com uma tecla");
    return;
  }
  const value = [...modifiers, key].join("+");
  shortcutInput.blur();
  void request("set_shortcut", { value }, t("Atalho alterado para {0}.", value.replaceAll("+", " + ")));
});
byId("shortcut-reset").addEventListener("click", () => {
  void request("set_shortcut", { value: DEFAULT_SHORTCUT }, t("Atalho padrão restaurado."));
});
byId("language").addEventListener("change", async (event) => {
  const value = event.target.value;
  try {
    await invoke("change", { action: { type: "language", value } });
  } catch (error) {
    notify(String(error), true);
  }
  setLanguage(value);
  location.reload();
});
byId("export").addEventListener("click", async () => {
  try {
    if (await invoke("export_profile")) notify(t("Perfil exportado."));
  } catch (error) {
    notify(String(error), true);
  }
});
byId("import").addEventListener("click", () => {
  void request("import_profile", {}, t("Perfil importado."));
});
byId("check-update").addEventListener("click", () => void checkUpdate());
byId("download-update").addEventListener("click", () => void installUpdate());
byId("update-now").addEventListener("click", () => void installUpdate());
byId("update-releases").addEventListener("click", () => {
  invoke("open_link", { target: "releases" }).catch((error) => notify(String(error), true));
});
void listen("ligagame-available", (event) => showUpdate(event.payload));
void invoke("available_update").then(showUpdate);
byId("grid-link").addEventListener("click", () => {
  invoke("open_link", { target: "steamgriddb" }).catch((error) => notify(String(error), true));
});
async function saveGridKey(value) {
  const status = byId("grid-status");
  const buttons = [byId("grid-save"), byId("grid-remove")];
  buttons.forEach((button) => { button.disabled = true; });
  if (value) text(status, t("Conferindo a chave…"));
  const result = await request("set_steamgriddb_key", { value },
    value ? t("Chave da SteamGridDB salva. Buscando as capas que faltavam…") : t("Chave da SteamGridDB removida."));
  buttons.forEach((button) => { button.disabled = false; });
  text(status, t("Encontra capas que não estão na Steam."));
  if (result) {
    byId("grid-key").value = "";
    coverEpoch += 1;
    render();
  }
}
byId("grid-form").addEventListener("submit", (event) => {
  event.preventDefault();
  const value = byId("grid-key").value.trim();
  if (value) void saveGridKey(value);
});
byId("grid-remove").addEventListener("click", () => void saveGridKey(""));
document.addEventListener("visibilitychange", () => void refresh());
void listen("ligagame-error", (event) => notify(event.payload, true));
void listen("ligagame-update", () => void refresh());
void refresh();
void scanInstalled();
setInterval(refresh, 1500);
setInterval(() => {
  if (!document.hidden && !pending) void scanInstalled(true);
}, 45000);
