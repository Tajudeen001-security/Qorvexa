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


  const MAX_VIRTUAL_ITEMS = 1000000;

  function canonicalItemKey(value) {
    if (typeof value === "string" && value.length > 0 && value.length <= 256) return "s:" + value;
    if (typeof value === "number" && Number.isFinite(value)) return "n:" + String(value);
    fail("virtual-list item keys must be non-empty strings or finite numbers");
  }

  function itemKey(item, keyName) {
    if (!item || typeof item !== "object" || Array.isArray(item) || !Object.hasOwn(item, keyName)) {
      fail("each virtual-list item must be an object with its configured key");
    }
    return canonicalItemKey(item[keyName]);
  }

  function validateVirtualItems(items, keyName) {
    if (!Array.isArray(items)) fail("virtual-list items must be an array");
    if (items.length > MAX_VIRTUAL_ITEMS) fail("virtual list exceeds the maximum item count");
    const keys = new Set();
    for (const item of items) {
      const key = itemKey(item, keyName);
      if (keys.has(key)) fail("virtual-list item keys must be unique");
      keys.add(key);
    }
    return items.slice();
  }

  function virtualWindow(totalCount, rowHeight, viewportHeight, scrollOffset, overscan) {
    if (!Number.isSafeInteger(totalCount) || totalCount < 0 || totalCount > MAX_VIRTUAL_ITEMS) {
      fail("virtual-list item count is outside the supported range");
    }
    if (!Number.isFinite(rowHeight) || rowHeight <= 0) fail("virtual-list row height must be finite and greater than zero");
    if (!Number.isFinite(viewportHeight) || viewportHeight < 0) fail("virtual-list viewport height must be finite and non-negative");
    if (!Number.isFinite(scrollOffset)) fail("virtual-list scroll offset must be finite");
    if (!Number.isSafeInteger(overscan) || overscan < 0 || overscan > 100) fail("virtual-list overscan must be an integer from 0 to 100");
    const maxScroll = Math.max(0, totalCount * rowHeight - viewportHeight);
    const offset = Math.min(Math.max(0, scrollOffset), maxScroll);
    const firstVisible = Math.min(totalCount, Math.floor(offset / rowHeight));
    const visibleCount = Math.min(totalCount, Math.ceil(viewportHeight / rowHeight));
    return {
      start: Math.max(0, firstVisible - overscan),
      end: Math.min(totalCount, firstVisible + visibleCount + overscan),
      totalCount: totalCount
    };
  }

  /*
   * Mount a fixed-height, keyed virtual list into a dedicated element.
   * renderItem must return a DOM node (or a scalar rendered as text), never HTML.
   */
  function mountVirtualList(root, options) {
    if (!root || root.nodeType !== 1) fail("virtual-list target must be an element");
    const config = options || {};
    if (typeof config.renderItem !== "function") fail("virtual-list renderItem callback is required");
    const keyName = config.key || "id";
    if (typeof keyName !== "string" || !/^[A-Za-z_$][A-Za-z0-9_$]*$/.test(keyName)) fail("virtual-list key must be a property name");
    const rowHeight = config.rowHeight === undefined ? 56 : config.rowHeight;
    const overscan = config.overscan === undefined ? 4 : config.overscan;
    const fixedHeight = config.viewportHeight;
    if (!Number.isFinite(rowHeight) || rowHeight <= 0) fail("virtual-list row height must be finite and greater than zero");
    if (!Number.isSafeInteger(overscan) || overscan < 0 || overscan > 100) fail("virtual-list overscan must be an integer from 0 to 100");
    if (fixedHeight !== undefined && (!Number.isFinite(fixedHeight) || fixedHeight < 0)) {
      fail("virtual-list viewport height must be finite and non-negative");
    }

    let items = validateVirtualItems(config.items || [], keyName);
    let rows = new Map();
    let lastRange = null;
    let destroyed = false;
    let renderPending = false;
    let frameHandle = null;
    const originalRole = root.getAttribute("role");
    const originalHeight = root.style.height;
    const originalOverflow = root.style.overflowY;
    const originalPosition = root.style.position;
    const spacer = document.createElement("div");
    spacer.className = "qvx-virtual-spacer";
    spacer.setAttribute("role", "presentation");
    root.classList.add("qvx-virtual-list");
    root.style.overflowY = "auto";
    if (!root.style.position || root.style.position === "static") root.style.position = "relative";
    if (fixedHeight !== undefined) root.style.height = fixedHeight + "px";
    if (!originalRole) root.setAttribute("role", "list");
    if (config.label) root.setAttribute("aria-label", String(config.label));
    root.setAttribute("data-qvx-virtual-list", "1");
    root.replaceChildren(spacer);

    function currentViewportHeight() {
      const measured = Number(root.clientHeight);
      return measured > 0 ? measured : (fixedHeight === undefined ? 0 : fixedHeight);
    }

    function render() {
      if (destroyed) return;
      const viewportHeight = currentViewportHeight();
      const range = virtualWindow(items.length, rowHeight, viewportHeight, Number(root.scrollTop) || 0, overscan);
      spacer.style.height = (items.length * rowHeight) + "px";
      spacer.setAttribute("aria-hidden", "false");
      root.setAttribute("aria-setsize", String(items.length));
      const nextRows = new Map();
      const visibleRows = [];

      for (let index = range.start; index < range.end; index += 1) {
        const item = items[index];
        const key = itemKey(item, keyName);
        const cached = rows.get(key);
        let row;
        if (cached && cached.item === item) {
          row = cached.row;
        } else {
          row = document.createElement("div");
          row.className = "qvx-virtual-row";
          const rendered = config.renderItem(item, index);
          if (rendered && typeof rendered === "object" && rendered.nodeType) {
            row.appendChild(rendered);
          } else if (rendered === null || rendered === undefined) {
            // Empty row is permitted for intentionally filtered content.
          } else if (["string", "number", "boolean"].includes(typeof rendered)) {
            row.textContent = String(rendered);
          } else {
            fail("renderItem must return a DOM node or a scalar text value");
          }
        }
        row.style.position = "absolute";
        row.style.insetInline = "0";
        row.style.top = "0";
        row.style.height = rowHeight + "px";
        row.style.transform = "translateY(" + (index * rowHeight) + "px)";
        row.setAttribute("role", "listitem");
        row.setAttribute("aria-posinset", String(index + 1));
        row.setAttribute("data-qvx-key", key);
        row.setAttribute("data-qvx-index", String(index));
        nextRows.set(key, { item: item, row: row });
        visibleRows.push(row);
      }

      spacer.replaceChildren.apply(spacer, visibleRows);
      rows = nextRows;
      if (!lastRange || lastRange.start !== range.start || lastRange.end !== range.end ||
          lastRange.totalCount !== range.totalCount) {
        lastRange = range;
        if (typeof config.onRangeChange === "function") config.onRangeChange(Object.assign({}, range));
      }
    }

    function scheduleRender() {
      if (destroyed || renderPending) return;
      renderPending = true;
      if (typeof global.requestAnimationFrame === "function") {
        frameHandle = global.requestAnimationFrame(function () {
          renderPending = false;
          frameHandle = null;
          render();
        });
      } else {
        renderPending = false;
        render();
      }
    }

    function onScroll() { scheduleRender(); }
    root.addEventListener("scroll", onScroll, { passive: true });
    let resizeObserver = null;
    if (typeof global.ResizeObserver === "function") {
      resizeObserver = new global.ResizeObserver(scheduleRender);
      resizeObserver.observe(root);
    } else if (typeof global.addEventListener === "function") {
      global.addEventListener("resize", scheduleRender);
    }

    function setItems(nextItems) {
      items = validateVirtualItems(nextItems, keyName);
      render();
      return api;
    }

    const api = {
      setItems: setItems,
      appendItem: function (item) { return setItems(items.concat([item])); },
      prependItem: function (item) { return setItems([item].concat(items)); },
      insertItem: function (index, item) {
        if (!Number.isSafeInteger(index) || index < 0 || index > items.length) fail("virtual-list insertion index is invalid");
        const next = items.slice();
        next.splice(index, 0, item);
        return setItems(next);
      },
      updateItem: function (key, patch) {
        const sought = canonicalItemKey(key);
        const index = items.findIndex(function (item) { return itemKey(item, keyName) === sought; });
        if (index < 0) return false;
        if (!patch || typeof patch !== "object" || Array.isArray(patch)) fail("virtual-list item updates require an object patch");
        const nextItem = Object.assign({}, items[index], patch);
        if (itemKey(nextItem, keyName) !== sought) fail("virtual-list item updates cannot change the item key");
        const next = items.slice();
        next[index] = nextItem;
        setItems(next);
        return true;
      },
      removeItem: function (key) {
        const sought = canonicalItemKey(key);
        const index = items.findIndex(function (item) { return itemKey(item, keyName) === sought; });
        if (index < 0) return false;
        const next = items.slice();
        next.splice(index, 1);
        setItems(next);
        return true;
      },
      scrollToIndex: function (index, align) {
        if (!Number.isSafeInteger(index) || index < 0 || index >= items.length) fail("virtual-list scroll index is outside the collection");
        const height = currentViewportHeight();
        const top = index * rowHeight;
        const bottom = top + rowHeight;
        const currentTop = Number(root.scrollTop) || 0;
        const currentBottom = currentTop + height;
        let target = currentTop;
        if (align === "start") target = top;
        else if (align === "center") target = top - (height - rowHeight) / 2;
        else if (align === "end") target = bottom - height;
        else if (top < currentTop) target = top;
        else if (bottom > currentBottom) target = bottom - height;
        root.scrollTop = Math.max(0, Math.min(target, Math.max(0, items.length * rowHeight - height)));
        render();
        return api;
      },
      getItems: function () { return items.slice(); },
      getRenderedRange: function () { return lastRange ? Object.assign({}, lastRange) : { start: 0, end: 0, totalCount: items.length }; },
      render: render,
      destroy: function () {
        if (destroyed) return;
        destroyed = true;
        root.removeEventListener("scroll", onScroll);
        if (resizeObserver) resizeObserver.disconnect();
        else if (typeof global.removeEventListener === "function") global.removeEventListener("resize", scheduleRender);
        if (frameHandle !== null && typeof global.cancelAnimationFrame === "function") {
          global.cancelAnimationFrame(frameHandle);
        }
        root.replaceChildren();
        root.classList.remove("qvx-virtual-list");
        root.style.height = originalHeight;
        root.style.overflowY = originalOverflow;
        root.style.position = originalPosition;
        if (originalRole === null) root.removeAttribute("role");
        else root.setAttribute("role", originalRole);
        root.removeAttribute("data-qvx-virtual-list");
        root.removeAttribute("aria-setsize");
        if (config.label) root.removeAttribute("aria-label");
      }
    };

    render();
    return Object.freeze(api);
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

  global.QorvexaWeb = Object.freeze({ version: VERSION, mount, mountAll, mountVirtualList, virtualWindow });
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", () => mountAll(document), { once: true });
  } else {
    mountAll(document);
  }
})(window);
