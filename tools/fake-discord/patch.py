#!/usr/bin/env python3
"""Point a scratch copy of Neucord at the loopback fake and give it a command file."""
import re, sys
root = sys.argv[1]

def edit(path, old, new, count=1):
    p = f"{root}/{path}"
    s = open(p).read()
    assert old in s, (path, old)
    open(p, "w").write(s.replace(old, new, count))

edit("crates/discord/src/identity.rs", 'pub const API_BASE: &str = "https://discord.com/api/v9";',
     'pub const API_BASE: &str = "http://127.0.0.1:8099/api/v9";')
edit("crates/discord/src/identity.rs",
     'pub const GATEWAY_URL: &str = "wss://gateway.discord.gg/?encoding=json&v=9&compress=zlib-stream";',
     'pub const GATEWAY_URL: &str = "ws://127.0.0.1:8099/?encoding=json&v=9&compress=zlib-stream";')
edit("crates/discord/src/cdn.rs", 'host == "media.discordapp.net" ||', 'host == "127.0.0.1:8099" || host == "media.discordapp.net" ||')
edit("crates/discord/src/cdn.rs", 'let host = url.strip_prefix("https://").and_then(|rest| rest.split([\'/\', \'?\']).next()).unwrap_or_default();', 'let host = url.strip_prefix("http://").and_then(|rest| rest.split([\'/\', \'?\']).next()).unwrap_or_default();')
edit("crates/app/src/ui/uploads.rs", "    attach: gtk::Button,", "    pub(super) attach: gtk::Button,")
edit("crates/app/src/ui/mod.rs", "mod emoji;", "mod e2e;\nmod emoji;")
# What a right-click does to the message box's menu before GTK opens it, for `composer-menu`.
edit("crates/app/src/ui/menus.rs", "    view.add_controller(press);\n    on_keys(view, move |_| {",
     "    view.add_controller(press);\n    super::e2e::REFILL.with(|r| r.borrow_mut().push({ let refill = refill.clone(); Rc::new(move |at| refill(at)) }));\n    on_keys(view, move |_| {")
edit("crates/app/src/ui/mod.rs", "glib::spawn_future_local(async move { this.resume_session().await });",
     "let _ = &this; self.e2e_start();")
