"use strict";

const byId = (id) => document.getElementById(id);
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const { t, language, setLanguage, translateTree } = window.i18n;
const locale = language() === "en" ? "en-US" : "pt-BR";
const DEFAULT_SHORTCUT = "Ctrl+Alt+B";
const pages = {
  home: ["Meus jogos", "Um clique em Ativar tela cheia deixa o jogo sem bordas agora e em todas as próximas aberturas."],
  stats: ["Estatísticas", "Quanto tempo cada jogo passou em tela cheia sem bordas."],
  settings: ["Configurações", "Ajuste a inicialização, o atalho, o idioma e o seu perfil."],
};
const cardElements = new Map();
const iconCache = new Map();
const coverCache = new Map();
const animations = new WeakMap();
let page = "home";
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
  output.classList.toggle("error", error);
  if (message && !error) announcement = setTimeout(() => text(output, ""), 3500);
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
async function oneClick(entry) {
  const { row } = entry;
  const item = row.item && (currentCard(row.item.id) ?? row.item);
  entry.node.setAttribute("aria-busy", "true");
  try {
    if (item?.open && item.managed) {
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
  } finally {
    entry.node.removeAttribute("aria-busy");
  }
}

async function launch(entry) {
  const { item, game, title } = entry.row;
  entry.play.disabled = true;
  try {
    await invoke("launch_game", { gameId: game?.id ?? null, itemId: item?.id ?? null });
    notify(t("Abrindo {0}…", title));
  } catch (error) {
    notify(String(error), true);
  } finally {
    setTimeout(() => { entry.play.disabled = false; }, 3000);
  }
}

function openOptions(row) {
  const { item, title } = row;
  dialogEntry = row;
  text(byId("dialog-title"), title);
  byId("game-fields").hidden = !item;
  byId("choose-cover").hidden = !item;
  if (item) {
    const current = dialogItem();
    selectPreset(current.preset);
    showResolution(current, current.preset === 3);
    renderMonitors(current);
    byId("cursor-lock").checked = current.lockCursor;
  }
  text(byId("dialog-stats"), item && item.activations
    ? [t("{0} ativações", item.activations), formatDuration(item.seconds), formatSession(item)].filter(Boolean).join(" · ") : "");
  renderCompat();
  byId("card-dialog").showModal();
}

function showResolution(item, visible) {
  byId("resolution").hidden = !visible;
  if (!visible) return;
  const primary = dashboard.displays.find((display) => display.primary) ?? dashboard.displays[0];
  byId("res-width").value = item.width || primary?.width || 1920;
  byId("res-height").value = item.height || primary?.height || 1080;
}

function renderMonitors(item) {
  const select = byId("monitor");
  const options = [["", t("Onde a janela estiver")]];
  for (const display of dashboard.displays) {
    options.push([display.name, [
      t("Monitor {0}", display.number),
      display.primary ? t("principal") : "",
      `${display.width}×${display.height}`,
    ].filter(Boolean).join(" · ")]);
  }
  if (item.monitor && !dashboard.displays.some((display) => display.name === item.monitor)) {
    options.push([item.monitor, t("{0} (desconectado)", item.monitor)]);
  }
  select.replaceChildren(...options.map(([value, label]) => new Option(label, value)));
  select.value = item.monitor ?? "";
}

function renderCompat() {
  const item = dialogItem();
  const section = byId("compat");
  section.hidden = !item?.path;
  if (section.hidden) return;
  const installed = item.compat;
  text(byId("compat-state"), installed ? t("Instalado") : "");
  text(byId("compat-text"), installed
    ? t("O mod está na pasta do jogo e mantém a janela sem bordas por dentro dele. Remova se o jogo apresentar problemas.")
    : t("Para jogos que desfazem o modo sem bordas, como os feitos em Unreal Engine 3. Instala um mod na pasta do jogo, que passa a abrir sempre em tela cheia sem bordas. Jogos online e com anti-cheat são bloqueados."));
  byId("compat-confirm-row").hidden = installed;
  byId("compat-confirm").checked = false;
  text(byId("compat-action"), installed ? t("Remover mod") : t("Instalar mod"));
  byId("compat-action").disabled = !installed;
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
    node, button: node.querySelector(".toggle"), options: node.querySelector(".options"),
    favorite: node.querySelector(".favorite-star"), play: node.querySelector(".play-button"),
    title: node.querySelector("h2"), state: node.querySelector(".state-text"),
    process: node.querySelector(".process"), monogram: node.querySelector(".monogram"),
    image: document.createElement("img"),
  };
  entry.image.alt = "";
  entry.image.hidden = true;
  entry.image.className = "app-icon";
  entry.monogram.after(entry.image);
  entry.button.addEventListener("click", () => void oneClick(entry));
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
  entry.options.addEventListener("click", () => openOptions(entry.row));
  return entry;
}

