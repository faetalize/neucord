// Distil a build into what a third-party client depends on: REST endpoint
// paths, the fields each REST call sends, the headers added to every
// request, the gateway events the client handles and the payload fields it
// reads, the enums, methods, stores, modules, constants and protobuf messages
// named in watch.json, and every experiment the client defines.
// Minified names are dropped, so snapshots of two builds differ only where
// Discord changed something.

import { readdir, readFile } from "node:fs/promises";
import { join } from "node:path";
import { parse, walk, isFunction, keyName, modulesOf } from "./js.mjs";
import { emojiData, emojiTable, tableHash } from "./emoji-table.mjs";

const WATCH = JSON.parse(await readFile(new URL("./watch.json", import.meta.url), "utf8"));
const METHODS = { get: "GET", post: "POST", put: "PUT", patch: "PATCH", del: "DELETE", delete: "DELETE" };
const CONSTANT = /^[A-Z][A-Z0-9_]*$/;
const HEADER = /^[A-Za-z][A-Za-z0-9-]*$/;

/** An endpoint value as a path template: parameters become `{0}`, `{1}`;
 * anything else computed becomes `{?}`. Null if it is not a path. */
function pathOf(value) {
  const params = isFunction(value)
    ? value.params.map((p) => (p.type === "AssignmentPattern" ? p.left.name : p.name))
    : [];
  const render = (node) => {
    switch (node?.type) {
      case "Literal":
        return typeof node.value === "string" ? node.value : String(node.value);
      case "TemplateLiteral":
        return node.quasis
          .map((q, i) => q.value.cooked + (i < node.expressions.length ? render(node.expressions[i]) : ""))
          .join("");
      case "BinaryExpression":
        return node.operator === "+" ? render(node.left) + render(node.right) : "{?}";
      case "Identifier":
        return params.includes(node.name) ? `{${params.indexOf(node.name)}}` : "{?}";
      default:
        return "{?}";
    }
  };
  let expression = value;
  if (isFunction(value)) {
    expression = value.body;
    if (expression.type === "BlockStatement") {
      expression = null;
      walk(value.body, (n) => {
        if (n !== value.body && isFunction(n)) return false;
        if (n.type === "ReturnStatement" && n.argument) expression = n.argument;
      });
    }
  }
  if (!expression) return null;
  const path = render(expression);
  return path.startsWith("/") ? path : null;
}

/** The keys of an object literal; spreads show as `...`. */
function keysOf(node) {
  if (node?.type !== "ObjectExpression") return node ? ["<value>"] : [];
  return node.properties.map((p) => (p.type === "SpreadElement" ? "..." : (keyName(p) ?? "[computed]"))).sort();
}

/** The payload fields a gateway handler reads from its first parameter. */
function fieldsRead(handler) {
  const param = handler.params[0];
  const fields = new Set();
  if (!param) return [];
  if (param.type === "ObjectPattern") {
    for (const p of param.properties) if (p.type === "Property") fields.add(keyName(p));
    return [...fields].sort();
  }
  if (param.type !== "Identifier") return [];
  walk(handler.body, (n) => {
    if (
      n.type === "MemberExpression" &&
      !n.computed &&
      n.object.type === "Identifier" &&
      n.object.name === param.name
    ) {
      fields.add(n.property.name);
    }
    if (
      n.type === "VariableDeclarator" &&
      n.id.type === "ObjectPattern" &&
      n.init?.type === "Identifier" &&
      n.init.name === param.name
    ) {
      for (const p of n.id.properties) if (p.type === "Property") fields.add(keyName(p));
    }
  });
  return [...fields].sort();
}

/** TypeScript enums as compiled: `(e={})[e.A=0]="A",e[e.B=1]="B"` for
 * numbers and `(e={}).A="a",e.B="b"` for strings. */
function enumsIn(sequence) {
  const groups = new Map();
  for (const expression of sequence.expressions) {
    if (expression.type !== "AssignmentExpression" || expression.left.type !== "MemberExpression") continue;
    const target = expression.left;
    const owner = (node) =>
      node.type === "Identifier"
        ? node.name
        : node.type === "AssignmentExpression" && node.left.type === "Identifier"
          ? node.left.name
          : null;
    let name, value, object;
    if (
      target.computed &&
      target.property.type === "AssignmentExpression" &&
      target.property.left.type === "MemberExpression"
    ) {
      // e[e.NAME = 1] = "NAME"
      name = target.property.left.property.name;
      value = target.property.right.value;
      object = owner(target.object);
      if (expression.right.value !== name) continue;
    } else if (!target.computed && expression.right.type === "Literal") {
      // e.NAME = "value"
      name = target.property.name;
      value = expression.right.value;
      object = owner(target.object);
    }
    if (!object || !CONSTANT.test(name ?? "") || value === undefined) continue;
    if (!groups.has(object)) groups.set(object, {});
    groups.get(object)[name] = value;
  }
  // Single members too: only anchors pick from these, and Discord has
  // one-member enums (`UPDATE_PASSWORD`).
  return [...groups.values()];
}

/** Flag tables written as objects: `Object.freeze({ PINNED: 2 })`, or
 * `{ VIEW_CHANNEL: x.vI(10) }` for permissions, whose bits outgrow a number,
 * kept as the bit's position. Null for any other object. */
