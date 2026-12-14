import test from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import {
  mkdirSync,
  mkdtempSync,
  realpathSync,
  rmSync,
  symlinkSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const SERVER = realpathSync(
  fileURLToPath(new URL("../server.mjs", import.meta.url)),
);

// npm installs bin entries as symlinks, so the server is always launched through
// node_modules/.bin/tonone-mcp. This covers that launch path end to end.
test("starts and answers initialize when launched through a bin symlink", async () => {
  const dir = mkdtempSync(join(tmpdir(), "tonone-mcp-bin-"));
  const bin = join(dir, "node_modules", ".bin", "tonone-mcp");
  mkdirSync(join(dir, "node_modules", ".bin"), { recursive: true });
  symlinkSync(SERVER, bin);

  const child = spawn(process.execPath, [bin], {
    stdio: ["pipe", "pipe", "pipe"],
  });
  try {
    const line = await new Promise((resolve, reject) => {
      let out = "";
      const timer = setTimeout(
        () =>
          reject(
            new Error(
              `no initialize response; stdout was ${JSON.stringify(out)}`,
            ),
          ),
        15000,
      );
      child.stdout.setEncoding("utf8");
      child.stdout.on("data", (chunk) => {
        out += chunk;
        const nl = out.indexOf("\n");
        if (nl < 0) return;
        clearTimeout(timer);
        resolve(out.slice(0, nl));
      });
      child.on("exit", (code) => {
        clearTimeout(timer);
        reject(new Error(`server exited with code ${code} and no response`));
      });
      child.stdin.write(
        `${JSON.stringify({
          jsonrpc: "2.0",
          id: 1,
          method: "initialize",
          params: {
            protocolVersion: "2025-06-18",
            capabilities: {},
            clientInfo: { name: "entrypoint-test", version: "0" },
          },
        })}\n`,
      );
    });

    const res = JSON.parse(line);
    assert.equal(res.id, 1);
    assert.equal(res.result.serverInfo.name, "tonone");
  } finally {
    child.kill();
    rmSync(dir, { recursive: true, force: true });
  }
});
