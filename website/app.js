const starter = \`component Counter {
    state count: integer = 0

    button("Increase") {
        on click { count = count + 1 }
    }

    text(count)
}\`;
const source = document.querySelector("#source");
const preview = document.querySelector("#preview");
const output = document.querySelector("#console");
const status = document.querySelector("#editor-status");
source.value = starter;
document.querySelector("#reset").addEventListener("click", () => { source.value = starter; runPreview(); });
function log(message, ok=true) {
  output.innerHTML = '<span class="console-label">OUTPUT</span><p></p>';
  output.querySelector("p").textContent = message;
  status.textContent = ok ? "PREVIEW READY" : "CHECK SOURCE";
}
function runPreview() {
  const code = source.value;
  const component = code.match(/component\s+([A-Za-z_]\w*)\s*\{([\s\S]*)\}\s*$/);
  const state = code.match(/state\s+([A-Za-z_]\w*)\s*:\s*integer\s*=\s*(-?\d+)/);
  const button = code.match(/button\s*\(\s*"([^"]+)"\s*\)\s*\{\s*on\s+click\s*\{\s*([A-Za-z_]\w*)\s*=\s*\2\s*\+\s*1\s*\}\s*\}/);
  const text = code.match(/text\s*\(\s*([A-Za-z_]\w*)\s*\)/);
  if (!component || !state || !button || !text || state[1] !== button[2] || state[1] !== text[1]) {
    preview.innerHTML = '<div class="empty-preview"><div class="preview-glyph">!</div><strong>Preview subset not recognised</strong><span>Try the Counter example grammar shown in the editor.</span></div>';
    log("This preview lab currently supports one component, integer state, a button that increments that state, and text(state). Full compiler diagnostics are not available here.", false);
    return;
  }
  const name = component[1], stateName = state[1], label = button[1];
  let count = Number(state[2]);
  preview.innerHTML = '<article class="counter-card"><span class="tag">QORVEXA COMPONENT</span><h3></h3><p>Interactive state preview</p><output></output><button type="button"></button></article>';
  preview.querySelector("h3").textContent = name;
  const value = preview.querySelector("output"), action = preview.querySelector("button");
  action.textContent = label;
  const paint = () => { value.textContent = count; };
  action.addEventListener("click", () => { count += 1; paint(); });
  paint();
  log("Preview rendered. " + stateName + " starts at " + state[2] + " and increments when the button is clicked.");
}
document.querySelector("#run").addEventListener("click", runPreview);
document.querySelector("#menu").addEventListener("click", () => document.querySelector(".topbar nav").classList.toggle("open"));
runPreview();