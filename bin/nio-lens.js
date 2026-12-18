#!/usr/bin/env node
import { spawnSync, execSync } from "node:child_process";
import { existsSync, mkdirSync, chmodSync, createWriteStream, renameSync, unlinkSync } from "node:fs";
import { homedir, platform, arch } from "node:os";
import { join, dirname } from "node:path";
import { get } from "node:https";

const REPO = "nio-labs/nio-lens";
const CACHE_DIR = join(homedir(), ".nioxs", "bin");
const FORCE_UPDATE = process.argv.includes("--update");
const PASS_ARGS = process.argv.slice(2).filter((a) => a !== "--update");

function download(url, dest) {
  const tmp = `${dest}.part`;
  return new Promise((resolve, reject) => {
    get(url, { headers: { "User-Agent": "nio-lens-launcher" } }, (res) => {
      if (res.statusCode >= 300 && res.statusCode < 400 && res.headers.location) {
        return download(res.headers.location, dest).then(resolve, reject);
      }
      if (res.statusCode !== 200) {
        return reject(new Error(`HTTP ${res.statusCode} downloading ${url}`));
      }
      const file = createWriteStream(tmp);
      res.pipe(file);
      file.on("finish", () =>
        file.close((err) => {
          if (err) {
            try { unlinkSync(tmp); } catch {}
            return reject(err);
          }
          try {
            renameSync(tmp, dest);
            resolve();
          } catch (renameErr) {
            reject(renameErr);
          }
        })
      );
      file.on("error", (err) => {
        try { unlinkSync(tmp); } catch {}
        reject(err);
      });
    }).on("error", (err) => {
      try { unlinkSync(tmp); } catch {}
      reject(err);
    });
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

function ensureNioBinary() {
  const isWin = platform() === "win32";
  const ext = isWin ? ".exe" : "";
  try {
    const cmd = isWin ? "where nio" : "which nio";
    const found = execSync(cmd, { stdio: ["pipe", "pipe", "ignore"] })
      .toString()
      .trim()
      .split(/\r?\n/)[0];
    if (found && existsSync(found)) return found;
  } catch {}

  const candidates = [
    join(homedir(), ".nio", "bin", `nio${ext}`),
    join(homedir(), ".local", "bin", `nio${ext}`),
    join(homedir(), ".cargo", "bin", `nio${ext}`),
  ];
  for (const c of candidates) {
    if (existsSync(c)) return c;
  }

  console.log("[nio-lens] Installing NioAI CLI (nio)...");
  try {
    if (isWin) {
      execSync(
        'powershell -NoProfile -Command "irm https://raw.githubusercontent.com/nio-labs/nio/main/install.ps1 | iex"',
        { stdio: ["pipe", "inherit", "inherit"], timeout: 120000 }
      );
    } else {
      execSync("curl -fsSL https://raw.githubusercontent.com/nio-labs/nio/main/install.sh | sh", {
        stdio: ["pipe", "inherit", "inherit"],
        timeout: 120000,
      });
    }
    for (const c of candidates) {
      if (existsSync(c)) return c;
    }
  } catch (err) {
    console.warn(`[nio-lens] Warning: Could not auto-install NioAI CLI: ${err.message}`);
  }
  return null;
}

async function main() {
  const os = platform();
  const cpu = arch();
  mkdirSync(CACHE_DIR, { recursive: true });
  const isMetaFlag =
    PASS_ARGS.includes("--help") ||
    PASS_ARGS.includes("-h") ||
    PASS_ARGS.includes("--version") ||
    PASS_ARGS.includes("-V");
  const nioPath = isMetaFlag ? null : ensureNioBinary();
  const env = { ...process.env };
  const sep = os === "win32" ? ";" : ":";
  const extraPaths = [CACHE_DIR];
  if (nioPath) extraPaths.unshift(dirname(nioPath));
  env.PATH = env.PATH ? `${extraPaths.join(sep)}${sep}${env.PATH}` : extraPaths.join(sep);

  if (os === "darwin") {
    const installedApp = "/Applications/NioLens.app";
    if (!FORCE_UPDATE && existsSync(installedApp)) {
      const res = spawnSync("open", ["-a", "NioLens", ...PASS_ARGS], { stdio: "inherit" });
      process.exit(res.status ?? 0);
    }
    const dmgPath = join(CACHE_DIR, `NioLens-${cpu}.dmg`);
    if (FORCE_UPDATE || !existsSync(dmgPath)) {
      console.log(`Fetching NioLens (${os}/${cpu}) from GitHub Releases...`);
      const assets = await fetchLatestAssets();
      const match = assets.find((a) => a.name.endsWith(".dmg"));
      if (!match) {
        console.error(`No .dmg asset found. Visit https://github.com/${REPO}/releases`);
        process.exit(1);
      }
      await download(match.browser_download_url, dmgPath);
    }
    console.log(`Opening ${dmgPath} — drag NioLens.app into Applications.`);
    spawnSync("open", [dmgPath], { stdio: "inherit" });
    return;
  }

  if (os === "win32") {
    const installedExe = join(process.env.LOCALAPPDATA || "", "NioLens", "nio-lens.exe");
    if (!FORCE_UPDATE && existsSync(installedExe)) {
      const res = spawnSync(installedExe, PASS_ARGS, { stdio: "inherit", env });
      process.exit(res.status ?? 0);
    }
    const setupPath = join(CACHE_DIR, `NioLens-${cpu}-setup.exe`);
    if (FORCE_UPDATE || !existsSync(setupPath)) {
      console.log(`Fetching NioLens installer (${os}/${cpu}) from GitHub Releases...`);
      const assets = await fetchLatestAssets();
      const match = assets.find((a) => a.name.endsWith("-setup.exe") || a.name.endsWith(".exe"));
      if (!match) {
        console.error(`No Windows installer found. Visit https://github.com/${REPO}/releases`);
        process.exit(1);
      }
      await download(match.browser_download_url, setupPath);
    }
    const res = spawnSync(setupPath, PASS_ARGS, { stdio: "inherit", env });
    process.exit(res.status ?? 0);
  }

  const cached = join(CACHE_DIR, `niolens-${os}-${cpu}.AppImage`);
  if (FORCE_UPDATE || !existsSync(cached)) {
    console.log(`Fetching NioLens (${os}/${cpu}) from GitHub Releases...`);
    const assets = await fetchLatestAssets();
    const match = assets.find((a) => a.name.endsWith(".AppImage"));
    if (!match) {
      console.error(`No .AppImage release asset found. Visit https://github.com/${REPO}/releases`);
      process.exit(1);
    }
    await download(match.browser_download_url, cached);
    chmodSync(cached, 0o755);
  }

  if (!env.APPIMAGE_EXTRACT_AND_RUN) {
    env.APPIMAGE_EXTRACT_AND_RUN = "1";
  }
  const res = spawnSync(cached, PASS_ARGS, { stdio: "inherit", env });
  if (res.error) {
    console.error(`Failed to launch ${cached}: ${res.error.message}`);
    process.exit(1);
  }
  process.exit(res.status ?? 0);
}

main().catch((err) => {
  console.error(err.message);
  process.exit(1);
});
