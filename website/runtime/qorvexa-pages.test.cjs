const assert = require("node:assert/strict");
const fs = require("node:fs");
const routes = JSON.parse(fs.readFileSync("website/qorvexa/academy.routes.json", "utf8"));
const pages = {
  academy_lessons: JSON.parse(fs.readFileSync("website/qorvexa/academy_lessons.manifest.json", "utf8")),
  academy_playground: JSON.parse(fs.readFileSync("website/qorvexa/academy_playground.manifest.json", "utf8"))
};
const paths = new Map(routes.routes.map((route) => [route.path, route.page]));
assert.equal(paths.get("/learn"), "academy_lessons");
assert.equal(paths.get("/playground"), "academy_playground");
for (const [page, manifest] of Object.entries(pages)) {
  assert.equal(manifest.schemaVersion, 1);
  assert.equal(manifest.runtime, "qorvexa-web");
  assert.ok(manifest.component);
  assert.ok(manifest.root && Array.isArray(manifest.root.children));
  assert.ok(manifest.root.children.length >= 2);
}
for (const path of ["website/learn/index.html", "website/playground/index.html"]) {
  const html = fs.readFileSync(path, "utf8");
  assert.match(html, /data-qvx-page-host/);
  assert.match(html, /data-qvx-routes="\\/qorvexa\\/academy\\.routes\\.json"/);
  assert.match(html, /qorvexa-navigation\.js/);
  assert.match(html, /qorvexa-pages\.js/);
}
console.log("Qorvexa page composition manifests and shells passed");
