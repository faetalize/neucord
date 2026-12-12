Not maintained anymore until I observe how Discord Phoenix shapes up. Sorry!

# Neucord

Another GTK Discord client? Daring today, are we...?

> [!WARNING]
> Neucord is a third-party client. Use it at your own risk.

This project intends to be a drop in replacement for the official Discord client,\
optimized first and foremost for Linux users,\
with best-in-class Wayland support,\
a performance footprint that makes you think "8GB of RAM isn't so bad in 2026",\
and tasteful extra features.

Neucord does not currently plan to ship a plugin system,\
nor will it ever introduce any ways meant to bypass or grant premium features.

Spoofing or falsely identifying the client to Discord's servers is NOT planned,\
as such, Neucord will keep announcing itself authentically as 'Neucord'.\

Staying on Discord's good side, is one of the pillars of this project, capisce?

## What doesn't work yet

A bunch of stuff. Please don't use this or login yet - and check the issues tab to get an overview on the state of things.
I'm trying to get as close as possible to Discord - feature-wise, as well as behaviorally - before making any claims of safety in terms of your account.

## Requirements

- GTK 4.24 or newer
- libadwaita 1.7 or newer
- libsoup 3
- WebKitGTK 6.0, for captchas
- GtkSourceView 5, to highlight code
- libspelling, and a dictionary enchant can use (such as Hunspell's), to check spelling
- GStreamer with its Opus and PipeWire plugins, to record voice messages, and optionally `webrtcdsp` (gst-plugins-bad), to suppress their noise and even out their volume
- libsecret, and a Secret Service provider such as GNOME Keyring or KWallet
- OpenSSL
- Rust 1.92 or newer, to build

On Arch Linux:

```sh
sudo pacman -S --needed rust gtk4 libadwaita libsoup3 webkitgtk-6.0 gtksourceview5 libspelling hunspell hunspell-en_us gst-plugins-base gst-plugin-pipewire libsecret openssl
```

## Building

```sh
git clone https://github.com/faetalize/neucord
cd neucord
cargo run --release
```

## Logging in

Scan the QR code with the Discord app on your phone, or use your email and
password. With the QR code, your password never passes through Neucord.
Discord sometimes asks for a captcha first, which Neucord shows in a
window.

You can still log in with a token. Guard it: anyone who has it controls your
account SO NEVER SHARE IT ANYWHERE!

## Theming

Neucord follows the system's light or dark preference and accent colour
(libadwaita reads both from the desktop's appearance settings). Settings →
Neucord turns the translucent, blurred bars off.

Your own stylesheet goes in `~/.config/neucord/style.css`
(`$XDG_CONFIG_HOME/neucord/`). It loads after Neucord's own at user priority,
so its rules win whatever their specificity, and saving it applies it without
a restart. GTK's `~/.config/gtk-4.0/gtk.css` applies as well. A mistake is
reported on stderr with its line, and the rest of the file still applies.

A theme only needs to set variables on `:root`:

```css
:root {
  --accent-bg-color: #d946ef;
  --neucord-rail-bg: #2a1740;
  --neucord-bar-opacity: 0.4;
}
```

Neucord's own are `--neucord-*`; unset, each is a libadwaita colour or a shade
of the text colour, so libadwaita's (`--window-bg-color`, `--sidebar-bg-color`,
`--accent-bg-color`, ...) retheme everything Neucord draws with them.

- Server rail: `--neucord-rail-bg`, `--neucord-guild-bg`,
  `--neucord-guild-hover-bg`, `--neucord-guild-active-bg` (also the pill beside
  the open one) and `--neucord-guild-active-fg`, `--neucord-badge-bg`,
  `--neucord-badge-fg`, and `--neucord-folder-bg` for a folder without a
  colour of its own.
- Messages: `--neucord-message-hover-bg`, `--neucord-reply-color` (the message
  being replied to or edited), `--neucord-highlight-color` (the one you jumped
  to), `--neucord-embed-bg` (also code blocks and image placeholders) and
  `--neucord-line` (reply spines and quotes).
- Bars over the messages (the headers, composer and a sliding sidebar):
  `--neucord-bar-opacity` and `--neucord-blur`. Off, the switch sets them to
  `1` and `0px`; a value in your stylesheet wins over it.
- Presence dots: `--neucord-online`, `--neucord-idle`, `--neucord-dnd` and
  `--neucord-offline`.

Not variables: a mention follows the accent colour, an embed's colour bar is
the embed's own, and a server folder's colour is the one set on your account.

## Privacy

Neucord connects only to Discord's API, gateway and CDN, and to hCaptcha
when Discord asks for a captcha. Captchas run in a private web view that
keeps nothing once it closes. There are no analytics and no crash
reporting. Of the calls the official client makes only to report what you
do, Neucord makes one, as the client does with every pick: which GIF picker
result you picked, for which search (`POST /gifs/select`). It identifies
itself to Discord as Neucord instead of impersonating the official client.
What it says about itself, and why: [IDENTITY.md](IDENTITY.md).

Link previews and GIFs load through Discord's media proxy, never from the
site they link to, so those sites don't see your IP address.

Your token is stored in the system keyring. Neucord's own options are in
`~/.config/neucord/config.ini`, which you can edit by hand, and what it
remembers between runs in `~/.local/state/neucord/state.ini`. Images are
cached in `~/.cache/neucord/images/`, and the videos and sound you play in
`~/.cache/neucord/videos/` (up to 256 MiB).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).
If you open a PR using an AI agent, be upfront about it; I won't bite.

## LLM Disclosure

This project is NOT vibecoded NOR mainly LLM written, however a lot of the tooling surrounding the project itself is LLM assisted!
Documentation, like the README you're currently reading, is written by me.
However, issue creation and feature discovery might be LLM spear-headed, because fuzzing through a large project such as Discord suuuuucks. I don't wanna write an issue for every single lil Discord quirk I discover.
I have an LLM doing the decomp work and diffing with the real client, alongside my own automated API diffing tools. Trust me, it helps. It'll help you avoid account bans due to missed fields or unsent headers, etc.
Finally, when it comes to actually writing the code, I personally do it.
I do press tab sometimes when VSCode's completions are good.... sometimes...

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