function objectEnum(node) {
  const found = {};
  for (const p of node.properties) {
    const name = p.type === "Property" && !p.computed ? keyName(p) : null;
    if (!name || !CONSTANT.test(name)) return null;
    const value = p.value.type === "CallExpression" && p.value.arguments.length === 1 ? p.value.arguments[0] : p.value;
    if (value.type !== "Literal" || typeof value.value !== "number") return null;
    found[name] = value.value;
  }
  return Object.keys(found).length > 0 ? found : null;
}

/** The identifiers a pattern declares: `a`, `{ b: [c] }`, `...d`, `e = 1`. */
function declaredBy(pattern) {
  switch (pattern?.type) {
    case "Identifier":
      return [pattern];
    case "ObjectPattern":
      return pattern.properties.flatMap((p) => declaredBy(p.type === "RestElement" ? p.argument : p.value));
    case "ArrayPattern":
      return pattern.elements.flatMap(declaredBy);
    case "RestElement":
      return declaredBy(pattern.argument);
    case "AssignmentPattern":
      return declaredBy(pattern.left);
    default:
      return [];
  }
}

const BLOCKS = new Set(["BlockStatement", "ForStatement", "ForInStatement", "ForOfStatement", "SwitchStatement"]);

/** Where each identifier in `root` is declared, if within `root`: a map
 * from identifier to the identifier declaring it. Minifiers reuse a name in
 * scopes that don't see each other, so the name alone can't say whether `i`
 * is an import or a local. `var` and parameters belong to their function;
 * `let`, `const`, classes and functions to their block. */
function declarations(root) {
  const scopes = new Map();
  const declare = (scope, ids) => {
    if (!scopes.has(scope)) scopes.set(scope, new Map());
    for (const id of ids) if (!scopes.get(scope).has(id.name)) scopes.get(scope).set(id.name, id);
  };
  const children = (node) =>
    Object.values(node)
      .flat()
      .filter((c) => c && typeof c.type === "string");
  // Declarations first, as they hoist: a scope is a function or a block node.
  const hoist = (node, fn, block) => {
    if (isFunction(node) || node.type === "FunctionDeclaration") {
      if (node.type === "FunctionDeclaration" && node.id) declare(block, [node.id]);
      if (node.type === "FunctionExpression" && node.id) declare(node, [node.id]);
      declare(node, node.params.flatMap(declaredBy));
      for (const child of [...node.params, ...(node.body.type === "BlockStatement" ? node.body.body : [node.body])])
        hoist(child, node, node);
      return;
    }
    if (node.type === "VariableDeclaration") {
      declare(
        node.kind === "var" ? fn : block,
        node.declarations.flatMap((d) => declaredBy(d.id)),
      );
    }
    if (node.type === "ClassDeclaration" && node.id) declare(block, [node.id]);
    if (node.type === "CatchClause") declare(node, declaredBy(node.param));
    const inner = BLOCKS.has(node.type) || node.type === "CatchClause" ? node : block;
    for (const child of children(node)) hoist(child, fn, inner);
  };
  hoist(root, root, root);
  const found = new Map();
  const resolve = (node, chain) => {
    // A function declaration's name belongs to the scope around it.
    const name = node.type === "FunctionDeclaration" ? node.id : null;
    if (name) resolve(name, chain);
    if (scopes.has(node)) chain = [node, ...chain];
    if (node.type === "Identifier") {
      const scope = chain.find((s) => scopes.get(s).has(node.name));
      if (scope) found.set(node, scopes.get(scope).get(node.name));
    }
    for (const child of children(node)) if (child !== name) resolve(child, chain);
  };
  resolve(root, []);
  return found;
}

/** A function's source with its minified names replaced: its own variables
 * become a0, a1… by name, in order of appearance, and anything from another
 * module (`I.rbe.DM`, `(0, _.pp)(…)`) becomes `<import>`, keeping what is
 * read from it (`<import>.DM`). Whitespace goes too, so the text only changes with the
 * code. A whole webpack module takes its imports (`r = n(17928)`) for
 * another module's, and its export map for `<exports>`, as both are named
 * by the minifier.
 *
 * What the bundler numbers goes too, as a build renumbers it without the
 * code changing: the module ids passed to `require` (`n(17928)`,
 * `n.bind(n, 17928)`) become `<module>`, and loading a lazy module's chunks,
 * `n.e(…)` or `Promise.all([n.e(…), …])` however many, becomes `<chunks>`.
 * `require` names the module's require where `fn` is inside it, and `build`
 * the build number, which some code holds and becomes `<build>`. */
