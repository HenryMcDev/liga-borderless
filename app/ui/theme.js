"use strict";

// Tema do painel: "light", "dark" ou "auto" (segue o Windows).
// Carregado sem defer, antes do <body>, para o tema certo já valer na primeira pintura.
(() => {
  const root = document.documentElement;
  const modes = ["light", "dark", "auto"];
  const stored = localStorage.getItem("ligagame.theme");
  let mode = modes.includes(stored) ? stored : "dark";
  // Último tema do Windows informado pelo app (ver dashboard.systemTheme).
  let system = localStorage.getItem("ligagame.systemTheme") === "light" ? "light" : "dark";
  const resolve = () => (mode === "auto" ? system : mode);
  root.dataset.theme = resolve();

  const reducedMotion = matchMedia("(prefers-reduced-motion: reduce)");

  // Aplica o tema com animação: círculo a partir de `origin` ({ x, y }) ou esmaecimento.
  function paint(origin) {
    const next = resolve();
    if (root.dataset.theme === next) return;
    const swap = () => { root.dataset.theme = next; };
    if (!document.startViewTransition || reducedMotion.matches || document.hidden) {
      swap();
      return;
    }
    if (origin) root.classList.add("theme-reveal");
    const transition = document.startViewTransition(swap);
    transition.finished.finally(() => root.classList.remove("theme-reveal"));
    if (!origin) return;
    transition.ready.then(() => {
      const radius = Math.hypot(
        Math.max(origin.x, innerWidth - origin.x),
        Math.max(origin.y, innerHeight - origin.y),
      );
      root.animate(
        { clipPath: [`circle(0px at ${origin.x}px ${origin.y}px)`, `circle(${radius}px at ${origin.x}px ${origin.y}px)`] },
        { duration: 600, easing: "cubic-bezier(.4, 0, .2, 1)", pseudoElement: "::view-transition-new(root)" },
      );
    }).catch(() => {});
  }

  window.theme = {
    mode: () => mode,
    resolved: resolve,
    // Escolha do usuário: anima a partir do elemento clicado.
    set(value, origin) {
      if (!modes.includes(value)) return;
      mode = value;
      localStorage.setItem("ligagame.theme", value);
      paint(origin);
    },
    // Tema do Windows mudou (ou chegou do app ao abrir): esmaece se o modo for automático.
    setSystem(value) {
      const next = value === "light" ? "light" : "dark";
      if (next === system) return;
      system = next;
      localStorage.setItem("ligagame.systemTheme", next);
      paint();
    },
  };
})();
