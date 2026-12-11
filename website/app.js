const starter = `print("Hello from Qorvexa")`;
const source = document.querySelector("#source");
const preview = document.querySelector("#preview");
const output = document.querySelector("#console");
const status = document.querySelector("#editor-status");
const runButton = document.querySelector("#run");
source.value = starter;

document.querySelector("#reset").addEventListener("click", () => {
  source.value = starter;
  showIdle();
});

function showIdle() {
  preview.innerHTML = '<div class="empty-preview"><div class="preview-glyph">Q</div><strong>Ready for execution</strong><span>Your program will run in an isolated Qorvexa worker.</span></div>';
  output.innerHTML = '<span class="console-label">OUTPUT</span><p>Waiting for your first run…</p>';
  status.textContent = "READY · ISOLATED RUNNER";
}

function showOutput(result) {
  const lines = Array.isArray(result.output) ? result.output : [];
  preview.innerHTML = '<div class="empty-preview"><div class="preview-glyph">QX</div><strong></strong><span></span></div>';
  preview.querySelector("strong").textContent = result.success ? "Program completed" : "Program stopped";
  preview.querySelector("span").textContent = "Compiler phase: " + (result.phase || "unknown");
  output.innerHTML = '<span class="console-label">PROGRAM OUTPUT</span><pre></pre>';
  output.querySelector("pre").textContent = lines.length ? lines.join("\\n") : (result.error || "No output.");
  status.textContent = result.success ? "EXECUTION COMPLETE" : "EXECUTION ERROR · " + (result.phase || "unknown").toUpperCase();
}

function showGatewayError(message) {
  preview.innerHTML = '<div class="empty-preview"><div class="preview-glyph">!</div><strong>Execution gateway unavailable</strong><span></span></div>';
  preview.querySelector("span").textContent = message;
  output.innerHTML = '<span class="console-label">GATEWAY</span><p></p>';
  output.querySelector("p").textContent = message;
  status.textContent = "RUNNER NOT READY";
}

async function runProgram() {
  const code = source.value;
  if (!code.trim()) {
    showGatewayError("Enter a Qorvexa program before running it.");
    return;
  }
  runButton.disabled = true;
  runButton.textContent = "Running…";
  status.textContent = "STARTING ISOLATED RUNNER";
  output.innerHTML = '<span class="console-label">GATEWAY</span><p>Creating a fresh isolated execution environment…</p>';
  try {
    const response = await fetch("/api/execute", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ source: code })
    });
    const result = await response.json();
    if (!response.ok && result && result.phase === "gateway") {
      showGatewayError(result.error || "The execution service is not ready.");
    } else {
      showOutput(result);
    }
  } catch {
    showGatewayError("Could not reach the Qorvexa execution gateway. Check your connection and try again.");
  } finally {
    runButton.disabled = false;
    runButton.innerHTML = 'Run Qorvexa <span>▶</span>';
  }
}

document.querySelector("#run").addEventListener("click", runProgram);
document.querySelector("#menu").addEventListener("click", () => document.querySelector(".topbar nav").classList.toggle("open"));
showIdle();