function normalized(source, fn, { module = false, require: outer, build } = {}) {
  const param = module ? fn.params[2] : undefined;
  const require = module ? param?.name : undefined;
  const declared = declarations(fn);
  const imports = new Set();
  walk(fn, (n) => {
    const init = n.type === "VariableDeclarator" ? n.init : null;
    if (require && init?.type === "CallExpression" && init.callee.type === "Identifier" && init.callee.name === require)
      imports.add(n.id);
  });
  // Declared within, and not as an import.
  const local = (id) => declared.has(id) && !imports.has(declared.get(id));
  const names = new Set();
  const edits = [];
  // The module's own require: its parameter, or from outside the function.
  const requireName = module ? require : outer;
  const isRequire = (id) =>
    id?.type === "Identifier" && id.name === requireName && (module ? declared.get(id) === param : !local(id));
  const numeric = (node) => node?.type === "Literal" && typeof node.value === "number";
  const loadsChunk = (node) =>
    node?.type === "CallExpression" &&
    node.callee.type === "MemberExpression" &&
    !node.callee.computed &&
    node.callee.property.name === "e" &&
    isRequire(node.callee.object);
  const loadsChunks = (node) =>
    loadsChunk(node) ||
    (node?.type === "CallExpression" &&
      node.callee.type === "MemberExpression" &&
      node.callee.object.name === "Promise" &&
      node.callee.property.name === "all" &&
      node.arguments[0]?.type === "ArrayExpression" &&
      node.arguments[0].elements.length > 0 &&
      node.arguments[0].elements.every(loadsChunk));
  walk(fn, (n) => {
    // A module comes with and without the directive, from chunk to chunk.
    if (n.type === "ExpressionStatement" && n.directive === "use strict") {
      edits.push({ start: n.start, end: n.end, text: "" });
      return false;
    }
    if (loadsChunks(n)) {
      edits.push({ start: n.start, end: n.end, text: "<chunks>" });
      return false;
    }
    if (n.type === "CallExpression") {
      const [first, second] = n.arguments;
      if (isRequire(n.callee) && numeric(first)) edits.push({ start: first.start, end: first.end, text: "<module>" });
      const bound = n.callee.type === "MemberExpression" && !n.callee.computed && n.callee.property.name === "bind";
      if (bound && isRequire(n.callee.object) && numeric(second)) {
        edits.push({ start: second.start, end: second.end, text: "<module>" });
      }
    }
    if (n.type === "Literal" && build != null && String(n.value) === String(build)) {
      edits.push({ start: n.start, end: n.end, text: "<build>" });
    }
    const callee = n.type === "CallExpression" ? n.callee : null;
    if (
      require &&
      callee?.type === "MemberExpression" &&
      callee.object.name === require &&
      callee.property.name === "d"
    ) {
      // `n.d(t, {}, { f: function … })` defines exports in place, and those
      // functions are the module's code: only their names go.
      const inline = n.arguments[2];
      if (inline?.type !== "ObjectExpression") {
        edits.push({ start: n.start, end: n.end, text: "<exports>" });
        return false;
      }
      edits.push({ start: n.start, end: inline.start, text: "<exports>(" });
      for (const p of inline.properties) {
        if (p.type === "Property" && !p.shorthand) edits.push({ start: p.key.start, end: p.key.end, text: "<export>" });
      }
      edits.push({ start: inline.end, end: n.end, text: ")" });
      return;
    }
    if (n.type === "MemberExpression" && !n.computed) {
      names.add(n.property);
      const root = n.object;
      if (root.type === "Identifier" && !local(root) && !(root.name in globalThis)) {
        edits.push({ start: root.start, end: n.end, text: "<import>" });
        return false;
      }
    }
    const keyed = ["MethodDefinition", "PropertyDefinition"].includes(n.type) && !n.computed;
    if ((n.type === "Property" && !n.computed && !n.shorthand) || keyed) names.add(n.key);
    if (n.type !== "Identifier" || names.has(n)) return;
    if (local(n)) edits.push({ start: n.start, end: n.end, local: n.name });
    else if (!(n.name in globalThis)) edits.push({ start: n.start, end: n.end, text: "<import>" });
  });
  const locals = new Map();
  let text = "";
  let at = fn.start;
  for (const edit of edits.sort((a, b) => a.start - b.start)) {
    if (edit.start < at) continue;
    if (edit.local && !locals.has(edit.local)) locals.set(edit.local, `a${locals.size}`);
    text += source.slice(at, edit.start) + (edit.text ?? locals.get(edit.local));
    at = edit.end;
  }
  text += source.slice(at, fn.end);
  return text.replace(/\s*([^\w\s$])\s*/g, "$1").replace(/\s+/g, " ");
}

/** Whether code holds an anchor as a whole token: a name not inside a
 * longer one, or a string literal exactly. A substring would also find
 * `https://cdn.discordapp.com` in every asset link. */
function holds(code, anchor) {
  if (/^[A-Za-z_$][\w$]*$/.test(anchor))
    return new RegExp(`(?<![\\w$])${anchor.replace(/\$/g, "\\$")}(?![\\w$])`).test(code);
  return code.includes(`"${anchor}"`) || code.includes(`'${anchor}'`);
}

/** A constant's value: a literal, or an array or `new Set([…])` of them
 * (a set sorted, as its order means nothing). Undefined for anything else. */
function constantOf(node) {
  if (node?.type === "Literal") return node.value;
  const literals = (array) =>
    array?.type === "ArrayExpression" && array.elements.every((e) => e?.type === "Literal")
      ? array.elements.map((e) => e.value)
      : undefined;
  if (node?.type === "ArrayExpression") return literals(node);
  if (node?.type === "NewExpression" && node.callee.type === "Identifier" && node.callee.name === "Set") {
    return literals(node.arguments[0])?.sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
  }
  return undefined;
}