open(f"{root}/crates/app/src/ui/e2e.rs", "w").write(r"""
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use discord::Snowflake;
use gtk::{gdk, gio, glib};

use super::App;
use super::composer::Completion;

thread_local! {
    /// Each `menus::extend`'s refill, the message box's first.
    pub(super) static REFILL: RefCell<Vec<Rc<dyn Fn(Option<(f64, f64)>)>>> = RefCell::default();
}

fn shot(widget: &impl IsA<gtk::Widget>, path: &str) {
    let w = widget.upcast_ref::<gtk::Widget>();
    let paintable = gtk::WidgetPaintable::new(Some(w));
    let snapshot = gtk::Snapshot::new();
    paintable.snapshot(&snapshot, w.width() as f64, w.height() as f64);
    let Some(node) = snapshot.to_node() else { return eprintln!("e2e: nothing to draw") };
    let Some(renderer) = w.native().and_then(|n| n.renderer()) else { return eprintln!("e2e: no renderer") };
    let texture = renderer.render_texture(&node, None);
    if let Err(e) = texture.save_to_png(path) {
        eprintln!("e2e: {e}");
    }
    eprintln!("e2e: shot {path} {}x{}", w.width(), w.height());
}

/// The popover showing on `widget`, of those parented to it.
fn popover_on(widget: &gtk::Widget) -> Option<gtk::Popover> {
    let mut child = widget.first_child();
    while let Some(c) = child {
        if let Ok(p) = c.clone().downcast::<gtk::Popover>()
            && p.is_mapped()
        {
            return Some(p);
        }
        child = c.next_sibling();
    }
    None
}

fn buttons(widget: &gtk::Widget, found: &mut Vec<gtk::Button>) {
    let mut child = widget.first_child();
    while let Some(c) = child {
        if let Ok(b) = c.clone().downcast::<gtk::Button>() {
            found.push(b);
        }
        buttons(&c, found);
        child = c.next_sibling();
    }
}

impl App {
    pub(super) fn e2e_start(self: &Rc<Self>) {
        let token = std::env::var("E2E_TOKEN").ok().filter(|t| !t.is_empty()).unwrap_or_else(|| "fake-token-1".into());
        self.window.present();
        // As resuming a stored account does: its id is known before READY.
        self.account.state.borrow_mut().target = Some(Snowflake(100));
        self.connect(token, true);
        let this = Rc::downgrade(self);
        let path = std::env::var("E2E_CMD").expect("E2E_CMD");
        glib::timeout_add_local(Duration::from_millis(200), move || {
            let Some(this) = this.upgrade() else { return glib::ControlFlow::Break };
            if let Ok(text) = std::fs::read_to_string(&path) {
                let _ = std::fs::remove_file(&path);
                for line in text.lines() {
                    this.e2e_run(line);
                }
            }
            glib::ControlFlow::Continue
        });
    }

    fn e2e_run(self: &Rc<Self>, line: &str) {
        eprintln!("e2e: {line}");
        let mut parts = line.split_whitespace();
        // What follows the command word, spaces kept, for text.
        let rest = line.trim_start().split_once(' ').map_or("", |(_, rest)| rest);
        let id = |s: Option<&str>| Snowflake(s.and_then(|s| s.parse().ok()).unwrap_or(0));
        match parts.next() {
            Some("channel") => self.select_channel(id(parts.next())),
            Some("guild") => self.select_guild(id(parts.next())),
            Some("home") => self.select_home(),
            Some("attach") => self.drafts.attach.emit_clicked(),
            Some("shot") => shot(&self.window, parts.next().unwrap_or("shot.png")),
            Some("shot-popover") => {
                let anchor: Option<gtk::Widget> = match parts.next() {
                    Some("composer") => Some(self.composer.clone().upcast()),
                    Some("composer_box") => Some(self.composer_box.clone().upcast()),
                    Some("gif_button") => Some(self.gif_button.clone().upcast()),
                    other => return eprintln!("e2e: no widget {other:?}"),
                };
                match anchor.and_then(|w| popover_on(&w)) {
                    Some(popover) => shot(&popover, parts.next().unwrap_or("popover.png")),
                    None => eprintln!("e2e: no popover"),
                }
            }
            // As typed (gtk_text_view_commit_text): over the selection, in one user action, where editable.
            Some("type") => {
                let buffer = self.composer.buffer();
                let editable = self.composer.is_editable();
                buffer.begin_user_action();
                buffer.delete_selection(true, editable);
                if !buffer.insert_interactive_at_cursor(rest, editable) {
                    eprintln!("e2e: not editable");
                }
                buffer.end_user_action();
            }
            Some("set") => self.set_composer_text(rest),
            Some("suggestions") => {
                let shown = self.mention_popover.is_visible();
                let selected = self.mention_list.selected_row().map(|r| r.index());
                let rows: Vec<String> = self
                    .mention
                    .borrow()
                    .candidates
                    .iter()
                    .filter(|_| shown)
                    .map(|c| match c {
                        Completion::Mention(_, name) => format!("@{name}"),
                        Completion::Emoji(item) => format!(":{}:", item.name()),
                        Completion::Command(s) => format!("{} ({})", s.name, s.app),
                    })
                    .collect();
                eprintln!("e2e: suggestions {}", rows.len());
                for (i, row) in rows.iter().enumerate() {
                    let mark = if selected == Some(i as i32) { " *" } else { "" };
                    eprintln!("e2e: suggestion {i} {row}{mark}");
                }
                if let Some(path) = parts.next().filter(|_| shown) {
                    shot(&self.mention_popover, path);
                }
            }
            Some("pick") => self.accept_mention(parts.next().and_then(|n| n.parse().ok()).unwrap_or(0)),
            // A key pressed in the message box, by its GDK name, with modifiers after it.
            Some("key") => {
                let Some(key) = parts.next().and_then(gtk::gdk::Key::from_name) else {
                    return eprintln!("e2e: no such key");
                };
                let mut modifiers = gtk::gdk::ModifierType::empty();
                for word in parts {
                    modifiers |= match word {
                        "shift" => gtk::gdk::ModifierType::SHIFT_MASK,
                        "ctrl" => gtk::gdk::ModifierType::CONTROL_MASK,
                        "alt" => gtk::gdk::ModifierType::ALT_MASK,
                        other => return eprintln!("e2e: no modifier {other}"),
                    };
                }
                let handled = self.composer_key(key, modifiers) == glib::Propagation::Stop;
                eprintln!("e2e: key {}", if handled { "handled" } else { "not handled" });
            }
            Some("reply") => {
                let wanted = parts.next().map(|s| id(Some(s)));
                let messages = self.messages();
                let found = (0..messages.n_items())
                    .rev()
                    .filter_map(|position| crate::timelines::message_at(&messages, position))
                    .find(|m| wanted.is_none_or(|w| m.id == w));
                match found {
                    Some(message) => self.start_reply(&message, false),
                    None => eprintln!("e2e: no message to reply to"),
                }
            }
            Some("confirm") => {
                let Some(dialog) = self.window.visible_dialog().and_downcast::<adw::AlertDialog>() else {
                    return eprintln!("e2e: no alert");
                };
                // The response named, else the last that isn't the close response, as its button.
                let label = |response: &str| dialog.has_response(response).then(|| dialog.response_label(response));
                let close = label(&dialog.close_response());
                let wanted = match parts.next() {
                    Some(response) if label(response).is_none() => return eprintln!("e2e: no response {response}"),
                    response => response.and_then(label),
                };
                let mut found = Vec::new();
                buttons(dialog.upcast_ref(), &mut found);
                let chosen = found.into_iter().filter(|b| b.is_mapped()).rfind(|b| match (&wanted, b.label()) {
                    (Some(wanted), Some(text)) => &text == wanted,
                    (None, Some(text)) => close.as_ref() != Some(&text),
                    (_, None) => false,
                });
                match chosen {
                    Some(button) => button.emit_clicked(),
                    None => eprintln!("e2e: no such response"),
                }
            }
            // The message box's menu, as a right-click at x y opens it (else the Menu key): shoot it with
            // `shot-popover composer`.
            Some("composer-menu") => {
                let at = parts.next().zip(parts.next()).and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?)));
                if let Some(refill) = REFILL.with(|r| r.borrow().first().cloned()) {
                    refill(at);
                }
                if let Err(e) = self.composer.activate_action("menu.popup", None) {
                    eprintln!("e2e: {e}");
                }
            }
            // An item of the message box's menu, by its name, as chosen.
            Some("menu-item") => {
                let name = parts.next().unwrap_or_default();
                match self.composer.activate_action(&format!("menu.{name}"), None) {
                    Ok(()) => eprintln!("e2e: chose {name}"),
                    Err(e) => eprintln!("e2e: {e}"),
                }
            }
            Some("send") => {
                let button = &self.send_button;
                if !button.is_visible() || !button.is_sensitive() {
                    return eprintln!("e2e: send button visible={} sensitive={}", button.is_visible(), button.is_sensitive());
                }
                button.emit_clicked();
                eprintln!("e2e: sent");
            }
            // A copied image (2×2 red pixels), or a copied file with its path as text, as a file manager copies.
            Some("clip-image") => {
                let bytes = glib::Bytes::from_owned([255u8, 0, 0, 255].repeat(4));
                let texture = gdk::MemoryTexture::new(2, 2, gdk::MemoryFormat::R8g8b8a8, &bytes, 8);
                self.composer.clipboard().set_texture(&texture);
            }
            Some("clip-files") => {
                let path = parts.next().unwrap_or("/tmp/e2e.txt");
                let files = gdk::FileList::from_array(&[gio::File::for_path(path)]);
                let provider = gdk::ContentProvider::new_union(&[
                    gdk::ContentProvider::for_value(&files.to_value()),
                    gdk::ContentProvider::for_value(&path.to_value()),
                ]);
                if let Err(e) = self.composer.clipboard().set_content(Some(&provider)) {
                    eprintln!("e2e: {e}");
                }
            }
            Some("quit") => {
                if let Some(app) = self.window.application() {
                    app.quit();
                }
            }
            other => eprintln!("e2e: unknown {other:?}"),
        }
    }
}
""")
