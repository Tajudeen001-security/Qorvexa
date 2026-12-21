(function (global) {
  "use strict";
  const DEFAULT_PAGES = Object.freeze({
    academy_lessons: "/qorvexa/academy_lessons.manifest.json",
    academy_playground: "/qorvexa/academy_playground.manifest.json"
  });
  let pageMap = DEFAULT_PAGES, active = null, sequence = 0;
  function loadPageMap() {
    const declaration = document.querySelector("script[type='application/json'][data-qvx-page-map]");
    if (!declaration) return Promise.resolve(pageMap);
    try {
      const parsed = JSON.parse(declaration.textContent);
      if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) throw new TypeError("Page map must be an object");
      const safe = Object.create(null);
      for (const [name, path] of Object.entries(parsed)) {
        if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(name) || typeof path !== "string") throw new TypeError("Invalid page map entry");
        const url = new URL(path, document.baseURI);
        if (url.origin !== global.location.origin) throw new TypeError("Page manifests must be same-origin");
        safe[name] = url.href;
      }
      pageMap = Object.freeze(safe);
      return Promise.resolve(pageMap);
    } catch (error) {
      return Promise.reject(error);
    }
  }
  const pageMapReady = loadPageMap();
  async function render(route) {
    const target = document.querySelector("[data-qvx-page-host]");
    if (!target || !route) return;
    const request = ++sequence;
    target.setAttribute("aria-busy", "true");
    try {
      const pages = await pageMapReady;
      if (!Object.hasOwn(pages, route.page)) return;
      const response = await fetch(pages[route.page], { credentials: "same-origin" });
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
  global.QorvexaPages = Object.freeze({ render, current: () => active, pageMap: () => pageMap });
})(window);