/** An experiment config as data: literals, objects and arrays as they are,
 * `!0` and `void 0` as what they mean, `new X(…)` and calls by their
 * arguments, and anything named by the minifier as `<import>` or
 * `<function>`, which a build can rename. */
function valueOf(node) {
  switch (node?.type) {
    case "Literal":
      return node.value;
    case "TemplateLiteral":
      return node.expressions.length === 0 ? node.quasis[0].value.cooked : "<template>";
    case "UnaryExpression":
      if (node.operator === "!" && node.argument.type === "Literal") return !node.argument.value;
      if (node.operator === "void") return null;
      if (node.operator === "-" && node.argument.type === "Literal") return -node.argument.value;
      return "<expression>";
    case "ObjectExpression":
      return Object.fromEntries(
        node.properties.map((p) =>
          p.type === "SpreadElement" ? ["...", "<spread>"] : [keyName(p) ?? "[computed]", valueOf(p.value)],
        ),
      );
    case "ArrayExpression":
      return node.elements.map(valueOf);
    case "NewExpression":
    case "CallExpression":
      return { "<call>": node.arguments.map(valueOf) };
    case "ArrowFunctionExpression":
    case "FunctionExpression":
      return "<function>";
    default:
      return node ? "<import>" : null;
  }
}

/** An experiment definition: Apex `{ name, kind, defaultConfig, variations }`
 * or the older `{ kind, id, label, defaultConfig, treatments }`. */
function experimentOf(node) {
  if (node?.type !== "ObjectExpression") return null;
  const get = (key) => node.properties.find((p) => keyName(p) === key)?.value;
  const kind = get("kind");
  if (kind?.type !== "Literal" || !["user", "guild", "installation"].includes(kind.value)) return null;
  const literal = (key) => (get(key)?.type === "Literal" ? get(key).value : null);
  if (typeof literal("name") === "string" && get("variations")) {
    const variants = get("variations").type === "ObjectExpression" ? get("variations").properties : [];
    return [
      literal("name"),
      {
        system: "apex",
        kind: kind.value,
        default: valueOf(get("defaultConfig")),
        variants: Object.fromEntries(variants.map((p) => [keyName(p) ?? "[computed]", valueOf(p.value)])),
      },
    ];
  }
  if (typeof literal("id") === "string" && get("treatments")?.type === "ArrayExpression") {
    const treatments = get("treatments").elements.map((t) => valueOf(t));
    return [
      literal("id"),
      {
        system: "legacy",
        kind: kind.value,
        label: literal("label"),
        default: valueOf(get("defaultConfig")),
        variants: Object.fromEntries(treatments.map((t) => [String(t?.id), { label: t?.label, config: t?.config }])),
      },
    ];
  }
  return null;
}

/** A protobuf message as the client compiles it:
 * `class X extends … { constructor() { super("pkg.Type", [{ no: 1, name: "a",
 * kind: "scalar", T: 8 }, …]) } }`. Null for any other class. */
function messageOf(node) {
  let found = null;
  walk(node.body, (n) => {
    const [name, fields] = n.type === "CallExpression" && n.callee.type === "Super" ? n.arguments : [];
    if (name?.type === "Literal" && typeof name.value === "string" && fields?.type === "ArrayExpression") {
      found = { name: name.value, fields: fields.elements.filter((f) => f?.type === "ObjectExpression") };
    }
  });
  return found;
}

/** One field of a message: `{ no, name, kind, T }` as a number, a name and
 * what it holds. A message field names its type through an arrow function,
 * `T: () => X` for a message of the module and `T: () => P.hU` for another
 * module's, whose name is only known once every module has been read. */
function protoFieldOf(object, bindings) {
  const get = (key) => object.properties.find((p) => keyName(p) === key)?.value;
  const [no, name, kind, T] = [get("no"), get("name"), get("kind"), get("T")];
  if (no?.type !== "Literal" || name?.type !== "Literal" || kind?.type !== "Literal") return null;
  const field = { no: no.value, name: name.value, kind: kind.value, repeated: get("repeat") !== undefined };
  if (kind.value === "scalar") field.type = T?.type === "Literal" ? String(T.value) : "?";
  else if (kind.value === "enum") {
    const named = isFunction(T) && T.body.type === "ArrayExpression" ? T.body.elements[0] : null;
    field.type = named?.type === "Literal" ? named.value : "?";
  } else {
    const target = isFunction(T) ? T.body : null;
    if (target?.type === "Identifier") field.local = bindings.declared.get(target);
    else if (target?.type === "MemberExpression" && target.object.type === "Identifier" && !target.computed) {
      field.from = [bindings.imports.get(bindings.declared.get(target.object)), target.property.name];
    }
  }
  return field;
}

/** What a module's code refers to: its imports (`r = n(17928)`), the
 * experiments it defines, its exports (`n.d(t, { ew: () => o })`) and its
 * other declarations, each keyed by the identifier declaring it, as
 * minifiers reuse a name in scopes that don't see each other. */
