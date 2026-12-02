// Compare two snapshots and write the report: first what touches Neucord
// (calls it makes, headers on every request, events it handles, enum values
// it may rely on, rules and values it copies), then a summary of everything
// else.

import { endpointsFor } from "./uses.mjs";

const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const code = (s) => `\`${s}\``;
const MAX_LINES = 80;

// A name just added to watch.json has no entry in the last snapshot, which
// isn't a change in the client. One the client doesn't have is still reported,
// or a wrong or vanished name would go unwatched for good.
const newlyWatched = (before, after) => before === undefined && after?.length > 0;
// A name dropped from watch.json has no entry in the new snapshot, which
// always has one for every name it looked for.
const unwatched = (after) => after === undefined;

function describeCalls(calls) {
  if (!calls) return "no call in the client";
  return calls
    .map((c) => {
      const parts = [`body {${c.body.join(", ")}}`];
      if (c.query.length > 0) parts.push(`query {${c.query.join(", ")}}`);
      if (c.headers) parts.push(`headers {${c.headers.join(", ")}}`);
      if (c.context) parts.push("context");
      return parts.join(", ");
    })
    .join(" | ");
}

function listChange(before = [], after = []) {
  const added = after.filter((x) => !before.includes(x));
  const removed = before.filter((x) => !after.includes(x));
  return [
    added.length > 0 && `added ${added.map(code).join(", ")}`,
    removed.length > 0 && `removed ${removed.map(code).join(", ")}`,
  ]
    .filter(Boolean)
    .join("; ");
}

// A function as it was or is, shortened: the snapshot diff has it whole.
const quoted = (text) => code(text.length > 2000 ? `${text.slice(0, 2000)}…` : text);

/** What changed among the functions kept for a call or a rule. */
function functionsChange(before = [], after = []) {
  const gone = before.filter((t) => !after.includes(t));
  const added = after.filter((t) => !before.includes(t));
  return [...gone.map((t) => `\n  - was: ${quoted(t)}`), ...added.map((t) => `\n  - now: ${quoted(t)}`)].join("");
}

function capped(lines) {
  return lines.length <= MAX_LINES ? lines : [...lines.slice(0, MAX_LINES), `- … and ${lines.length - MAX_LINES} more`];
}

/** Calls Neucord makes that match no endpoint of the client: renamed in
 * Neucord's favour, or never parsed. Worth a look, but not every week. */
export function unmatched(cur, uses) {
  return uses.rest.filter(({ path }) => endpointsFor(cur.endpoints, path).length === 0);
}