function updateCard(entry, row) {
  entry.row = row;
  const { item, game, title } = row;
  const personal = Boolean(row.autoId);
  const global = !dashboard.disableAutoApply && (dashboard.autoFullscreenAll || row.favorite);
  const launchable = !item?.open && Boolean(game || item?.path);
  const signature = JSON.stringify([title, item?.id, item?.applied, item?.managed, item?.open, row.favorite, game?.source, personal, global, launchable]);
  if (entry.signature !== signature) {
    entry.signature = signature;
    // applied: tela cheia confirmada · pending: aplicando · open: aberto em janela
    // armed: vai abrir em tela cheia · idle: fechado, sem automação
    const state = item?.applied ? "applied" : item?.managed ? "pending" : item?.open ? "open"
      : personal || global ? "armed" : "idle";
    entry.node.dataset.state = state;
    text(entry.monogram, Array.from(title).slice(0, 2).join("").toUpperCase());
    text(entry.title, title);
    entry.title.title = title;
    text(entry.state, t({
      applied: "Tela cheia ativa",
      pending: "Aplicando…",
      open: "Aberto em janela",
      armed: personal ? "Tela cheia ao abrir" : "Regra geral ao abrir",
      idle: game ? "Instalado" : "Fechado",
    }[state]));
    text(entry.process, game?.source ?? "");
    text(entry.favorite, row.favorite ? "★" : "☆");
    entry.favorite.setAttribute("aria-pressed", String(row.favorite));
    entry.favorite.setAttribute("aria-label", t("Favorito · {0}", title));
    entry.favorite.title = row.favorite ? t("Remover dos favoritos") : t("Adicionar aos favoritos");
    entry.play.hidden = !launchable;
    entry.play.setAttribute("aria-label", t("Jogar · {0}", title));
    const onlyGlobal = state === "armed" && !personal;
    text(entry.button, t({
      applied: "Sair da tela cheia",
      pending: "Sair da tela cheia",
      open: "Ativar tela cheia",
      armed: onlyGlobal ? "Automático pela regra geral" : "Desativar",
      idle: "Ativar tela cheia",
    }[state]));
    entry.button.disabled = onlyGlobal;
    entry.button.title = state === "open" ? t("Coloca em tela cheia agora e nas próximas aberturas")
      : state === "idle" ? t("Este jogo vai abrir sempre em tela cheia") : "";
    entry.button.setAttribute("aria-label", `${entry.button.textContent} · ${title}`);
    entry.options.setAttribute("aria-label", t("Opções de {0}", title));
    entry.options.title = t("Opções");
  }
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
    const timestamp = sessionTime(item);
    if (timestamp !== null) row.lastActivation = Math.max(row.lastActivation ?? timestamp, timestamp);
    row.customCover ??= item.customCover;
    rows.set(identity, row);
  }
  return [...rows.values()].sort((a, b) => {
    const byName = a.title.localeCompare(b.title, locale, { numeric: true });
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

function renderCollection() {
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
  const groups = [byId("running"), byId("closed")];
  const grids = groups.map((section) => section.querySelector(".cards"));
  const counts = [0, 0];
  for (const row of visible) {
    const group = row.item?.open ? 0 : 1;
    const grid = grids[group];
    const index = counts[group]++;
    let entry = cardElements.get(row.id);
    if (!entry) {
      entry = createCard();
      cardElements.set(row.id, entry);
    }
    updateCard(entry, row);
    if (grid.children[index] !== entry.node) grid.insertBefore(entry.node, grid.children[index] ?? null);
  }
  groups.forEach((section, index) => {
    section.hidden = counts[index] === 0;
    text(section.querySelector(".group-count"), counts[index]);
  });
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

function renderStats() {
  const games = [...dashboard.stats].sort((a, b) => b.seconds - a.seconds || b.activations - a.activations);
  const seconds = games.reduce((sum, game) => sum + game.seconds, 0);
  const activations = games.reduce((sum, game) => sum + game.activations, 0);
  text(byId("stat-time"), formatDuration(seconds));
  text(byId("stat-activations"), activations.toLocaleString(locale));
  text(byId("stat-games"), games.length.toLocaleString(locale));
  text(byId("stat-top"), games[0]?.title ?? "—");
  const key = JSON.stringify(games.slice(0, 15));
  const list = byId("stat-list");
  byId("stat-empty").hidden = games.length > 0;
  if (list.dataset.state === key) return;
  list.dataset.state = key;
  const max = Math.max(1, games[0]?.seconds ?? 1);
  list.replaceChildren(...games.slice(0, 15).map((game) => {
    const item = document.createElement("li");
    const head = document.createElement("div");
    head.className = "stat-head";
    const name = document.createElement("strong");
    text(name, game.title);
    const detail = document.createElement("span");
    text(detail, [formatDuration(game.seconds), t("{0} ativações", game.activations), formatSession(game)]
      .filter(Boolean).join(" · "));
    head.append(name, detail);
    const bar = document.createElement("progress");
    bar.max = max;
    bar.value = game.seconds;
    bar.setAttribute("aria-label", game.title);
    item.append(head, bar);
    return item;
  }));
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
  text(byId("hidden-empty"), entries.size === 0 ? t("Nenhum. Oculte pelo menu ⋯ do card.")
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
  text(byId("title"), t(pages[page][0]));
  text(byId("description"), t(pages[page][1]));
  const showingGames = page === "home";
  byId("collection").hidden = !showingGames;
  byId("add").hidden = !showingGames;
  byId("scan").disabled = catalogueStatus === "loading";
  text(byId("scan"), catalogueStatus === "loading" ? t("Buscando…") : t("Procurar agora"));
  byId("stats").hidden = page !== "stats";
  byId("settings").hidden = page !== "settings";
  document.querySelectorAll("[data-page]").forEach((button) => {
    if (button.dataset.page === page) button.setAttribute("aria-current", "page");
    else button.removeAttribute("aria-current");
  });
  if (!dashboard) return;

  syncTheme();
  text(byId("shortcut"), dashboard.hotkey
    ? t("{0} na janela em foco", dashboard.shortcut.replaceAll("+", " + "))
    : t("Atalho global indisponível"));
  selectAutomation(dashboard.disableAutoApply ? 0 : dashboard.autoFullscreenAll ? 2 : 1);
  if (showingGames) renderCollection();
  if (page === "stats") renderStats();
  if (page === "settings") renderSettings();
}

function animate(target) {
  animations.get(target)?.cancel();
  if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  animations.set(target, target.animate([{ opacity: 0 }, { opacity: 1 }], {
    duration: 260, easing: "ease-out",
  }));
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

// O instalador fecha o app sozinho; os botões ficam travados até lá.
async function installUpdate() {
  const buttons = [byId("update-now"), byId("download-update")];
  buttons.forEach((button) => { button.disabled = true; });
  notify(t("Baixando a atualização…"));
  try {
    await invoke("install_update");
  } catch (error) {
    notify(String(error), true);
    byId("update-releases").hidden = false;
    buttons.forEach((button) => { button.disabled = false; });
  }
}
document.querySelectorAll("[data-page]").forEach((button) => {
  button.addEventListener("click", () => {
    if (page === button.dataset.page) return;
    page = button.dataset.page;
    byId("search").value = "";
    render();
    animate(document.querySelector("main"));
  });
});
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
byId("add").addEventListener("click", () => void request("choose_executables"));
byId("quit").addEventListener("click", () => void request("quit"));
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
byId("compat-confirm").addEventListener("change", (event) => {
  byId("compat-action").disabled = !event.target.checked;
});
byId("compat-action").addEventListener("click", async () => {
  const saved = dialogEntry?.item;
  const item = dialogItem();
  if (!item) return;
  const value = !item.compat;
  byId("compat-action").disabled = true;
  await change({ type: "compat", id: item.id, value },
    value ? t("Mod instalado. Abra o jogo novamente para aplicar.") : t("Mod removido da pasta do jogo."));
  if (dialogEntry?.item === saved) renderCompat();
});
const selectPreset = picker("preset", async (value) => {
  const entry = dialogEntry;
  const item = dialogItem();
  if (value === "3" && !(item.width && item.height)) {
    // Sem resolução salva ainda: mostra os campos e só grava ao clicar em Salvar.
    selectPreset(value);
    showResolution(item, true);
    byId("res-width").focus();
    return;
  }
  const result = await change({ type: "preset", id: entry.item.id, value: Number(value) }, t("Modo salvo para a próxima ativação."));
  if (result && dialogEntry === entry) {
    selectPreset(value);
    showResolution(dialogItem(), value === "3");
  }
});
byId("resolution").addEventListener("submit", async (event) => {
  event.preventDefault();
  const entry = dialogEntry;
  const width = Number(byId("res-width").value);
  const height = Number(byId("res-height").value);
  const result = await change({ type: "resolution", id: entry.item.id, width, height },
    t("Resolução {0}×{1} salva para a próxima ativação.", width, height));
  if (result && dialogEntry === entry) selectPreset(3);
});
byId("monitor").addEventListener("change", (event) => {
  void change({ type: "monitor", id: dialogEntry.item.id, value: event.target.value || null },
    t("Monitor salvo para a próxima ativação."));
});
byId("cursor-lock").addEventListener("change", (event) => {
  void change({ type: "cursorLock", id: dialogEntry.item.id, value: event.target.checked },
    event.target.checked ? t("O mouse ficará preso na janela do jogo.") : t("O mouse está livre de novo."));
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
void listen("ligagame-library", () => { byId("search").value = ""; void refresh(); });
void refresh();
void scanInstalled();
setInterval(refresh, 1500);
setInterval(() => {
  if (page === "home" && !document.hidden && !pending) void scanInstalled(true);
}, 45000);
