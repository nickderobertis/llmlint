// Runs the uv `.tool-versions` pins, in the uv workspace the root pyproject.toml declares:
//
//   bun tools/python/uv.mjs ensure      install that uv, and the locked environment (.venv)
//   bun tools/python/uv.mjs run <...>   `uv run` in that environment, as it is, from any folder
//   bun tools/python/uv.mjs uv <...>    uv itself, for the lock and the builds
//
// A uv on PATH is used only at the pinned version; `ensure` otherwise installs the pin from PyPI
// under .dev/ with the machine's own Python. Only the members that hold Python are ever synced:
// the root project is llmlint's wheel, which would compile the crate. Exits as uv does; 1 where
// there is no such uv, and 2 for a usage error.
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, rmSync } from "node:fs";
import { join, resolve } from "node:path";

const ROOT = resolve(import.meta.dir, "../..");
const WINDOWS = process.platform === "win32";
const MEMBERS = ["llmlint-sdk", "llmlint-test-sdk", "sdk-tools"];

function stop(message, code = 1) {
  console.error(`uv.mjs: ${message}`);
  process.exit(code);
}

const pin = readFileSync(join(ROOT, ".tool-versions"), "utf8").match(/^uv (\d+\.\d+\.\d+)$/m)?.[1];
if (!pin) stop(".tool-versions pins no `uv X.Y.Z`; restore that line from git");

const venv = join(ROOT, ".dev", `uv-${pin}`);
const inVenv = (name) => join(venv, WINDOWS ? "Scripts" : "bin", WINDOWS ? `${name}.exe` : name);
const isPinned = (uv) => spawnSync(uv, ["--version"], { encoding: "utf8" }).stdout?.split(" ")[1]?.trim() === pin;
const installed = () => ["uv", inVenv("uv")].find(isPinned);

function must(command, args, next) {
  // The oldest Python the SDKs support, so nothing newer than it slips into them.
  const env = { UV_PYTHON: "3.12", ...process.env };
  const { status, error } = spawnSync(command, args, { cwd: process.cwd(), env, stdio: "inherit" });
  if (error) stop(`could not run ${command}: ${error.message}; ${next}`);
  return status ?? 1;
}

function install() {
  const python = ["python3", "python"].find((name) => spawnSync(name, ["--version"]).status === 0);
  if (!python) stop(`no python3 to install uv ${pin} with; install Python 3, then run just bootstrap`);
  if (existsSync(venv)) rmSync(venv, { recursive: true });
  const pip = ["-m", "pip", "install", "--quiet", "--disable-pip-version-check", `uv==${pin}`];
  const next = "check this machine's Python has venv and can reach pypi.org, then run just bootstrap";
  if (must(python, ["-m", "venv", venv], next) || must(inVenv("python"), pip, next) || !installed()) {
    stop(`could not install uv ${pin} into ${venv}; ${next}`);
  }
}

const [mode, ...args] = process.argv.slice(2);
if (mode === "ensure" && args.length === 0) {
  if (!installed()) install();
  const packages = MEMBERS.flatMap((name) => ["--package", name]);
  process.exit(must(installed(), ["sync", "--quiet", "--frozen", "--project", ROOT, ...packages], "run it again"));
}
if ((mode !== "run" && mode !== "uv") || args.length === 0) {
  stop("usage: uv.mjs ensure | run <command> [args...] | uv <args...>", 2);
}
const uv = installed();
if (!uv) stop(`uv ${pin} (pinned in .tool-versions) is not installed; run just bootstrap`);
process.exit(must(uv, mode === "run" ? ["run", "--no-sync", "--project", ROOT, ...args] : args, "run just bootstrap"));
