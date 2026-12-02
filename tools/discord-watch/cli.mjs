#!/usr/bin/env node
// discord-watch: follow changes in Discord's official client that matter to
// Neucord. See README.md.

import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { parseArgs } from "node:util";
import { currentBuild, fetchBuild } from "./fetch.mjs";
import { snapshot } from "./snapshot.mjs";
import { compare, report, unmatched } from "./diff.mjs";
import { neucordUses } from "./uses.mjs";
import { unpack } from "./unpack.mjs";

const USAGE = `usage:
  cli.mjs fetch <dir> [--channel stable|ptb|canary]   download a build
  cli.mjs snapshot <dir> [--out <file>]                distil it to JSON
  cli.mjs compare <old.json> <new.json> [--repo <neucord>] [--report <file>]
                                                       print {"affects", "other"} counts
  cli.mjs unpack <dir> <out>                           one formatted file per module
  cli.mjs update <decomp> [--channel …] [--force]      fetch, unpack and commit into a git repo
  cli.mjs raise-build [<decomp>|<build>] [--repo …]    after a week's changes are handled: raise the build
                                                       Neucord names to Discord
                                                       (the decomp's build when no number is given)`;

const log = (message) => console.error(message);
const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: {
    channel: { type: "string", default: "stable" },
    out: { type: "string" },
    repo: { type: "string", default: resolve(import.meta.dirname, "../..") },
    report: { type: "string" },
    force: { type: "boolean", default: false },
  },
});
const [command, ...args] = positionals;
const json = (value) => JSON.stringify(value, null, 2) + "\n";

switch (command) {
  case "fetch":
    console.log(json(await fetchBuild(args[0], { channel: values.channel, log })));
    break;
  case "snapshot": {
    const text = json(await snapshot(args[0]));
    if (values.out) await writeFile(values.out, text);
    else process.stdout.write(text);
    break;
  }
  case "compare": {
    const [old, cur] = await Promise.all(args.slice(0, 2).map(async (f) => JSON.parse(await readFile(f, "utf8"))));
    const uses = await neucordUses(values.repo);
    if (uses.unread.length > 0) {
      log("Endpoints discord-watch cannot read, so they would go unwatched:");
      for (const line of uses.unread) log(`  ${line}`);
      process.exit(1);
    }
    for (const { method, path } of unmatched(cur, uses)) log(`no client endpoint matches ${method} ${path}`);
    for (const [name, bodies] of Object.entries(cur.methods ?? {})) {
      if (bodies.length === 0) log(`no method ${name} in the client`);
    }
    for (const [name, sources] of Object.entries(cur.modules ?? {})) {
      if (sources.length === 0) log(`no module ${name} in the client`);
    }
    for (const [name, values] of Object.entries(cur.constants ?? {})) {
      if (values.length === 0) log(`no constant ${name} in the client`);
    }
    for (const [name, found] of Object.entries({ ...cur.functions, ...cur.definitions })) {
      if (found.length === 0) log(`nothing in the client for ${name}`);
    }
    for (const [name, definitions] of Object.entries(cur.protos ?? {})) {
      if (definitions.length === 0) log(`no protobuf message ${name} in the client`);
    }
    for (const name of uses.experiments) {
      if (!cur.experiments?.[name]) log(`no experiment ${name} in the client`);
    }
    const result = compare(old, cur, uses);
    if (values.report) await writeFile(values.report, report(old, cur, result));
    console.log(JSON.stringify({ affects: result.affects.length, other: result.other.length }));
    break;
  }
  case "unpack":
    log(`${await unpack(args[0], args[1], { log })} modules written`);
    break;
  case "update": {
    const decomp = resolve(args[0]);
    const build = await currentBuild(values.channel);
    const stamp = join(decomp, "BUILD");
    const last = existsSync(stamp) ? (await readFile(stamp, "utf8")).trim() : "";
    if (last === `${values.channel} ${build}` && !values.force) {
      log(`already at ${last}`);
      break;
    }
    const dir = await mkdtemp(join(tmpdir(), "discord-watch-"));
    try {
      await fetchBuild(dir, { channel: values.channel, log });
      await unpack(dir, decomp, { log });
      await writeFile(join(decomp, "snapshot.json"), json(await snapshot(dir)));
      await writeFile(stamp, `${values.channel} ${build}\n`);
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
    const git = (...a) =>
      execFileSync("git", ["-C", decomp, ...a], { stdio: ["ignore", "pipe", "inherit"] }).toString();
    if (!existsSync(join(decomp, ".git"))) git("init", "-q");
    git("add", "-A");
    if (git("status", "--porcelain").trim()) git("commit", "-q", "-m", `${values.channel} build ${build}`);
    log(`${decomp} is at ${values.channel} build ${build}`);
    break;
  }
  case "raise-build": {
    const arg = args[0] ?? "";
    const build = /^\d+$/.test(arg)
      ? Number(arg)
      : Number((await readFile(join(resolve(arg || "."), "BUILD"), "utf8")).match(/\d+/)?.[0]);
    if (!build) throw new Error("no build: pass a number, or a decomp with a BUILD file");
    const named = (await neucordUses(values.repo)).buildNumber;
    if (build < named) throw new Error(`build ${build} is older than the ${named} Neucord names`);
    const edit = async (file, from, to) => {
      const path = join(values.repo, file);
      const text = await readFile(path, "utf8");
      if (!from.test(text)) throw new Error(`${file}: nothing to raise`);
      await writeFile(path, text.replace(from, to));
    };
    await edit("crates/discord/src/identity.rs", /(CLIENT_BUILD_NUMBER: u32 = )\d+;/, `$1${build};`);
    log(`Neucord names build ${build} (was ${named})`);
    break;
  }
  default:
    console.error(USAGE);
    process.exit(command ? 1 : 0);
}