function bindingsOf(body, require) {
  const declared = declarations(body);
  const imports = new Map();
  const experiments = new Map();
  const exported = new Map();
  const locals = new Map();
  walk(body, (n) => {
    if (n.type === "VariableDeclarator" && n.id.type === "Identifier" && n.init) {
      const init = n.init;
      const call = init.type === "CallExpression" ? init : null;
      if (
        call?.callee.type === "Identifier" &&
        call.callee.name === require &&
        typeof call.arguments[0]?.value === "number"
      ) {
        imports.set(n.id, String(call.arguments[0].value));
      } else if (call && experimentOf(call.arguments[0])) {
        experiments.set(n.id, experimentOf(call.arguments[0])[0]);
      } else {
        locals.set(n.id, init);
      }
    }
    if (n.type === "FunctionDeclaration" && n.id) locals.set(n.id, n.body);
    const callee = n.type === "CallExpression" ? n.callee : null;
    // `n.d(t, { K: () => a })` exports through getters; newer builds also
    // pass values, the code itself: `n.d(t, {}, { K: function () { … } })`.
    if (callee?.type === "MemberExpression" && callee.object.name === require && callee.property.name === "d") {
      const [, getters, values] = n.arguments;
      for (const p of getters?.type === "ObjectExpression" ? getters.properties : []) {
        const value = isFunction(p.value) ? p.value.body : null;
        if (value?.type === "Identifier" || value?.type === "MemberExpression") exported.set(keyName(p), value);
      }
      for (const p of values?.type === "ObjectExpression" ? values.properties : []) {
        if (p.type === "Property") exported.set(keyName(p), p.value);
      }
    }
  });
  // `let l = a;` re-exports an experiment under another name.
  for (const [id, init] of locals) {
    const target = init.type === "Identifier" ? declared.get(init) : null;
    if (experiments.has(target)) experiments.set(id, experiments.get(target));
  }
  return { declared, imports, experiments, exported, locals };
}

/** The experiments `node` uses directly, and the exports of other modules
 * it reads (`"219882.ew"`), following the module's own functions. */
function touches(node, bindings) {
  const experiments = new Set();
  const reads = new Set();
  const seen = new Set();
  const queue = [node];
  while (queue.length > 0) {
    const stack = [queue.pop()];
    while (stack.length > 0) {
      const n = stack.pop();
      if (n.type === "MemberExpression" && !n.computed) {
        const from = n.object.type === "Identifier" ? bindings.imports.get(bindings.declared.get(n.object)) : null;
        if (from) reads.add(`${from}.${n.property.name}`);
        else stack.push(n.object);
        continue;
      }
      if (n.type === "Identifier") {
        const id = bindings.declared.get(n);
        if (bindings.experiments.has(id)) experiments.add(bindings.experiments.get(id));
        else if (bindings.locals.has(id) && !seen.has(id)) {
          seen.add(id);
          queue.push(bindings.locals.get(id));
        }
        continue;
      }
      for (const key in n) {
        // Names that aren't references: object keys and method names.
        if (key === "key" && !n.computed && ["Property", "MethodDefinition", "PropertyDefinition"].includes(n.type))
          continue;
        const value = n[key];
        if (Array.isArray(value)) {
          for (const child of value) if (child && typeof child.type === "string") stack.push(child);
        } else if (value && typeof value.type === "string") stack.push(value);
      }
    }
  }
  return { experiments: [...experiments], reads: [...reads] };
}

/** The plain values of the module's own that `fn` reads: limits and
 * tables kept beside the code, which its normalized text names only as
 * `<import>`. */
function valuesRead(fn, bindings) {
  const found = new Set();
  walk(fn, (n) => {
    if (n.type !== "Identifier") return;
    const init = bindings.locals.get(bindings.declared.get(n));
    if (!init || isFunction(init) || init.type === "BlockStatement") return;
    const json = JSON.stringify(valueOf(init));
    if (json && json.length <= 300 && !json.includes('"<')) found.add(json);
  });
  return [...found];
}

/** Sort object keys recursively, so the JSON is stable across runs. */
function sorted(value) {
  if (Array.isArray(value)) return value.map(sorted);
  if (value && typeof value === "object") {
    return Object.fromEntries(
      Object.keys(value)
        .sort()
        .map((k) => [k, sorted(value[k])]),
    );
  }
  return value;
}

