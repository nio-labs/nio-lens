#!/usr/bin/env node
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, chmodSync, createWriteStream } from "node:fs";
import { homedir, platform, arch } from "node:os";
import { join } from "node:path";
import { get } from "node:https";

const REPO = "nio-labs/nio-lens";
const CACHE_DIR = join(homedir(), ".nioxs", "bin");

function download(url, dest) {
  return new Promise((resolve, reject) => {
    get(url, { headers: { "User-Agent": "nio-lens-launcher" } }, (res) => {
      if (res.statusCode >= 300 && res.statusCode < 400 && res.headers.location) {
        return download(res.headers.location, dest).then(resolve, reject);
      }
      if (res.statusCode !== 200) {
        return reject(new Error(`HTTP ${res.statusCode} downloading ${url}`));
      }
      const file = createWriteStream(dest);
      res.pipe(file);
      file.on("finish", () => file.close(resolve));
      file.on("error", reject);
    }).on("error", reject);
  });
}

async function fetchLatestAssets() {
  const res = await fetch(`https://api.github.com/repos/${REPO}/releases/latest`, {
    headers: { "User-Agent": "nio-lens-launcher" },
  });
  if (!res.ok) {
    throw new Error(`Failed to fetch releases (${res.status}). Visit https://github.com/${REPO}/releases`);
  }
  const data = await res.json();
  return data.assets || [];
}

async function main() {
  const os = platform();
  const cpu = arch();
  mkdirSync(CACHE_DIR, { recursive: true });

  const ext = os === "win32" ? ".exe" : os === "darwin" ? ".dmg" : ".AppImage";
  const cached = join(CACHE_DIR, `niolens-${os}-${cpu}${ext}`);

  if (!existsSync(cached)) {
    console.log(`Fetching NioLens (${os}/${cpu}) from GitHub Releases...`);
    const assets = await fetchLatestAssets();
    const match = assets.find((a) => a.name.endsWith(ext));
    if (!match) {
      console.error(`No ${ext} release asset found. Install via https://github.com/${REPO}/releases`);
      process.exit(1);
    }
    await download(match.browser_download_url, cached);
    if (os !== "win32") chmodSync(cached, 0o755);
  }

  if (os === "darwin") {
    console.log(`Downloaded ${cached}. Open it to drag NioLens.app into Applications.`);
    spawnSync("open", [cached], { stdio: "inherit" });
    return;
  }

  const res = spawnSync(cached, process.argv.slice(2), { stdio: "inherit" });
  process.exit(res.status ?? 0);
}

main().catch((err) => {
  console.error(err.message);
  process.exit(1);
});
