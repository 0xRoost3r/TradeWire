import { build } from "esbuild";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { spawnSync } from "node:child_process";

const tempDir = mkdtempSync(join(tmpdir(), "tradewire-test-"));
const pkgJsonUrl = JSON.stringify(resolve("package.json"));
const testEntries = [
  resolve("src/__tests__/cockpit.test.tsx"),
  resolve("src/__tests__/acceptance.test.tsx"),
];

try {
  const outFiles = [];
  for (let i = 0; i < testEntries.length; i++) {
    const outFile = join(tempDir, `suite-${i}.mjs`);
    await build({
      entryPoints: [testEntries[i]],
      outfile: outFile,
      bundle: true,
      format: "esm",
      platform: "node",
      target: "node24",
      jsx: "automatic",
      external: ["node:*"],
      banner: {
        js: `import { createRequire as __twCreateRequire } from "node:module"; const require = __twCreateRequire(${pkgJsonUrl});`,
      },
    });
    outFiles.push(outFile);
  }

  const result = spawnSync(process.execPath, ["--test", ...outFiles], {
    stdio: "inherit",
  });
  process.exitCode = result.status ?? 1;
} finally {
  rmSync(tempDir, { recursive: true, force: true });
}