export function compare(old, cur, uses) {
  const affects = [];
  // The requests Neucord makes, by the client's name for them.
  const used = new Set();

  for (const { method, path } of uses.rest) {
    const names = new Set([...endpointsFor(old.endpoints, path), ...endpointsFor(cur.endpoints, path)]);
    for (const name of [...names].sort()) {
      const [before, after] = [old.endpoints[name], cur.endpoints[name]];
      const label = `${code(`${method} ${path}`)} (${code(name)})`;
      if (before !== after) {
        affects.push(`- ${label}: path ${before ? code(before) : "(new)"} → ${after ? code(after) : "**removed**"}`);
      }
      const key = `${method} ${name}`;
      used.add(key);
      if (!same(old.calls[key], cur.calls[key])) {
        affects.push(
          `- ${label}: the client's request changed\n  - was: ${describeCalls(old.calls[key])}\n  - now: ${describeCalls(cur.calls[key])}`,
        );
      }
      // When and whether the client sends it: the function around each of
      // its calls. A refactor shows here too, and needs a look and no more.
      // Snapshots from before these were recorded have none to compare.
      const [was, now] = [old.sites?.[key], cur.sites?.[key]];
      if (old.sites && !same(was, now)) {
        const change = !was?.length
          ? "the client now calls it"
          : !now?.length
            ? "the client no longer calls it"
            : "the code around the client's call changed";
        affects.push(`- ${label}: ${change}${functionsChange(was, now)}`);
      }
    }
  }

  // Every request goes through the client's HTTP layer, so a header it
  // starts or stops adding may soon be expected of Neucord's requests too.
  // Snapshots from before headers were recorded have none to compare.
  // Neucord speaks the client's API version, as any other would set its
  // requests apart (#73). Snapshots from before it was recorded have none.
  if (cur.apiVersion !== (old.apiVersion ?? cur.apiVersion)) {
    affects.push(`- The client's API version: ${old.apiVersion} → ${cur.apiVersion ?? "not found"}`);
  }
  if (cur.apiVersion && uses.apiVersion !== cur.apiVersion) {
    affects.push(`- Neucord speaks API v${uses.apiVersion}, the client v${cur.apiVersion}`);
  }

  const headers = old.headers && listChange(old.headers, cur.headers);
  if (headers) affects.push(`- Headers the client adds to every request: ${headers}`);

  for (const event of uses.events) {
    const [before, after] = [old.gateway[event], cur.gateway[event]];
    if (same(before, after)) continue;
    if (before && !after) affects.push(`- ${code(event)}: the client no longer handles it`);
    else if (!before)
      affects.push(`- ${code(event)}: the client now handles it, reading ${after.map(code).join(", ") || "nothing"}`);
    else affects.push(`- ${code(event)}: fields the client reads: ${listChange(before, after)}`);
  }

  // The methods in watch.json are rules Neucord copies, such as where the
  // client shows no message box; if one changes, Neucord may now disagree.
  // Snapshots from before methods were recorded have none to compare.
  const rule = (bodies) => (bodies?.length ? bodies.map(code).join(" | ") : "not found");
  for (const name of Object.keys({ ...old.methods, ...cur.methods }).sort()) {
    const [before, after] = [old.methods?.[name], cur.methods?.[name]];
    if (!old.methods || same(before, after) || newlyWatched(before, after) || unwatched(after)) continue;
    const change = after?.length ? "the client's rule changed" : "not found";
    affects.push(`- ${code(name)}: ${change}\n  - was: ${rule(before)}\n  - now: ${rule(after)}`);
  }

  // The functions in watch.json decide whether the client sends at all,
  // away from any call: who may post, what it offers, when it asks again.
  // The definitions in watch.json are the same, for rules defined by a call
  // of their own.
  for (const [kind, name] of [
    ...Object.keys({ ...old.functions, ...cur.functions }).map((n) => ["functions", n]),
    ...Object.keys({ ...old.definitions, ...cur.definitions }).map((n) => ["definitions", n]),
  ].sort((a, b) => a[1].localeCompare(b[1]))) {
    const [before, after] = [old[kind]?.[name], cur[kind]?.[name]];
    if (!old[kind] || same(before, after) || newlyWatched(before, after) || unwatched(after)) continue;
    affects.push(
      after?.length
        ? `- ${code(name)}: the client's rule changed${functionsChange(before, after)}`
        : `- ${code(name)}: its strings find nothing in the client any more`,
    );
  }

  // The stores in watch.json hold rules too, spread over a module too long
  // to quote: the full diff shows what changed.
  for (const name of Object.keys({ ...old.stores, ...cur.stores }).sort()) {
    const [before, after] = [old.stores?.[name], cur.stores?.[name]];
    if (!old.stores || same(before, after) || newlyWatched(before, after) || unwatched(after)) continue;
    affects.push(`- ${code(name)}: ${after?.length ? "the client's rule changed" : "not found"}`);
  }

  // The modules in watch.json are found by strings in them: the code that
  // builds what Neucord sends as its identity, whole, since the rules are in
  // no function of their own.
  for (const name of Object.keys({ ...old.modules, ...cur.modules }).sort()) {
    const [before, after] = [old.modules?.[name], cur.modules?.[name]];
    if (!old.modules || same(before, after) || newlyWatched(before, after) || unwatched(after)) continue;
    affects.push(`- ${code(name)}: ${after?.length ? "the client's rule changed" : "not found"}`);
  }

  // The constants in watch.json are values Neucord copies, such as how
  // many emoji a message can be and still show them large.
  const value = (values) => (values?.length ? values.map((v) => code(JSON.stringify(v))).join(" | ") : "not found");
  for (const name of Object.keys({ ...old.constants, ...cur.constants }).sort()) {
    const [before, after] = [old.constants?.[name], cur.constants?.[name]];
    if (!old.constants || same(before, after) || newlyWatched(before, after) || unwatched(after)) continue;
    const change = after?.length ? "the client's value changed" : "not found";
    affects.push(`- ${code(name)}: ${change}\n  - was: ${value(before)}\n  - now: ${value(after)}`);
  }

  // The protobuf messages in watch.json carry settings Neucord reads and
  // writes by field number: a number that means something else, or a type
  // that changed, makes Neucord read or write the wrong setting.
  const fieldsOf = (definitions) => Object.assign({}, ...(definitions ?? []));
  for (const name of Object.keys({ ...old.protos, ...cur.protos }).sort()) {
    const [before, after] = [old.protos?.[name], cur.protos?.[name]];
    if (!old.protos || same(before, after) || newlyWatched(before, after) || unwatched(after)) continue;
    if (!after?.length) {
      affects.push(`- ${code(name)}: not found`);
      continue;
    }
    const [was, now] = [fieldsOf(before), fieldsOf(after)];
    for (const number of Object.keys(was)) {
      if (!(number in now)) affects.push(`- ${code(name)}: field ${number} (${code(was[number])}) removed`);
      else if (was[number] !== now[number])
        affects.push(`- ${code(name)}: field ${number} ${code(was[number])} → ${code(now[number])}`);
    }
  }

  // Neucord keeps the client's names for Unicode emoji, for `:name:` to
  // write them. Snapshots from before they were recorded have none.
  if (cur.emoji && uses.emoji !== cur.emoji) {
    affects.push(
      "- The client's Unicode emoji names changed from what `crates/discord/src/emoji_names.txt` holds: " +
        "regenerate it with `node tools/discord-watch/emoji-table.mjs <build dir>` and look at the diff",
    );
  }

  // Experiments Neucord reads: a variant that means something else now, or
  // an experiment gone, which leaves every account on one behaviour.
  // Snapshots from before experiments were recorded have none to compare.
  const json = (v) => code(JSON.stringify(v));
  for (const name of old.experiments ? uses.experiments : []) {
    const [before, after] = [old.experiments[name], cur.experiments?.[name]];
    if (same(before, after) || newlyWatched(before, after && [after])) continue;
    affects.push(
      after
        ? `- Experiment ${code(name)} changed\n  - was: ${json(before)}\n  - now: ${json(after)}`
        : `- Experiment ${code(name)}: **removed** from the client`,
    );
  }

  // Code holding a rule Neucord copies that starts or stops reading an
  // experiment: the rule may now differ per account. Code the last snapshot
  // has no entry for was just added to watch.json. Requests count only where
  // Neucord makes them.
  for (const key of old.reached ? Object.keys({ ...old.reached, ...cur.reached }).sort() : []) {
    if (!Object.hasOwn(old.reached, key)) continue;
    if (key.startsWith("request ") && !used.has(key.slice("request ".length))) continue;
    const change = listChange(old.reached[key], cur.reached?.[key]);
    if (change) affects.push(`- ${code(key)}, which holds a rule Neucord copies, reads experiments: ${change}`);
  }

  const additions = [];
  for (const name of Object.keys({ ...old.enums, ...cur.enums }).sort()) {
    const merge = (variants = []) => Object.assign({}, ...variants);
    const [before, after] = [merge(old.enums[name]), merge(cur.enums[name])];
    for (const member of Object.keys(before)) {
      if (!(member in after)) affects.push(`- ${code(name)}: ${code(member)} (${before[member]}) removed`);
      else if (before[member] !== after[member])
        affects.push(`- ${code(name)}: ${code(member)} ${before[member]} → ${after[member]}`);
    }
    const added = Object.keys(after).filter((m) => !(m in before));
    if (added.length > 0) additions.push(`- ${code(name)}: ${added.map((m) => `${code(m)} = ${after[m]}`).join(", ")}`);
  }

  const other = [];
  const section = (title, lines) =>
    lines.length > 0 && other.push(`**${title}** (${lines.length})`, ...capped(lines), "");
  const endpointNames = Object.keys({ ...old.endpoints, ...cur.endpoints }).sort();
  section(
    "Endpoints added",
    endpointNames.filter((n) => !(n in old.endpoints)).map((n) => `- ${code(n)}: ${code(cur.endpoints[n])}`),
  );
  section(
    "Endpoints removed",
    endpointNames.filter((n) => !(n in cur.endpoints)).map((n) => `- ${code(n)}: ${code(old.endpoints[n])}`),
  );
  section(
    "Endpoint paths changed",
    endpointNames
      .filter((n) => n in old.endpoints && n in cur.endpoints && old.endpoints[n] !== cur.endpoints[n])
      .map((n) => `- ${code(n)}: ${code(old.endpoints[n])} → ${code(cur.endpoints[n])}`),
  );
  const callKeys = Object.keys({ ...old.calls, ...cur.calls }).sort();
  section(
    "Requests changed",
    callKeys
      .filter((k) => !same(old.calls[k], cur.calls[k]))
      .map((k) => `- ${code(k)}: ${describeCalls(old.calls[k])} → ${describeCalls(cur.calls[k])}`),
  );
  section(
    "Code around other requests changed",
    old.sites
      ? Object.keys({ ...old.sites, ...cur.sites })
          .sort()
          .filter((k) => !used.has(k) && !same(old.sites[k], cur.sites?.[k]))
          .map((k) => `- ${code(k)}`)
      : [],
  );
  const events = Object.keys({ ...old.gateway, ...cur.gateway }).sort();
  section(
    "Gateway events added",
    events.filter((e) => !(e in old.gateway)).map((e) => `- ${code(e)}`),
  );
  section(
    "Gateway events removed",
    events.filter((e) => !(e in cur.gateway)).map((e) => `- ${code(e)}`),
  );
  section("Enum members added", additions);
  const fields = [];
  for (const name of old.protos ? Object.keys(cur.protos ?? {}).sort() : []) {
    const [was, now] = [fieldsOf(old.protos[name]), fieldsOf(cur.protos[name])];
    const added = Object.keys(now).filter((n) => !(n in was) && old.protos[name]?.length);
    if (added.length > 0) fields.push(`- ${code(name)}: ${added.map((n) => `${n} ${code(now[n])}`).join(", ")}`);
  }
  section("Protobuf fields added", fields);
  // What Discord is building and shipping: an experiment that goes away
  // usually means its feature reached everyone, or was dropped.
  if (old.experiments) {
    const names = Object.keys({ ...old.experiments, ...cur.experiments }).sort();
    const variants = (e) => Object.keys(e.variants).join(", ") || "none";
    const describe = (e) => `${e.kind}${e.label ? ` (${e.label})` : ""}, variants ${variants(e)}`;
    section(
      "Experiments added",
      names.filter((n) => !(n in old.experiments)).map((n) => `- ${code(n)}: ${describe(cur.experiments[n])}`),
    );
    section(
      "Experiments removed",
      names.filter((n) => !(n in cur.experiments)).map((n) => `- ${code(n)}`),
    );
    section(
      "Experiments changed",
      names
        .filter((n) => n in old.experiments && n in cur.experiments && !same(old.experiments[n], cur.experiments[n]))
        .map((n) => `- ${code(n)}: ${json(old.experiments[n].variants)} → ${json(cur.experiments[n].variants)}`),
    );
  }

  return { affects, other, named: uses.buildNumber };
}

/** The issue body for a comparison. */
export function report(old, cur, { affects, other, named }) {
  const lines = [
    `Discord's ${cur.channel} client went from build ${old.build} to ${cur.build}.`,
    "",
    ...(named
      ? [
          `Neucord names build ${named} to Discord (\`CLIENT_BUILD_NUMBER\`). Once this report is handled, raise it with \`node tools/discord-watch/cli.mjs raise-build\`.`,
          "",
        ]
      : []),
    "## What Neucord uses",
    "",
    ...(affects.length > 0 ? affects : ["Nothing Neucord calls or handles changed."]),
    "",
    "## Everything else",
    "",
    ...(other.length > 0 ? ["<details><summary>Show</summary>", "", ...other, "</details>"] : ["No other changes."]),
    "",
    "Found by comparing what the official client sends and reads; the client may lag or lead the API. `tools/discord-watch` has the details.",
  ];
  let body = lines.join("\n");
  // GitHub caps issue bodies at 65536 characters.
  if (body.length > 60000) body = body.slice(0, 60000) + "\n\n… (cut; see the snapshot diff)";
  return body;
}
