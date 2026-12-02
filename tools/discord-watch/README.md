# discord-watch

Discord documents nothing a user client relies on, and changes it without
notice. The official client is the only reference that stays current, so
this follows it: a weekly workflow snapshots the client and opens an issue
when anything Neucord uses changed.

It watches traffic, nothing else: what Discord receives from Neucord should
be what it would receive from its own client, or the account stands out
(#51). So the requests, when the client sends them, and where it sends
nothing. How Neucord draws things is its own.

The client is the web build at discord.com/app; the desktop apps load that
same build, so their downloads hold none of it. Every chunk is found through
webpack's chunk map, parsed with acorn and never run.

A snapshot keeps what a third-party client depends on, stripped of minified
names so two builds differ only where Discord changed something:

- REST endpoint paths, and for every request the client makes, the body,
  query and header fields it sends.
- The function around each of the client's calls to an endpoint, reduced
  the same way as the methods below: when and whether the client sends it.
  For the endpoints Neucord calls, a change there is in the report; it is
  usually a refactor, which needs a look and no more. Over the three weekly
  builds from 668923 to 681930, the functions around the client's 118 calls
  to the 57 endpoints Neucord uses didn't change once.
- The API version the client speaks, from its page's `API_VERSION`. Neucord
  speaks the same one, since any other sets every request apart (#73).
- The headers its HTTP layer adds to every request, by name. Neucord sends
  `X-Super-Properties` because login needs it (#47); a new header there may
  be the next one Discord insists on.
- Gateway events the client registers handlers for, with the payload fields
  those handlers read. Handlers often pass the payload on whole, so a missing
  field proves nothing.
- The enums anchored in `watch.json`, matched by member names: compiled
  TypeScript enums, and flag tables written as objects, such as the
  permission bits.
- The source of the methods named in `watch.json`, with minified names
  replaced. These are rules Neucord copies rather than data it reads:
  `isSystemDM` is where the client shows no message box, and posting there
  anyway got an account flagged (#51). `getAlgorithm` is the gateway
  compression the client asks for, which Neucord asks for too (#75).
  `handleSend` is where the send queue adds `mobile_network_type` to a
  message's body: the request table only sees the identifier the queue passes
  (#196).
- The modules in `watch.json`'s `modules`, found by strings in them and
  reduced the same way: the code that builds Neucord's properties, its
  heartbeat session, the channel hiding and the image rules sit in no
  function of their own.
- The gates in `watch.json`'s `functions`: rules away from any call that
  decide whether the client sends at all (who may post, what it offers,
  when a list asks again). Each is the smallest function holding all of its
  strings as whole tokens, and a rule defined by a call of its own, such as
  a settings row, is in `definitions` the same way. Strings that find
  nothing are in the report, so a gate never goes quiet. The values a kept
  function reads, its module's own or another's export, go with it: a limit
  often lives apart from the code using it.
- The modules of the stores named in `watch.json`, reduced the same way. A
  store names itself (`static displayName`), the functions holding its
  rules don't: `GuildVerificationStore` decides where the client shows a
  server's verification steps instead of the message box (#53).
- The values named in `watch.json` (a literal, or a list or set of them),
  wherever the client defines or exports them: how many emoji a message
  can be and still show them large, which message types people write.
- The protobuf messages named in `watch.json`, by field number, name and
  type, from the schema the client compiles. The account's settings reach
  Neucord as protobuf (`user_settings_proto`), which names nothing: a field
  number that changes meaning would be read as another setting.
- What the client calls each Unicode emoji (`:slight_smile:`), hashed the way
  Neucord's copy of the names is: `emoji-table.mjs` writes that table from a
  build, and `compare` says when `crates/discord/src/emoji_names.txt` no
  longer matches the client's.
- Every experiment the client defines, with what each variant configures.
  Discord decides per account and per server which variant applies, so a
  rule Neucord copies can differ between accounts once the code behind it
  reads one: the snapshot keeps which experiments the watched code reads.
  Experiments coming and going show features before they ship, and when
  they reach everyone.

What Neucord uses is read from `crates/discord`: the endpoint table in
`endpoints.rs`, which every REST request goes through, the event names
`gateway.rs` matches on, the API version and the client build it names to
Discord in `identity.rs`, and the experiments named in `crates/discord`. Only
`watch.json` is kept by hand.

A report says which build Neucord names next to the one the client is at.
That number is the build Neucord was last checked against, so it moves once a
week's changes are handled: `cli.mjs raise-build` raises it.

A pull request that copies a rule deciding traffic adds what watches it in
the same change: a method, store, module, gate or definition here. A gate's
strings come from `cli.mjs gate <decomp> <module>`, given the line, name or
a string of the function in the decomp: it picks the rarest names and string
literals in it until they find that function, or its twins, and refuses
when nothing sets it apart. A pull request touching this directory has its
gates checked against the client as it is (`check-gates.sh`): one that
finds nothing, more than five functions or more than 40 000 characters
fails it, and what each changed gate finds is listed for review. Whether
it is the right function is for the reviewer.

What no JavaScript in the web build shows is checked by hand, when it
changes:

- The type a message's attachment names (`original_content_type`), which
  comes from Chromium's own table before the system's (`BROWSER_TYPES`):
  when Chromium's major version moves.
- The voice message recording, which is the desktop app's native
  recorder's: when the desktop app updates.

Snapshots live on the `discord-snapshots` branch, one commit per build, so
its history is the history of the client. An issue links the full diff.

## Reading the client

`node cli.mjs update <dir>` fetches the current build into a git repo, one
formatted file per webpack module. Most module ids survive a build, so
`git diff` between two commits shows what changed in each module; a build
that renumbers modules shows them as files gone and added. Run
`npm install` first; formatting needs Prettier.

The client is Discord's code: keep unpacked builds local, never commit them
here.
