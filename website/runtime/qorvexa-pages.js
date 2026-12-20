(function (global) {
  "use strict";
  const PAGES = Object.freeze({
    academy_lessons: "/qorvexa/academy_lessons.manifest.json",
    academy_playground: "/qorvexa/academy_playground.manifest.json"
  });
  let active = null, sequence = 0;
  async function render(route) {
    const target = document.querySelector("[data-qvx-page-host]");
    if (!target || !route || !Object.hasOwn(PAGES, route.page)) return;
    const request = ++sequence;
    target.setAttribute("aria-busy", "true");
    try {
      const response = await fetch(PAGES[route.page], { credentials: "same-origin" });
      if (!response.ok) throw new Error("Page manifest request failed: HTTP " + response.status);
      const manifest = await response.json();
      if (request !== sequence) return;
      if (!global.QorvexaWeb) throw new Error("Qorvexa UI runtime is not loaded");
      active = global.QorvexaWeb.mount(target, manifest);
      target.removeAttribute("aria-busy");
      target.dispatchEvent(new CustomEvent("qorvexa:page-ready", { detail: { page: route.page, component: active.component } }));
    } catch (error) {
      if (request !== sequence) return;
      target.replaceChildren();
      const message = document.createElement("p");
      message.setAttribute("role", "alert");
      message.textContent = "This Qorvexa page could not be loaded. " + error.message;
      target.appendChild(message);
      target.removeAttribute("aria-busy");
    }
  }
  document.addEventListener("qorvexa:navigate", (event) => render(event.detail && event.detail.route));
  global.QorvexaPages = Object.freeze({ render, current: () => active });
})(window);
