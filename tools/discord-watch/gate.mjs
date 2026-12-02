// Gates: the strings that find a rule's function in the client, and whether
// a snapshot's gates still find what they should. A gate is the smallest
// function holding all of its strings, matched as whole tokens (`holds`).

import { readdir, readFile } from "node:fs/promises";
import { join } from "node:path";
import * as acorn from "acorn";
import { holds, isFunction } from "./js.mjs";

// What a gate may find and still be read week to week: a rule can have
// twins elsewhere in the client, but a gate finding more, or this much code,
// reports noise every week.
export const MAX_FOUND = 5;
export const MAX_SIZE = 40000;

const isFunctionNode = (node) => isFunction(node) || node?.type === "FunctionDeclaration";
// Words that hold in nearly every function.
const COMMON = new Set([
  "use strict",
  ..."function return arguments Object length default prototype undefined toString Promise".split(" "),
  ..."useState useEffect useCallback useMemo useRef".split(" "),
]);
// Translation keys and experiment names come and go with wording and
// rollouts: the last strings to pick.
const fragile = (t) =>
  /^\d{4}[-_]\d{2}/.test(t) || (/^[A-Za-z0-9+/]{6}$/.test(t) && /[\d+/]/.test(t) && /[a-z]/.test(t) && /[A-Z]/.test(t));

/** The names and string literals in code, by acorn's tokenizer: a pattern
 * would take the code between two strings for one. Only literals written as
 * they read, so `holds` finds them in minified code too. */
function tokensIn(code) {
  const out = new Set();
  try {
    for (const t of acorn.tokenizer(code, { ecmaVersion: "latest" })) {
      const label = t.type.label;
      if (label !== "name" && label !== "string") continue;
      const v = t.value;
      if (typeof v !== "string" || v.length < 4 || v.length > 80 || COMMON.has(v) || /^\s|\s$/.test(v)) continue;
      if (label === "string" && code.slice(t.start + 1, t.end - 1) !== v) continue;
      out.add(v);
    }
  } catch {
    // A tokenizer stops at what it can't read; what came before still counts.
  }
  return out;
}

/** A decomp module's functions, and its definitions by name. */
function functionsOf(source) {
  let ast;
  try {
    ast = acorn.parse(source, { ecmaVersion: "latest" });
  } catch {
    return null;
  }
  const list = [];
  const named = [];
  const stack = [ast];
  while (stack.length > 0) {
    const n = stack.pop();
    if (isFunctionNode(n)) list.push(n);
    if (n.type === "FunctionDeclaration" && n.id) named.push([n.id.name, n]);
    if (n.type === "VariableDeclarator" && n.id.type === "Identifier" && n.init) named.push([n.id.name, n.init]);
    if (["Property", "MethodDefinition", "PropertyDefinition"].includes(n.type) && !n.computed && n.value)
      named.push([n.key.name ?? String(n.key.value), n.value]);
    for (const key in n) {
      const v = n[key];
      if (Array.isArray(v)) for (const c of v) if (c && typeof c.type === "string") stack.push(c);
      if (v && typeof v.type === "string") stack.push(v);
    }
  }
  return { list, named, source };
}

const smallest = (nodes) => nodes.reduce((a, b) => (b.end - b.start < a.end - a.start ? b : a));
const minimal = (nodes) => nodes.filter((f) => !nodes.some((g) => g !== f && g.start >= f.start && g.end <= f.end));
const lineOf = (source, at) => source.slice(0, at).split("\n").length;

/** The function a gate is for, in a decomp module: the one at `line`, the one
 * named `name`, the smallest holding every `text` in the module, or else
 * the module itself. */
function target(module, { line, name, text }) {
  const { list, named, source } = module;
  if (line) {
    const at =
      source
        .split("\n")
        .slice(0, line - 1)
        .join("\n").length + 1;
    const holding = list.filter((f) => f.start <= at && f.end >= at);
    if (holding.length === 0) throw new Error(`no function at line ${line}`);
    return smallest(holding);
  }
  if (name) {
    const values = named.filter(([n]) => n === name).map(([, v]) => v);
    // An export map's `name: () => x`, or `name: x`, is x.
    const resolved = values.flatMap((v) => {
      const id = v.type === "ArrowFunctionExpression" && v.body.type === "Identifier" ? v.body : v;
      return id.type === "Identifier" ? named.filter(([n]) => n === id.name).map(([, w]) => w) : [v];
    });
    const found = [...new Set(resolved.filter(isFunctionNode))];
    if (found.length !== 1) throw new Error(`${found.length} functions named ${name}: give --line`);
    return found[0];
  }
  if (text) {
    const holding = minimal(list.filter((f) => source.slice(f.start, f.end).includes(text)));
    if (holding.length === 0) throw new Error(`no function holds ${JSON.stringify(text)}`);
    const lo = Math.min(...holding.map((f) => f.start));
    const hi = Math.max(...holding.map((f) => f.end));
    return smallest(list.filter((f) => f.start <= lo && f.end >= hi));
  }
  return list.reduce((a, b) => (b.end - b.start > a.end - a.start ? b : a));
}

