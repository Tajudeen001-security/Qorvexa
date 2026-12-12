import { Sandbox } from "@vercel/sandbox";

const MAX_SOURCE_BYTES = 256 * 1024;
const EXECUTION_TIMEOUT_MS = 45_000;
const PINNED_REVISION = "df77e1c473a6e6f81c0e5d7fc9790512a8379af2";

function reply(res, status, payload) {
  res.statusCode = status;
  res.setHeader("Content-Type", "application/json; charset=utf-8");
  res.setHeader("Cache-Control", "no-store, max-age=0");
  res.setHeader("X-Content-Type-Options", "nosniff");
  res.end(JSON.stringify(payload));
}

export default async function handler(req, res) {
  if (req.method !== "POST") {
    res.setHeader("Allow", "POST");
    return reply(res, 405, { success: false, phase: "http", error: "Use POST for playground execution." });
  }

  if (process.env.QORVEXA_PLAYGROUND_ENABLED !== "true") {
    return reply(res, 503, {
      success: false,
      phase: "gateway",
      error: "The isolated Qorvexa execution gateway is not enabled yet."
    });
  }

  const body = req.body;
  if (!body || typeof body !== "object" || Array.isArray(body) || typeof body.source !== "string") {
    return reply(res, 400, { success: false, phase: "input", error: "Send JSON with a string source field." });
  }

  const sourceBytes = Buffer.byteLength(body.source, "utf8");
  if (sourceBytes === 0) {
    return reply(res, 400, { success: false, phase: "input", error: "Source cannot be empty." });
  }
  if (sourceBytes > MAX_SOURCE_BYTES) {
    return reply(res, 413, { success: false, phase: "input", error: "Source exceeds the 256 KiB limit." });
  }

  // A public endpoint must not become available until a shared, production rate
  // limiter and platform firewall rules have also been configured.
  if (process.env.QORVEXA_PLAYGROUND_RATE_LIMIT_READY !== "true") {
    return reply(res, 503, {
      success: false,
      phase: "gateway",
      error: "Execution is paused until shared rate limiting and firewall protection are configured."
    });
  }

  const sandboxImage = process.env.QORVEXA_SANDBOX_IMAGE;
  if (!sandboxImage) {
    return reply(res, 503, {
      success: false,
      phase: "gateway",
      error: "The pinned Qorvexa Rust runner image has not been configured."
    });
  }

  if (!process.env.GITHUB_TOKEN) {
    return reply(res, 503, {
      success: false,
      phase: "gateway",
      error: "A read-only GitHub token is required to clone the private Qorvexa source into the isolated runner."
    });
  }

  let sandbox;
  try {
    const gitSource = {
      type: "git",
      url: "https://github.com/Tajudeen001-security/Qorvexa",
      depth: 1,
      revision: PINNED_REVISION
    };
    if (process.env.GITHUB_TOKEN) {
      gitSource.username = "x-access-token";
      gitSource.password = process.env.GITHUB_TOKEN;
    }

    sandbox = await Sandbox.create({
      image: sandboxImage,
      source: gitSource,
      resources: { vcpus: 1 },
      timeout: EXECUTION_TIMEOUT_MS,
      persistent: false,
      networkPolicy: "deny-all"
    });

    await sandbox.writeFiles([
      { path: "playground-request.qvx", content: Buffer.from(body.source, "utf8") }
    ]);

    const version = await sandbox.runCommand({
      cmd: "bash",
      args: ["-lc", "command -v cargo >/dev/null 2>&1 && cargo --version && rustc --version"],
    });
    if (version.exitCode !== 0) {
      return reply(res, 503, {
        success: false,
        phase: "gateway",
        error: "The isolated runner image does not contain the pinned Rust toolchain yet."
      });
    }

    const execution = await sandbox.runCommand({
      cmd: "bash",
      args: [
        "-lc",
        "cargo run --offline --quiet --manifest-path Cargo.toml -- playground-stdin < playground-request.qvx"
      ]
    });

    const stdout = (await execution.stdout()).trim();
    if (!stdout || stdout.length > 128 * 1024) {
      return reply(res, 502, {
        success: false,
        phase: "gateway",
        error: "The isolated runner returned an invalid or oversized response."
      });
    }

    let result;
    try {
      result = JSON.parse(stdout);
    } catch {
      return reply(res, 502, {
        success: false,
        phase: "gateway",
        error: "The isolated runner did not return valid JSON."
      });
    }

    if (typeof result.success !== "boolean" || typeof result.phase !== "string" || !Array.isArray(result.output)) {
      return reply(res, 502, {
        success: false,
        phase: "gateway",
        error: "The isolated runner response did not match the Qorvexa result contract."
      });
    }

    return reply(res, result.success ? 200 : 422, result);
  } catch (error) {
    const message = String(error?.message || error);
    const timedOut = /timeout|timed out/i.test(message);
    return reply(res, timedOut ? 504 : 503, {
      success: false,
      phase: "gateway",
      error: timedOut
        ? "Execution exceeded the isolated runner time limit."
        : "The isolated runner could not be started. Check the sandbox project entitlement and source access."
    });
  } finally {
    if (sandbox) {
      try { await sandbox.stop(); } catch { /* Best-effort cleanup after every run. */ }
    }
  }
}

export const config = { maxDuration: 60, bodyParser: { sizeLimit: "300kb" } };
