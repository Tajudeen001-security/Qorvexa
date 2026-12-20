const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");

const listeners = Object.create(null);
const document = {
  readyState: "loading",
  addEventListener(name, callback) { listeners[name] = callback; },
  querySelectorAll() { return []; }
};
const window = { document };
vm.runInNewContext(fs.readFileSync("website/runtime/qorvexa-navigation.js", "utf8"), {
  window, URL, URLSearchParams, fetch, console
});

const api = window.QorvexaNavigation;
assert.equal(api.version, "1.0.1");
const routes = api.prepareRoutes([
  { method: "GET", path: "/", page: "home" },
  { method: "GET", path: "/users/:userId", page: "profile" },
  { method: "GET", path: "/docs/v1.0", page: "docs" }
]);
const profile = api.resolve(routes, "https://example.test/users/abc%20123?tab=posts");
assert.equal(profile.page, "profile");
assert.equal(profile.params.userId, "abc 123");
assert.equal(profile.query.get("tab"), "posts");
assert.equal(api.resolve(routes, "https://example.test/docs/v1.0").page, "docs");
assert.equal(api.resolve(routes, "https://example.test/missing"), null);
assert.throws(() => api.prepareRoutes([
  { method: "GET", path: "/same", page: "one" },
  { method: "GET", path: "/same/", page: "two" }
]), /Duplicate route/);
assert.throws(() => api.prepareRoutes([{ method: "TRACE", path: "/", page: "bad" }]), /Unsupported route method/);
assert.throws(() => api.prepareRoutes([{ method: "GET", path: "/:id/:id", page: "bad" }]), /duplicate route parameter/);
assert.throws(() => api.prepareRoutes([{ method: "GET", path: "/files/*", page: "bad" }]), /Wildcard routes/);
console.log("Qorvexa navigation tests passed");