/** The strings that find the function a gate is for: the rarest names and
 * literals in it, added until the smallest functions holding them all are
 * that one, or twins of it. Throws with what they found when none do. */
export async function pickGate(decomp, moduleId, seed = {}, log = () => {}) {
  const dir = join(decomp, "modules");
  const modules = new Map();
  const moduleOf = async (id) => {
    if (!modules.has(id)) modules.set(id, functionsOf(await readFile(join(dir, `${id}.js`), "utf8")));
    return modules.get(id);
  };
  const home = await moduleOf(moduleId);
  if (!home) throw new Error(`module ${moduleId} doesn't parse`);
  const fn = target(home, seed);
  if (fn.end - fn.start > MAX_SIZE)
    throw Object.assign(new Error(`the function is ${fn.end - fn.start} characters: give --line for a smaller one`), {
      found: [],
    });
  const tokens = [...tokensIn(home.source.slice(fn.start, fn.end))];
  // Which modules hold each, by the same tokens.
  log(`reading the build for ${tokens.length} strings…`);
  const where = new Map(tokens.map((t) => [t, []]));
  for (const file of (await readdir(dir)).sort()) {
    const id = file.replace(/\.js$/, "");
    for (const t of tokensIn(await readFile(join(dir, file), "utf8"))) where.get(t)?.push(id);
  }
  const pool = tokens
    .filter((t) => where.get(t).length > 0)
    .sort((a, b) => fragile(a) - fragile(b) || where.get(a).length - where.get(b).length)
    .slice(0, 100);
  const find = async (chosen) => {
    let ids = where.get(chosen[0]);
    for (const t of chosen.slice(1)) {
      const has = new Set(where.get(t));
      ids = ids.filter((id) => has.has(id));
    }
    const found = [];
    for (const id of ids) {
      const m = await moduleOf(id);
      if (!m) continue;
      const holding = m.list.filter((f) => chosen.every((t) => holds(m.source.slice(f.start, f.end), t)));
      for (const f of minimal(holding)) found.push({ id, node: f, source: m.source });
    }
    return found;
  };
  const isTarget = (f) => f.id === moduleId && f.node === fn;
  const masked = (f) =>
    f.source
      .slice(f.node.start, f.node.end)
      .replace(/(?<![\w$])[A-Za-z_$][\w$]{0,2}\(\d+\)/g, "#")
      .replace(/(?<![\w$])[A-Za-z_$][\w$]{0,2}(?![\w$])/g, "§")
      .replace(/\s+/g, " ");
  const size = (found) => found.reduce((sum, f) => sum + f.node.end - f.node.start, 0);
  const good = (found) =>
    found.some(isTarget) &&
    (found.length === 1 ||
      new Set(found.map(masked)).size === 1 ||
      (found.length <= MAX_FOUND && size(found) <= MAX_SIZE));
  const chosen = [];
  let found = [];
  for (let step = 0; step < 8 && !(found.length === 1 && isTarget(found[0])); step++) {
    let best = null;
    for (const t of pool) {
      if (chosen.includes(t)) continue;
      const f = await find([...chosen, t]);
      const score = f.length + (f.some(isTarget) ? 0 : 0.5);
      if (!best || score < best.score) best = { t, f, score };
      if (f.length === 1 && isTarget(f[0])) break;
    }
    if (!best) break;
    chosen.push(best.t);
    found = best.f;
    if (found.some(isTarget) && new Set(found.map(masked)).size === 1) break;
  }
  const summary = found.map((f) => ({
    module: f.id,
    line: lineOf(f.source, f.node.start),
    size: f.node.end - f.node.start,
  }));
  if (chosen.length === 0 || !good(found)) {
    const error = new Error(
      chosen.length === 0
        ? "nothing in the function sets it apart"
        : `${chosen.map((t) => JSON.stringify(t)).join(" + ")} find ${found.length} functions${found.some(isTarget) ? "" : ", not this one"}`,
    );
    error.found = summary;
    throw error;
  }
  return { strings: chosen, found: summary, function: { module: moduleId, line: lineOf(home.source, fn.start) } };
}

/** What is wrong with a snapshot's gates and definitions: finding nothing,
 * more than MAX_FOUND functions or more than MAX_SIZE of code. */
export function gateProblems(snapshot) {
  const problems = [];
  for (const kind of ["functions", "definitions"]) {
    for (const [name, found] of Object.entries(snapshot[kind] ?? {})) {
      const size = found.reduce((sum, text) => sum + text.length, 0);
      if (found.length === 0) problems.push(`${name}: its strings find nothing in the client`);
      else if (found.length > MAX_FOUND) problems.push(`${name}: its strings find ${found.length} functions`);
      else if (size > MAX_SIZE) problems.push(`${name}: its strings find ${size} characters of code`);
    }
  }
  return problems;
}
