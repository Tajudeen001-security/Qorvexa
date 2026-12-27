"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");

class FakeElement {
  constructor(tagName) {
    this.tagName = tagName.toUpperCase();
    this.nodeType = 1;
    this.children = [];
    this.parentNode = null;
    this.attributes = Object.create(null);
    this.listeners = Object.create(null);
    this.style = Object.create(null);
    this.className = "";
    this.classList = {
      add: (...names) => {
        const current = new Set(this.className.split(/\s+/).filter(Boolean));
        names.forEach((name) => current.add(name));
        this.className = Array.from(current).join(" ");
      },
      remove: (...names) => {
        const remove = new Set(names);
        this.className = this.className.split(/\s+/).filter((name) => name && !remove.has(name)).join(" ");
      },
      contains: (name) => this.className.split(/\s+/).includes(name)
    };
    this.clientHeight = 0;
    this.scrollTop = 0;
    this.textContent = "";
  }
  setAttribute(name, value) { this.attributes[name] = String(value); }
  getAttribute(name) { return Object.hasOwn(this.attributes, name) ? this.attributes[name] : null; }
  removeAttribute(name) { delete this.attributes[name]; }
  addEventListener(name, callback) { (this.listeners[name] ||= []).push(callback); }
  removeEventListener(name, callback) {
    this.listeners[name] = (this.listeners[name] || []).filter((entry) => entry !== callback);
  }
  dispatch(name) { (this.listeners[name] || []).slice().forEach((callback) => callback({ target: this })); }
  appendChild(child) {
    if (child.parentNode) child.parentNode.children = child.parentNode.children.filter((entry) => entry !== child);
    child.parentNode = this;
    this.children.push(child);
    return child;
  }
  replaceChildren(...children) {
    this.children.forEach((child) => { child.parentNode = null; });
    this.children = [];
    children.forEach((child) => this.appendChild(child));
  }
}

class FakeDocument {
  constructor() { this.readyState = "loading"; }
  createElement(name) { return new FakeElement(name); }
  createTextNode(text) {
    const node = new FakeElement("#text");
    node.nodeType = 3;
    node.textContent = String(text);
    return node;
  }
  addEventListener() {}
}

const document = new FakeDocument();
const window = {
  document,
  location: { origin: "https://qorvexa.test" },
  addEventListener() {},
  removeEventListener() {},
  requestAnimationFrame(callback) { callback(); return 1; },
  cancelAnimationFrame() {}
};
const runtimeSource = fs.readFileSync(require("node:path").join(__dirname, "qorvexa-web.js"), "utf8");
vm.runInNewContext(runtimeSource, { window, document });
const runtime = window.QorvexaWeb;

assert.deepEqual(
  JSON.parse(JSON.stringify(runtime.virtualWindow(10000, 50, 300, 5025, 2))),
  { start: 98, end: 108, totalCount: 10000 }
);

const root = document.createElement("div");
root.clientHeight = 120;
const sourceItems = Array.from({ length: 500 }, (_, index) => ({
  id: "post-" + index,
  title: "Post " + index
}));
const rendered = [];
const list = runtime.mountVirtualList(root, {
  items: sourceItems,
  rowHeight: 30,
  overscan: 2,
  key: "id",
  label: "Social feed",
  renderItem(item) {
    rendered.push(item.id);
    const text = document.createElement("span");
    text.textContent = item.title;
    return text;
  }
});

assert.deepEqual(JSON.parse(JSON.stringify(list.getRenderedRange())), {
  start: 0, end: 6, totalCount: 500
});
assert.equal(root.children.length, 1);
assert.equal(root.children[0].children.length, 6, "only visible rows and overscan should be mounted");
assert.equal(root.getAttribute("role"), "list");
assert.equal(root.getAttribute("aria-setsize"), "500");

root.scrollTop = 300;
root.dispatch("scroll");
assert.deepEqual(JSON.parse(JSON.stringify(list.getRenderedRange())), {
  start: 8, end: 16, totalCount: 500
});
assert.equal(root.children[0].children.length, 8);
const spacer = root.children[0];
const stableRow = spacer.children.find((row) => row.getAttribute("data-qvx-key") === "s:post-10");
assert.ok(stableRow, "scrolled window should include post-10");
const previousRenderCount = rendered.length;
list.setItems(list.getItems());
assert.equal(
  spacer.children.find((row) => row.getAttribute("data-qvx-key") === "s:post-10"),
  stableRow,
  "unchanged keyed items should retain their row element"
);
assert.equal(rendered.length, previousRenderCount, "unchanged keyed items should not be rendered again");

assert.equal(list.updateItem("post-10", { title: "Updated post" }), true);
const updatedRow = spacer.children.find((row) => row.getAttribute("data-qvx-key") === "s:post-10");
assert.notEqual(updatedRow, stableRow);
assert.equal(updatedRow.children[0].textContent, "Updated post");
assert.equal(list.removeItem("post-0"), true);
assert.equal(list.removeItem("missing"), false);
list.prependItem({ id: "new-first", title: "New first" });
list.appendItem({ id: "new-last", title: "New last" });
list.insertItem(1, { id: "inserted", title: "Inserted" });
assert.equal(list.getItems().length, 502);
assert.equal(list.getItems()[0].id, "new-first");
assert.equal(list.getItems()[1].id, "inserted");
list.scrollToIndex(501, "end");
assert.equal(list.getRenderedRange().end, 502);

assert.throws(
  () => list.setItems([{ id: "duplicate" }, { id: "duplicate" }]),
  /keys must be unique/
);
assert.throws(
  () => runtime.mountVirtualList(document.createElement("div"), {
    items: [], renderItem: () => "x", rowHeight: 0
  }),
  /row height/
);
assert.throws(
  () => list.setItems(new Array(1000001)),
  /maximum item count/
);
assert.throws(
  () => runtime.mountVirtualList(document.createElement("div"), {
    items: [], renderItem: () => "x", overscan: 101
  }),
  /overscan/
);

list.destroy();
assert.equal(root.children.length, 0);
assert.equal(root.getAttribute("data-qvx-virtual-list"), null);
console.log("Qorvexa browser virtual-list runtime tests passed");
