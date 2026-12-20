(function (global) {
  "use strict";
  const VERSION = "1.0.1";
  const METHODS = new Set(["GET", "POST", "PUT", "PATCH", "DELETE"]);
  function normalizePath(path) {
    if (typeof path !== "string" || !path.startsWith("/") || /[\u0000-\u001f]/.test(path)) throw new TypeError("Qorvexa route paths must be absolute URL paths");
    const clean = path.split("?")[0].split("#")[0] || "/";
    return clean.length > 1 ? clean.replace(/\/+$/, "") : "/";
  }
  function compilePattern(pattern) {
    const names = [];
    const parts = normalizePath(pattern).split("/").slice(1).map((part) => {
      if (part.startsWith(":")) {
        const name = part.slice(1);
        if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(name) || names.includes(name)) throw new TypeError("Invalid or duplicate route parameter in " + pattern);
        names.push(name);
        return "([^/]+)";
      }
      if (part === "*" || part.includes("*")) throw new TypeError("Wildcard routes are not supported");
      return part.replaceAll("$", "\\$").replace(/[.*+?^{}()|[\]\\]/g, "\\$&");
    });
    return { names, regex: new RegExp("^/" + parts.join("/") + "/?$") };
  }
  function prepareRoutes(routes) {
    if (!Array.isArray(routes) || routes.length === 0) throw new TypeError("Qorvexa router needs at least one route");
    const seen = new Set();
    return routes.map((route) => {
      if (!route || typeof route !== "object") throw new TypeError("Invalid route declaration");
      const method = String(route.method || "GET").toUpperCase();
      if (!METHODS.has(method)) throw new TypeError("Unsupported route method: " + method);
      if (typeof route.path !== "string" || typeof route.page !== "string" || !route.page.trim()) throw new TypeError("Every route needs a path and page identifier");
      const path = normalizePath(route.path), key = method + " " + path;
      if (seen.has(key)) throw new TypeError("Duplicate route: " + key);
      seen.add(key);
      return Object.freeze({ method, path, page: route.page, ...compilePattern(route.path) });
    });
  }
  function resolve(routes, input, method) {
    const url = input instanceof URL ? input : new URL(String(input), "https://qorvexa.invalid");
    const verb = String(method || "GET").toUpperCase();
    if (!METHODS.has(verb)) return null;
    const path = normalizePath(url.pathname);
    for (const route of routes) {
      if (route.method !== verb) continue;
      const match = route.regex.exec(path);
      if (!match) continue;
      const params = Object.create(null);
      route.names.forEach((name, index) => { try { params[name] = decodeURIComponent(match[index + 1]); } catch (_) { params[name] = match[index + 1]; } });
      return Object.freeze({ method: route.method, path: route.path, page: route.page, params: Object.freeze(params), query: new URLSearchParams(url.search) });
    }
    return null;
  }
  function createRouter(config) {
    if (!config || typeof config !== "object") throw new TypeError("Router configuration is required");
    const routes = prepareRoutes(config.routes), base = config.basePath ? normalizePath(config.basePath) : "";
    const root = config.root || global.document;
    const onNavigate = typeof config.onNavigate === "function" ? config.onNavigate : function () {};
    const notFound = typeof config.onNotFound === "function" ? config.onNotFound : function () {};
    let current = null;
    function stripBase(path) { if (!base) return path; if (path === base) return "/"; return path.startsWith(base + "/") ? path.slice(base.length) : path; }
    function matchUrl(url) {
      const parsed = url instanceof URL ? url : new URL(url, global.location.href);
      return resolve(routes, new URL(stripBase(parsed.pathname) + parsed.search, parsed.origin));
    }
    function dispatch(url, options) {
      const parsed = url instanceof URL ? url : new URL(url, global.location.href), match = matchUrl(parsed);
      if (!match) { current = null; notFound(Object.freeze({ url: parsed, method: "GET" })); return null; }
      current = match; onNavigate(match, Object.freeze({ url: parsed, replace: Boolean(options && options.replace) })); return match;
    }
    function navigate(destination, options) {
      const url = new URL(destination, global.location.href);
      if (url.origin !== global.location.origin) throw new TypeError("Qorvexa navigation only accepts same-origin destinations");
      if (!matchUrl(url)) return null;
      if (options && options.replace) global.history.replaceState({ qorvexa: true }, "", url.href);
      else global.history.pushState({ qorvexa: true }, "", url.href);
      return dispatch(url, options);
    }
    function onClick(event) {
      if (event.defaultPrevented || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
      const anchor = event.target && event.target.closest ? event.target.closest("a[data-qx-link]") : null;
      if (!anchor || anchor.target === "_blank" || anchor.hasAttribute("download")) return;
      const url = new URL(anchor.href, global.location.href);
      if (url.origin !== global.location.origin || !matchUrl(url)) return;
      event.preventDefault(); navigate(url.href);
    }
    function start() {
      if (!root || typeof root.addEventListener !== "function") throw new TypeError("Router root must support event listeners");
      root.addEventListener("click", onClick);
      global.addEventListener("popstate", () => dispatch(global.location.href));
      return dispatch(global.location.href);
    }
    function stop() { if (root && root.removeEventListener) root.removeEventListener("click", onClick); }
    return Object.freeze({ version: VERSION, start, stop, navigate, resolve: (url, method) => resolve(routes, url, method), current: () => current });
  }
  async function mountAll(scope) {
    const context = scope || global.document, declarations = context.querySelectorAll("script[type='application/json'][data-qvx-routes]"), mounted = [];
    for (const declaration of declarations) {
      const source = declaration.getAttribute("data-qvx-routes");
      if (!source) continue;
      const url = new URL(source, global.location.href);
      if (url.origin !== global.location.origin) throw new TypeError("Qorvexa route manifests must be same-origin");
      const response = await fetch(url.href, { credentials: "same-origin" });
      if (!response.ok) throw new Error("Qorvexa route manifest request failed: HTTP " + response.status);
      const manifest = await response.json();
      if (manifest.schemaVersion !== 1 || !Array.isArray(manifest.routes)) throw new TypeError("Unsupported Qorvexa route manifest");
      const router = createRouter({
        routes: manifest.routes,
        onNavigate: (route, meta) => {
          document.documentElement.dataset.qorvexaPage = route.page;
          document.dispatchEvent(new CustomEvent("qorvexa:navigate", { detail: { route, meta } }));
        },
        onNotFound: (detail) => document.dispatchEvent(new CustomEvent("qorvexa:not-found", { detail }))
      });
      router.start(); mounted.push(router);
    }
    return mounted;
  }
  global.QorvexaNavigation = Object.freeze({ version: VERSION, prepareRoutes, resolve, createRouter, mountAll });
  if (global.document.readyState === "loading") global.document.addEventListener("DOMContentLoaded", () => mountAll(global.document), { once: true });
  else mountAll(global.document);
})(window);
