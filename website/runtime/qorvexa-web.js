/* Qorvexa Web Runtime v1 — first-party, framework-independent browser adapter.
 * Input is a compiler-produced Qorvexa UI manifest. No eval, Function, or innerHTML.
 */
(function (global) {
  "use strict";

  const VERSION = "1.1.0";
  const EVENT_NAMES = new Set(["activate", "input", "change", "submit"]);
  const URL_SCHEMES = new Set(["http:", "https:", "mailto:", "tel:"]);

  function fail(message) {
    throw new Error("Qorvexa Web Runtime: " + message);
  }

  function validateManifest(manifest) {
    if (!manifest || manifest.schemaVersion !== 1 || manifest.runtime !== "qorvexa-web") {
      fail("unsupported or invalid manifest schema");
    }
    if (typeof manifest.component !== "string" || !manifest.component.trim()) {
      fail("component name is required");
    }
    if (!Array.isArray(manifest.states) || !manifest.root) {
      fail("manifest states and root are required");
    }
    const state = Object.create(null);
    for (const item of manifest.states) {
      if (!item || typeof item.name !== "string" || !item.name || Object.hasOwn(state, item.name)) {
        fail("state names must be unique non-empty strings");
      }
      state[item.name] = readValue(item.initial);
    }
    validateWidget(manifest.root, state);
    return state;
  }

  function readValue(value) {
    if (!value || typeof value.type !== "string") fail("invalid typed value");
    if (value.type === "integer" && Number.isSafeInteger(value.value)) return value.value;
    if (value.type === "boolean" && typeof value.value === "boolean") return value.value;
    if (value.type === "string" && typeof value.value === "string") return value.value;
    if (value.type === "binding" && typeof value.name === "string") return { binding: value.name };
    fail("value does not match its declared type");
  }

  function validateWidget(widget, state) {
    const kinds = new Set(["surface", "button", "text", "image", "textInput", "checkbox", "badge", "avatar", "divider", "link", "progress"]);
    const layouts = new Set(["flow", "row", "column", "overlay", "card", "grid", "scroll"]);
    if (!widget || !kinds.has(widget.kind) || !layouts.has(widget.layout)) fail("invalid widget node");
    if (!Array.isArray(widget.children) || !Array.isArray(widget.events)) fail("invalid widget children or events");
    if (widget.value && widget.value.type === "binding" && !Object.hasOwn(state, widget.value.name)) {
      fail("widget references unknown state " + widget.value.name);
    }
    if (widget.kind === "progress") {
      const progress = readValue(widget.value);
      if (!Number.isInteger(progress) || progress < 0 || progress > 100) fail("progress value must be an integer from 0 to 100");
    }
    if (widget.kind === "link") {
      const href = resolve(widget.value, state);
      if (!safeUrl(href)) fail("link destination URL is not allowed");
    }
    if (widget.kind === "avatar" && widget.value) {
      const source = resolve(widget.value, state);
      if (!safeUrl(source)) fail("avatar image URL is not allowed");
    }
    for (const binding of widget.events) {
      if (!binding || !EVENT_NAMES.has(binding.event) || !Object.hasOwn(state, binding.state)) fail("invalid event binding");
      const op = binding.operation;
      if (!op || !["set", "eventValue", "increment"].includes(op.kind)) fail("invalid state operation");
      if (op.kind === "increment" && (!Number.isSafeInteger(op.amount) || typeof state[binding.state] !== "number")) {
        fail("increment requires a safe integer state");
      }
      if (op.kind === "set") {
        const next = readValue(op.value);
        if (typeof next !== typeof state[binding.state]) fail("state assignment type mismatch");
      }
    }
    for (const child of widget.children) validateWidget(child, state);
  }

  function resolve(value, state) {
    if (!value) return null;
    const parsed = readValue(value);
    return parsed && typeof parsed === "object" && Object.hasOwn(parsed, "binding")
      ? state[parsed.binding] : parsed;
  }

  function safeUrl(value) {
    if (typeof value !== "string" || !value.trim() || /[\u0000-\u001f]/.test(value) || value.startsWith("//")) return false;
    const match = value.match(/^([a-z][a-z0-9+.-]*):/i);
    return !match || URL_SCHEMES.has(match[1].toLowerCase() + ":");
  }

  function dispatch(state, widget, eventName, eventValue) {
    const matching = widget.events.filter((binding) => binding.event === eventName);
    if (!matching.length) return false;
    const candidate = Object.assign(Object.create(null), state);
    for (const binding of matching) {
      const current = candidate[binding.state];
      let next;
      if (binding.operation.kind === "set") {
        next = readValue(binding.operation.value);
      } else if (binding.operation.kind === "eventValue") {
        next = eventValue;
      } else {
        next = current + binding.operation.amount;
      }
      if (typeof next !== typeof current ||
          (typeof next === "number" && !Number.isSafeInteger(next)) ||
          (typeof next === "string" && next.length > 1048576)) {
        fail("event produced an invalid value for state " + binding.state);
      }
      candidate[binding.state] = next;
    }
    for (const key of Object.keys(state)) delete state[key];
    for (const key of Object.keys(candidate)) state[key] = candidate[key];
    return true;
  }

  function createNode(widget, state, path, rerender) {
    let element;
    switch (widget.kind) {
      case "surface":
        element = document.createElement("div");
        element.className = "qvx-surface qvx-layout-" + widget.layout;
        if (widget.role === "card" || widget.layout === "card") element.classList.add("qvx-card");
        if (widget.layout === "scroll") {
          element.classList.add("qvx-scroll");
          element.setAttribute("tabindex", "0");
        }
        break;
      case "button":
        element = document.createElement("button");
        element.type = "button";
        element.className = "qvx-button";
        element.textContent = String(resolve(widget.value, state) ?? "");
        element.addEventListener("click", () => {
          if (dispatch(state, widget, "activate", null)) rerender();
        });
        break;
      case "text":
        element = document.createElement("span");
        element.className = "qvx-text";
        element.textContent = String(resolve(widget.value, state) ?? "");
        break;
      case "image": {
        const source = resolve(widget.value, state);
        if (!safeUrl(source)) fail("image source URL is not allowed");
        element = document.createElement("img");
        element.src = source;
        element.alt = widget.accessibility && widget.accessibility.label || "";
        element.loading = "lazy";
        break;
      }
      case "textInput":
        element = document.createElement("input");
        element.type = "text";
        element.className = "qvx-input";
        element.value = String(resolve(widget.value, state) ?? "");
        element.setAttribute("aria-label", widget.accessibility && widget.accessibility.label || "Text input");
        element.addEventListener("input", (event) => {
          if (dispatch(state, widget, "input", event.target.value)) rerender();
        });
        break;
      case "checkbox":
        element = document.createElement("input");
        element.type = "checkbox";
        element.className = "qvx-checkbox";
        element.checked = Boolean(resolve(widget.value, state));
        element.setAttribute("aria-label", widget.accessibility && widget.accessibility.label || "Checkbox");
        element.addEventListener("change", (event) => {
          if (dispatch(state, widget, "change", event.target.checked)) rerender();
        });
        break;
      case "badge":
        element = document.createElement("span");
        element.className = "qvx-badge";
        element.textContent = String(resolve(widget.value, state) ?? "");
        break;
      case "avatar": {
        const source = resolve(widget.value, state);
        const label = widget.accessibility && widget.accessibility.label || "User";
        if (source) {
          if (!safeUrl(source)) fail("avatar image URL is not allowed");
          element = document.createElement("img");
          element.src = source;
          element.alt = label;
          element.loading = "lazy";
          element.className = "qvx-avatar";
        } else {
          element = document.createElement("span");
          element.className = "qvx-avatar qvx-avatar-initials";
          const words = label.trim().split(/\\s+/).filter(Boolean);
          element.textContent = words.slice(0, 2).map((part) => Array.from(part)[0] || "").join("").toUpperCase();
          element.setAttribute("aria-label", label);
        }
        break;
      }
      case "divider":
        element = document.createElement("hr");
        element.className = "qvx-divider";
        break;
      case "link": {
        const href = resolve(widget.value, state);
        if (!safeUrl(href)) fail("link destination URL is not allowed");
        element = document.createElement("a");
        element.className = "qvx-link";
        element.href = href;
        element.textContent = widget.accessibility && widget.accessibility.label || href;
        break;
      }
      case "progress":
        element = document.createElement("progress");
        element.className = "qvx-progress";
        element.max = 100;
        element.value = Number(resolve(widget.value, state));
        element.setAttribute("aria-label", widget.accessibility && widget.accessibility.label || "Progress");
        break;

      default:
        fail("unsupported widget kind");
    }
    element.setAttribute("data-qvx-path", path.join("."));
    if (widget.accessibility && widget.accessibility.role) {
      element.setAttribute("role", widget.accessibility.role);
    }
    if (widget.accessibility && widget.accessibility.label && widget.kind !== "button" &&
        widget.kind !== "textInput" && widget.kind !== "checkbox" && widget.kind !== "image" &&
        widget.kind !== "link" && widget.kind !== "avatar") {
      element.setAttribute("aria-label", widget.accessibility.label);
    }
    for (let index = 0; index < widget.children.length; index += 1) {
      element.appendChild(createNode(widget.children[index], state, path.concat(index), rerender));
    }
    return element;
  }

  function mount(root, manifest) {
    if (!root || root.nodeType !== 1) fail("mount target must be an element");
    const state = validateManifest(manifest);
    function render() {
      const focused = root.contains(document.activeElement) ? document.activeElement : null;
      const focusPath = focused && focused.getAttribute("data-qvx-path");
      const selectionStart = focused && typeof focused.selectionStart === "number" ? focused.selectionStart : null;
      const selectionEnd = focused && typeof focused.selectionEnd === "number" ? focused.selectionEnd : null;
      const tree = createNode(manifest.root, state, [], render);
      tree.classList.add("qorvexa-component");
      tree.setAttribute("data-qvx-component", manifest.component);
      root.replaceChildren(tree);
      if (focusPath !== null) {
        const nextFocus = Array.from(root.querySelectorAll("[data-qvx-path]"))
          .find((node) => node.getAttribute("data-qvx-path") === focusPath);
        if (nextFocus) {
          nextFocus.focus();
          if (selectionStart !== null && typeof nextFocus.setSelectionRange === "function") {
            try { nextFocus.setSelectionRange(selectionStart, selectionEnd); } catch (_) {}
          }
        }
      }
    }
    render();
    root.setAttribute("data-qvx-mounted", VERSION);
    return Object.freeze({
      component: manifest.component,
      version: VERSION,
      getState: () => Object.freeze(Object.assign({}, state)),
      render
    });
  }

  async function mountAll(scope) {
    const context = scope || document;
    const scripts = context.querySelectorAll('script[type="application/json"][data-qvx-manifest]');
    const mounted = [];
    for (const script of scripts) {
      const selector = script.getAttribute("data-qvx-target");
      if (!selector) continue;
      const target = context.querySelector(selector);
      if (!target) fail("manifest target not found: " + selector);
      let manifest;
      const source = script.getAttribute("data-qvx-src");
      try {
        if (source) {
          const url = new URL(source, document.baseURI);
          if (url.origin !== global.location.origin) fail("manifest source must be same-origin");
          const response = await fetch(url.href, { credentials: "same-origin" });
          if (!response.ok) fail("manifest request failed with HTTP " + response.status);
          manifest = await response.json();
        } else {
          manifest = JSON.parse(script.textContent);
        }
      } catch (error) {
        fail(error && error.message ? error.message : "manifest JSON is invalid");
      }
      mounted.push(mount(target, manifest));
    }
    return mounted;
  }

  global.QorvexaWeb = Object.freeze({ version: VERSION, mount, mountAll });
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", () => mountAll(document), { once: true });
  } else {
    mountAll(document);
  }
})(window);