export async function snapshot(dir) {
  const meta = JSON.parse(await readFile(join(dir, "build.json"), "utf8"));
  const build = meta.build;
  const endpointTables = [];
  const calls = new Map();
  const gateway = new Map();
  const headers = new Set();
  const enums = new Map(Object.keys(WATCH.enums).map((name) => [name, new Set()]));
  const methods = new Map(WATCH.methods.map((name) => [name, new Set()]));
  const stores = new Map(WATCH.stores.map((name) => [name, new Set()]));
  const anchored = new Map(Object.keys(WATCH.modules).map((name) => [name, new Set()]));
  const constants = new Map(WATCH.constants.map((name) => [name, new Set()]));
  const experiments = new Map();
  // The protobuf messages in watch.json, and what resolves the types of their
  // fields: every message class by its declaring identifier, and the classes
  // each module exports.
  const protos = new Map(WATCH.protos.map((name) => [name, []]));
  const messageClasses = new Map();
  const messageExports = new Map();
  // What each module's exports touch, and what the code holding a rule
  // Neucord copies touches: the watched methods, stores, modules and
  // functions, and the code around requests. Resolved across modules once
  // every module is read.
  const exportsTouch = new Map();
  const copied = new Map();
  // The function around each of the client's requests, and the functions
  // watch.json's `functions` strings find, with the exports of other
  // modules each reads: a value such as a limit often lives apart from
  // the code using it.
  const sites = new Map();
  const found = new Map(Object.keys(WATCH.functions).map((name) => [name, new Set()]));
  const defined = new Map(Object.keys(WATCH.definitions).map((name) => [name, new Set()]));
  const pending = [];
  const values = new Map();
  let modules = 0;
  let unparsed = 0;
  // What the client calls each Unicode emoji, hashed as Neucord's table is.
  let emoji = null;

  for (const file of (await readdir(join(dir, "assets"))).sort()) {
    const source = await readFile(join(dir, "assets", file), "utf8");
    let ast;
    try {
      ast = parse(source);
    } catch {
      unparsed++;
      continue;
    }
    const data = emojiData(source);
    if (data) emoji = tableHash(emojiTable(data));
    for (const { id, property } of modulesOf(ast)) {
      modules++;
      const body = property.value;
      const require = body.params[2]?.name;
      const bindings = bindingsOf(body, require);
      const exports = {};
      for (const [name, value] of bindings.exported) exports[name] = touches(value, bindings);
      exportsTouch.set(id, exports);
      // Keyed by the method's or store's name, which survive the module
      // renumbering a build can bring.
      const copy = (scope, key) => {
        const found = touches(scope, bindings);
        const all = copied.get(key) ?? { experiments: new Set(), reads: new Set() };
        found.experiments.forEach((e) => all.experiments.add(e));
        found.reads.forEach((r) => all.reads.add(r));
        copied.set(key, all);
      };
      // Exports that are plain values, by "module.name", for the code that reads them.
      for (const [name, value] of bindings.exported) {
        const init = value.type === "Identifier" ? bindings.locals.get(bindings.declared.get(value)) : value;
        const json =
          init && !isFunction(init) && init.type !== "FunctionDeclaration" ? JSON.stringify(valueOf(init)) : null;
        if (json && json.length <= 300 && !json.includes('"<')) values.set(`${id}.${name}`, json);
      }
      const functionNodes = [];
      const callNodes = [];
      const requests = [];
      const text = source.slice(body.start, body.end);
      // Modules found by strings, for rules that sit in no named function.
      for (const [name, anchors] of Object.entries(WATCH.modules)) {
        if (anchors.every((anchor) => text.includes(anchor))) {
          anchored.get(name).add(normalized(source, body, { module: true, build }));
          copy(body, name);
        }
      }
      const hasMessages = /"(?:discord_protos|google\.protobuf)\./.test(text);
      const isGatewayModule = text.includes('"READY_SUPPLEMENTAL"') && text.includes('"INITIAL_GUILD"');
      // Constants are named where they are used or exported, and often
      // defined apart: `MAX: () => c` in the export map, `c = 30` below it.
      const declared = new Map();
      const named = [];
      // A method exported by name from a function declared apart:
      // `getEmojiUnavailableReason: N` in the export map, `function N(e)` above.
      // Keyed by the declaring identifier, as a minifier gives the same name to
      // functions in scopes that don't see each other.
      const functions = new Map();
      const aliased = [];
      const messages = [];
      walk(body, (node) => {
        if (isFunction(node) || node.type === "FunctionDeclaration") functionNodes.push(node);
        if (node.type === "CallExpression") callNodes.push(node);
        if (node.type === "VariableDeclarator" && node.id.type === "Identifier" && node.init) {
          declared.set(node.id.name, node.init);
        }
        if (node.type === "Property" && constants.has(keyName(node))) named.push([keyName(node), node.value]);
        if (node.type === "ObjectExpression" && node.properties.length >= 20) {
          const paths = {};
          for (const p of node.properties) {
            const name = keyName(p);
            const path = name && CONSTANT.test(name) ? pathOf(p.value) : null;
            if (path) paths[name] = path;
          }
          if (Object.keys(paths).length >= node.properties.length * 0.7) endpointTables.push(paths);
        }
        // The HTTP layer's hook, which sets headers on every API request:
        // prepareRequest(e) { …; e.set("X-Super-Properties", n); … }
        if (node.type === "Property" && keyName(node) === "prepareRequest" && isFunction(node.value)) {
          walk(node.value.body, (n) => {
            const name = n.type === "CallExpression" ? n.arguments[0] : null;
            if (
              n.callee?.type === "MemberExpression" &&
              !n.callee.computed &&
              n.callee.property.name === "set" &&
              name?.type === "Literal" &&
              HEADER.test(name.value)
            ) {
              headers.add(name.value);
            }
          });
        }
        if (node.type === "CallExpression") {
          const callee = node.callee;
          const experiment = experimentOf(node.arguments[0]);
          if (experiment) experiments.set(experiment[0], JSON.stringify(sorted(experiment[1])));
          const options = node.arguments[0];
          const method = callee.type === "MemberExpression" && !callee.computed && METHODS[callee.property.name];
          const url =
            options?.type === "ObjectExpression" && options.properties.find((p) => keyName(p) === "url")?.value;
          if (method && url) {
            const target = url.type === "CallExpression" ? url.callee : url;
            const endpoint =
              target.type === "MemberExpression" && !target.computed && CONSTANT.test(target.property.name)
                ? target.property.name
                : pathOf(url);
            if (endpoint) {
              const get = (key) => options.properties.find((p) => keyName(p) === key)?.value;
              const call = { body: keysOf(get("body")), query: keysOf(get("query")) };
              if (get("context")) call.context = true;
              if (get("headers")) call.headers = keysOf(get("headers"));
              const key = `${method} ${endpoint}`;
              if (!calls.has(key)) calls.set(key, new Set());
              calls.get(key).add(JSON.stringify(sorted(call)));
              requests.push([key, node]);
            }
          }
          // The gateway module registers handlers as f(["EVENT", ...], handler).
          const [events, handler] = node.arguments;
          if (
            isGatewayModule &&
            events?.type === "ArrayExpression" &&
            events.elements.length > 0 &&
            events.elements.every((e) => e?.type === "Literal" && CONSTANT.test(e.value)) &&
            isFunction(handler)
          ) {
            for (const event of events.elements) {
              if (!gateway.has(event.value)) gateway.set(event.value, new Set());
              for (const field of fieldsRead(handler)) gateway.get(event.value).add(field);
            }
          }
        }
        if (node.type === "ClassDeclaration" && node.id && hasMessages) {
          const message = messageOf(node);
          if (message) {
            messageClasses.set(node.id, message.name);
            if (protos.has(message.name)) messages.push([message.name, message.fields]);
          }
        }
        if (node.type === "FunctionDeclaration" && node.id) functions.set(node.id, node);
        if (node.type === "Property" && node.value.type === "Identifier" && methods.has(keyName(node))) {
          aliased.push([keyName(node), node.value]);
        }
        // Class methods, class fields holding a function and object methods
        // alike: `isSystemDM() { … }`, `persistChanges = async () => { … }`.
        if (["MethodDefinition", "PropertyDefinition", "Property"].includes(node.type) && isFunction(node.value)) {
          const name = !node.computed && node.key.type === "Identifier" ? node.key.name : null;
          if (methods.has(name)) {
            methods.get(name).add(normalized(source, node.value, { require, build }));
            copy(node.value, name);
          }
        }
        // Stores name themselves: `static displayName = "GuildVerificationStore"`.
        // Their rules live in functions of the module around them.
        if (node.type === "PropertyDefinition" && node.static && !node.computed && node.key.name === "displayName") {
          const name = node.value?.value;
          if (stores.has(name)) {
            stores.get(name).add(normalized(source, body, { module: true, build }));
          }
        }
        // A store's class: its rules are its methods and what they call.
        if (node.type === "ClassDeclaration" || node.type === "ClassExpression") {
          const store = node.body.body.find(
            (m) =>
              m.type === "PropertyDefinition" && m.static && m.key.name === "displayName" && stores.has(m.value?.value),
          );
          if (store) copy(node.body, store.value.value);
        }
        const table = node.type === "ObjectExpression" && objectEnum(node);
        if (table) {
          for (const [name, anchors] of Object.entries(WATCH.enums)) {
            if (anchors.every((a) => Object.hasOwn(table, a))) enums.get(name).add(JSON.stringify(sorted(table)));
          }
        }
        if (node.type === "SequenceExpression") {
          for (const found of enumsIn(node)) {
            for (const [name, anchors] of Object.entries(WATCH.enums)) {
              if (anchors.every((a) => Object.hasOwn(found, a))) enums.get(name).add(JSON.stringify(sorted(found)));
            }
          }
        }
      });
      if (hasMessages) {
        // The client holds each message as an instance, `let el = new es();`,
        // and imports and exports that.
        const instanceOf = (id) => {
          const init = bindings.locals.get(id);
          return init?.type === "NewExpression" && init.callee.type === "Identifier"
            ? messageClasses.get(bindings.declared.get(init.callee))
            : undefined;
        };
        const instances = new Map();
        for (const [name, value] of bindings.exported) {
          const type = value.type === "Identifier" ? instanceOf(bindings.declared.get(value)) : null;
          if (type) instances.set(name, type);
        }
        messageExports.set(id, instances);
        for (const [name, fields] of messages) {
          const found = fields.map((f) => protoFieldOf(f, bindings)).filter(Boolean);
          for (const field of found) if (field.local) field.type = instanceOf(field.local);
          protos.get(name).push(found);
        }
      }
      // The innermost function around a node, or the module's own.
      const around = (node) =>
        functionNodes
          .filter((f) => f.start <= node.start && f.end >= node.end)
          .reduce((a, b) => (b.end - b.start < a.end - a.start ? b : a), body);
      const keep = (into, key, fn) => {
        const text =
          fn === body ? normalized(source, body, { module: true, build }) : normalized(source, fn, { require, build });
        pending.push({ into, key, text, reads: touches(fn, bindings).reads, own: valuesRead(fn, bindings) });
        copy(fn, into === sites ? `request ${key}` : key);
      };
      for (const [key, node] of requests) keep(sites, key, around(node));
      // A gate: the smallest functions holding all of an entry's strings.
      for (const [name, anchors] of Object.entries(WATCH.functions)) {
        if (!anchors.every((anchor) => text.includes(anchor))) continue;
        const holding = functionNodes.filter((f) => anchors.every((a) => holds(source.slice(f.start, f.end), a)));
        for (const f of holding) {
          if (!holding.some((g) => g !== f && g.start >= f.start && g.end <= f.end)) keep(found, name, f);
        }
      }
      // A rule defined by a call outside any function of its own, such as a
      // settings row: the smallest call holding all of an entry's strings.
      for (const [name, anchors] of Object.entries(WATCH.definitions)) {
        if (!anchors.every((anchor) => text.includes(anchor))) continue;
        const holding = callNodes.filter((c) => anchors.every((a) => holds(source.slice(c.start, c.end), a)));
        for (const c of holding) {
          if (!holding.some((d) => d !== c && d.start >= c.start && d.end <= c.end)) keep(defined, name, c);
        }
      }
      for (const [name, id] of aliased) {
        const target = functions.get(bindings.declared.get(id));
        if (target) {
          methods.get(name).add(normalized(source, target, { require, build }));
          copy(target, name);
        }
      }
      for (const [name, value] of named) {
        const target =
          value.type === "ArrowFunctionExpression" && value.body.type === "Identifier"
            ? declared.get(value.body.name)
            : value;
        const found = constantOf(target);
        if (found !== undefined) constants.get(name).add(JSON.stringify(found));
      }
    }
  }

  // The API endpoint table is the one REST calls name the most; others
  // (app routes, asset paths) share its shape.
  const named = new Set([...calls.keys()].map((k) => k.split(" ")[1]));
  const score = (table) => Object.keys(table).filter((k) => named.has(k)).length;
  const endpoints = endpointTables.sort((a, b) => score(b) - score(a))[0] ?? {};

  // The experiments code holding a copied rule reads, itself or through an
  // export of the module defining them: any of them may change that rule
  // per account. Following helpers further mostly finds the media engine's.
  const resolve = (read, depth, seen) => {
    if (depth === 0 || seen.has(read)) return [];
    seen.add(read);
    const [module, name] = read.split(".");
    const table = exportsTouch.get(module);
    // Export names such as `constructor` would find the prototype's.
    if (!table || !Object.hasOwn(table, name)) return [];
    const touched = table[name];
    return [...touched.experiments, ...touched.reads.flatMap((r) => resolve(r, depth - 1, seen))];
  };
  // Code that reads none is kept too, so a report can tell code that starts
  // reading one from code just added to watch.json.
  const reached = {};
  for (const [key, { experiments: own, reads }] of copied) {
    const seen = new Set();
    reached[key] = [...new Set([...own, ...[...reads].flatMap((r) => resolve(r, 1, seen))])].sort();
  }

  // Each kept function with the values it reads from other modules, sorted,
  // as the modules' ids change from build to build.
  for (const { into, key, text, reads, own } of pending) {
    const read = [...new Set([...own, ...reads.map((r) => values.get(r)).filter(Boolean)])].sort();
    if (!into.has(key)) into.set(key, new Set());
    into.get(key).add(read.length > 0 ? `${text} <reads ${read.join(" ")}>` : text);
  }

  // A message field's type by name, wherever the client defines it.
  const typeOf = (field) => {
    if (field.type) return field.type;
    return messageExports.get(field.from?.[0])?.get(field.from?.[1]) ?? "?";
  };
  const described = (fields) =>
    Object.fromEntries(fields.map((f) => [f.no, `${f.name} ${f.kind}${f.repeated ? " repeated" : ""} ${typeOf(f)}`]));

  return sorted({
    channel: meta.channel,
    build: meta.build,
    apiVersion: meta.apiVersion ?? null,
    stats: { scripts: meta.scripts, modules, unparsed },
    endpoints,
    calls: Object.fromEntries([...calls].map(([k, v]) => [k, [...v].sort().map((s) => JSON.parse(s))])),
    gateway: Object.fromEntries([...gateway].map(([k, v]) => [k, [...v].sort()])),
    headers: [...headers].sort(),
    enums: Object.fromEntries([...enums].map(([k, v]) => [k, [...v].sort().map((s) => JSON.parse(s))])),
    methods: Object.fromEntries([...methods].map(([k, v]) => [k, [...v].sort()])),
    stores: Object.fromEntries([...stores].map(([k, v]) => [k, [...v].sort()])),
    modules: Object.fromEntries([...anchored].map(([k, v]) => [k, [...v].sort()])),
    functions: Object.fromEntries([...found].map(([k, v]) => [k, [...v].sort()])),
    definitions: Object.fromEntries([...defined].map(([k, v]) => [k, [...v].sort()])),
    sites: Object.fromEntries([...sites].map(([k, v]) => [k, [...v].sort()])),
    constants: Object.fromEntries([...constants].map(([k, v]) => [k, [...v].sort().map((s) => JSON.parse(s))])),
    protos: Object.fromEntries(
      [...protos].map(([k, v]) => [
        k,
        [...new Set(v.map((fields) => JSON.stringify(described(fields))))].sort().map((s) => JSON.parse(s)),
      ]),
    ),
    experiments: Object.fromEntries([...experiments].map(([k, v]) => [k, JSON.parse(v)])),
    reached,
    emoji,
  });
}
