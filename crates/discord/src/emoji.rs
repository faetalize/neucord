//! Emoji: a server's custom ones and the Unicode ones, which of them the
//! picker and `:name:` autocomplete offer, and what a message says for
//! each. Which custom emoji we may send is `limits.rs`'s
//! ([`Limits::emoji`]); this is the rest of what the client does with them.
//!
//! Unicode emoji are the client's own: `emoji_names.txt` lists the names it
//! gives them, their groups and skin tone variants, as
//! `tools/discord-watch/emoji-table.mjs` reads them from the client, so
//! `:slight_smile:` is what it is there.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde_json::Value;

use crate::emoji_packs::{self, EmojiPacks, Pack, PackEmoji};
use crate::emoticons;
use crate::limits::{Limits, Unavailable};
use crate::model::{Guild, Snowflake};

/// A custom emoji of a server.
#[derive(Clone, Debug, PartialEq)]
pub struct GuildEmoji {
    pub id: Snowflake,
    pub guild_id: Snowflake,
    pub name: String,
    pub animated: bool,
    /// The server lost the boost level it needed for it. The client reads
    /// the field as sent, so a payload without it counts as lost.
    pub available: bool,
    /// An integration's emoji (Twitch, say), which Nitro doesn't gate.
    pub managed: bool,
    /// Only members with one of these roles may use it; none, anyone.
    pub roles: Vec<Snowflake>,
}

impl GuildEmoji {
    fn from_value(guild_id: Snowflake, value: &Value) -> Option<GuildEmoji> {
        let id = |v: &Value| v.as_str()?.parse().ok().map(Snowflake);
        Some(GuildEmoji {
            id: id(&value["id"])?,
            guild_id,
            name: value["name"].as_str()?.to_owned(),
            animated: value["animated"] == true,
            available: value["available"] == true,
            managed: value["managed"] == true,
            roles: value["roles"].as_array().into_iter().flatten().filter_map(id).collect(),
        })
    }

    /// A server's `emojis`: a list, or the full sync the client's own store
    /// reads (`{"op": "full_sync", "items": [...]}`). An `update` op only
    /// edits a list we'd have kept from an earlier session, and we keep none.
    pub fn list(guild_id: Snowflake, value: &Value) -> Option<Vec<GuildEmoji>> {
        let items = match value {
            Value::Array(items) => items,
            Value::Object(_) if value["op"] == "full_sync" => value["items"].as_array()?,
            _ => return None,
        };
        Some(items.iter().filter_map(|e| GuildEmoji::from_value(guild_id, e)).collect())
    }

    /// What a message says for it: `<:name:id>`, `<a:name:id>` if animated.
    pub fn markup(&self) -> String {
        format!("<{}:{}:{}>", if self.animated { "a" } else { "" }, self.name, self.id)
    }

    /// Whether our roles let us use it (`isUsable` in the client's emoji
    /// store, which has no exception for owners or administrators).
    pub fn usable_with(&self, my_roles: &[Snowflake]) -> bool {
        self.roles.is_empty() || self.roles.iter().any(|r| my_roles.contains(r))
    }
}

/// What a server's role subscriptions make of one of its emoji for us
/// (`kT` and `JN` in 492494, over the `SubscriptionRoleStore`, 384684).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subscription {
    /// Not an emoji of a subscription role.
    No,
    /// One we hold the role of, or may use as the server's owner or an
    /// administrator where it is: open to us, animated or not.
    Held,
    /// One of a role we could buy: shown locked.
    Locked,
    /// The same where the server may not sell now (its monetization is
    /// restricted): shown, and unusable.
    Unavailable,
}

impl Guild {
    /// What `emoji`'s roles make of it for `me`, in a channel of `current`
    /// (a server, or none in a DM). Only a server with role subscriptions
    /// enabled has roles of that kind.
    pub fn emoji_subscription(&self, emoji: &GuildEmoji, me: Snowflake, current: Option<Snowflake>) -> Subscription {
        if emoji.roles.is_empty() || !self.features.iter().any(|f| f == "ROLE_SUBSCRIPTIONS_ENABLED") {
            return Subscription::No;
        }
        let sold = |id: &Snowflake| self.roles.iter().any(|r| r.id == *id && r.tags.subscription && r.tags.purchasable);
        if !emoji.roles.iter().any(sold) {
            return Subscription::No;
        }
        let holds = |id: &Snowflake| self.my_roles.contains(id);
        let admin = self.owner_id == Some(me)
            || self
                .roles
                .iter()
                .any(|r| holds(&r.id) && r.permissions.contains(crate::permissions::Permissions::ADMINISTRATOR));
        if emoji.roles.iter().any(|r| sold(r) && holds(r)) || (current == Some(self.id) && admin) {
            return Subscription::Held;
        }
        match self.features.iter().any(|f| f == "CREATOR_MONETIZABLE_RESTRICTED") {
            true => Subscription::Unavailable,
            false => Subscription::Locked,
        }
    }
}

/// Where emoji are being used: the open channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// The channel's server; none in a DM.
    pub guild: Option<Snowflake>,
    /// Another server's emoji are allowed in the channel: Use External
    /// Emojis there, or a DM (the client asks only in server channels).
    pub external: bool,
}

/// A Unicode emoji.
#[derive(Debug)]
pub struct UnicodeEmoji {
    /// The emoji itself.
    pub glyph: &'static str,
    /// What `:name:` calls it, the first being its own.
    pub names: Vec<&'static str>,
    /// Its group in the picker. Skin tone variants and the tone swatches
    /// have none: they only have names to convert.
    pub category: Option<Category>,
    /// Where the variant for each [`Tone`] is in the catalog, for the emoji
    /// that have one (a hand, a person).
    tones: [Option<usize>; 5],
    /// The emoji a skin tone variant is of.
    base: Option<usize>,
}

/// A skin tone, the account's default one being a setting
/// (`text_and_images.diversity_surrogate`, which holds the modifier).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Light,
    MediumLight,
    Medium,
    MediumDark,
    Dark,
}

impl Tone {
    pub const ALL: [Tone; 5] = [Tone::Light, Tone::MediumLight, Tone::Medium, Tone::MediumDark, Tone::Dark];

    /// The Fitzpatrick modifier, U+1F3FB to U+1F3FF.
    pub fn modifier(self) -> &'static str {
        ["\u{1F3FB}", "\u{1F3FC}", "\u{1F3FD}", "\u{1F3FE}", "\u{1F3FF}"][self as usize]
    }

    /// The tone a setting's modifier is; none for the default (an empty
    /// string) and for anything that is not one.
    pub fn from_modifier(modifier: &str) -> Option<Tone> {
        Tone::ALL.into_iter().find(|t| t.modifier() == modifier)
    }

    pub fn label(self) -> &'static str {
        match self {
            Tone::Light => "Light Skin Tone",
            Tone::MediumLight => "Medium-Light Skin Tone",
            Tone::Medium => "Medium Skin Tone",
            Tone::MediumDark => "Medium-Dark Skin Tone",
            Tone::Dark => "Dark Skin Tone",
        }
    }
}

impl UnicodeEmoji {
    /// What the client keeps a favourite or a count of use under: the name of
    /// the emoji without its skin tone (`convertSurrogateToBase`, 7584).
    pub fn base_name(&self) -> &'static str {
        match self.base {
            Some(index) => catalog().emoji[index].names[0],
            None => self.names[0],
        }
    }

    /// This emoji in `tone`, or itself if it has no skin tones: what the
    /// client shows and sends for it once a default tone is set
    /// (`defaultDiversityChild`, 7584).
    pub fn toned(&'static self, tone: Option<Tone>) -> &'static UnicodeEmoji {
        match tone.and_then(|t| self.tones[t as usize]) {
            Some(index) => &catalog().emoji[index],
            None => self,
        }
    }
}

/// The picker's groups of Unicode emoji.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    People,
    Nature,
    Food,
    Activities,
    Travel,
    Objects,
    Symbols,
    Flags,
}

impl Category {
    pub const ALL: [Category; 8] = [
        Category::People,
        Category::Nature,
        Category::Food,
        Category::Activities,
        Category::Travel,
        Category::Objects,
        Category::Symbols,
        Category::Flags,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Category::People => "People",
            Category::Nature => "Nature",
            Category::Food => "Food & Drink",
            Category::Activities => "Activities",
            Category::Travel => "Travel & Places",
            Category::Objects => "Objects",
            Category::Symbols => "Symbols",
            Category::Flags => "Flags",
        }
    }

    fn from_table(name: &str) -> Option<Category> {
        Some(match name {
            "people" => Category::People,
            "nature" => Category::Nature,
            "food" => Category::Food,
            "activity" => Category::Activities,
            "travel" => Category::Travel,
            "objects" => Category::Objects,
            "symbols" => Category::Symbols,
            "flags" => Category::Flags,
            _ => return None,
        })
    }
}

struct Catalog {
    emoji: Vec<UnicodeEmoji>,
    /// Every name, aliases and skin tones too, to its emoji.
    by_name: HashMap<String, usize>,
    /// Each emoji written out, skin tones too, to its emoji.
    by_glyph: HashMap<&'static str, usize>,
    /// The most characters an emoji takes.
    longest: usize,
}

/// The client's names, read from `emoji_names.txt`: a group per `@line`, an
/// emoji per line, and its skin tone variants indented below it.
fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut emoji: Vec<UnicodeEmoji> = Vec::new();
        let mut by_name = HashMap::new();
        let mut by_glyph = HashMap::new();
        let (mut category, mut parent) = (None, None);
        for line in include_str!("emoji_names.txt").lines() {
            if let Some(group) = line.strip_prefix('@') {
                category = Category::from_table(group);
                parent = None;
                continue;
            }
            let variant = line.strip_prefix('\t');
            let mut words = variant.unwrap_or(line).split(' ');
            let glyph = words.next().expect("an emoji");
            let tones = variant.and_then(|_| words.next());
            let index = emoji.len();
            by_glyph.entry(glyph).or_insert(index);
            let names: Vec<&'static str> = words.collect();
            for name in &names {
                by_name.entry((*name).to_owned()).or_insert(index);
            }
            match (variant, parent) {
                (None, _) => parent = Some(index),
                // The client also takes a single tone as `name::skin-tone-N`.
                (Some(_), Some(parent)) if tones.is_some_and(|t| !t.contains('.')) => {
                    for name in &emoji[parent].names {
                        by_name.entry(format!("{name}::skin-tone-{}", tones.unwrap_or_default())).or_insert(index);
                    }
                    if let Some(tone) = tones.and_then(|t| t.parse::<usize>().ok()).filter(|t| (1..=5).contains(t)) {
                        emoji[parent].tones[tone - 1] = Some(index);
                    }
                }
                _ => {}
            }
            let category = if variant.is_some() { None } else { category };
            emoji.push(UnicodeEmoji { glyph, names, category, tones: [None; 5], base: variant.and(parent) });
        }
        let longest = by_glyph.keys().map(|g| g.chars().count()).max().unwrap_or(1);
        Catalog { emoji, by_name, by_glyph, longest }
    })
}

/// The Unicode emoji `:name:` means, by its name or an alias.
pub fn unicode(name: &str) -> Option<&'static UnicodeEmoji> {
    let catalog = catalog();
    catalog.by_name.get(name).map(|&n| &catalog.emoji[n])
}

/// What the client calls a Unicode emoji written out, `:name:`, or nothing
/// for one it has no name for (`convertSurrogateToName`).
pub fn unicode_label(glyph: &str) -> String {
    catalog().emoji.iter().find(|e| e.glyph == glyph).map_or_else(String::new, |e| format!(":{}:", e.names[0]))
}

/// The Unicode emoji written out as `glyph`, if it has a name.
pub fn unicode_glyph(glyph: &str) -> Option<&'static UnicodeEmoji> {
    let catalog = catalog();
    let stripped = glyph.strip_suffix('\u{FE0F}').unwrap_or(glyph);
    catalog.by_glyph.get(glyph).or_else(|| catalog.by_glyph.get(stripped)).map(|&n| &catalog.emoji[n])
}

/// The emoji that starts `chars`, the longest one, and how many characters
/// it takes.
fn glyph_at(chars: &[char]) -> Option<(&'static UnicodeEmoji, usize)> {
    let catalog = catalog();
    (1..=catalog.longest.min(chars.len())).rev().find_map(|len| {
        let text: String = chars[..len].iter().collect();
        unicode_glyph(&text).map(|emoji| (emoji, len))
    })
}

/// The Unicode emoji of a picker group, in the client's order, without skin
/// tone variants (the client's default tone is a setting only the protobuf
/// settings carry).
pub fn unicode_in(category: Category) -> impl Iterator<Item = &'static UnicodeEmoji> {
    catalog().emoji.iter().filter(move |e| e.category == Some(category))
}

/// Whether any Unicode emoji has skin tones: where the picker offers to
/// choose one.
pub fn has_tones(emoji: &UnicodeEmoji) -> bool {
    emoji.tones.iter().any(Option::is_some)
}

/// The emoji of the picker and searches: every one with a group.
fn listed() -> impl Iterator<Item = &'static UnicodeEmoji> {
    catalog().emoji.iter().filter(|e| e.category.is_some())
}

/// A custom emoji as the client names it: the first of a name keeps it
/// (after the Unicode emoji, then this channel's server, then the others in
/// the order given), the rest take `~1`, `~2`, … after it.
#[derive(Clone, Debug, PartialEq)]
pub struct Named {
    pub emoji: GuildEmoji,
    pub name: String,
    /// Whether we may send it here; see [`Limits::emoji`].
    pub status: Result<(), Unavailable>,
}

/// One server's emoji we may see, by name.
#[derive(Clone, Debug)]
pub struct Server {
    pub id: Snowflake,
    pub name: String,
    pub emoji: Vec<Named>,
}

/// An emoji of the picker or a search.
#[derive(Clone, Debug)]
pub enum Item {
    Unicode(&'static UnicodeEmoji),
    Custom(Named),
}

impl Item {
    /// What goes in the message box: the emoji itself, or its markup.
    pub fn text(&self) -> String {
        match self {
            Item::Unicode(e) => e.glyph.to_owned(),
            Item::Custom(n) => n.emoji.markup(),
        }
    }

    /// The name `:name:` would write.
    pub fn name(&self) -> &str {
        match self {
            Item::Unicode(e) => e.names[0],
            Item::Custom(n) => &n.name,
        }
    }

    /// Why it can't be sent here, if it can't.
    pub fn unavailable(&self) -> Option<Unavailable> {
        match self {
            Item::Unicode(_) => None,
            Item::Custom(n) => n.status.err(),
        }
    }
}

/// What a search found: what we may send, and what Nitro would let us.
#[derive(Debug, Default)]
pub struct Found {
    pub unlocked: Vec<Item>,
    pub locked: Vec<Item>,
}

/// How much each emoji was used, by [`Library::usage_key`].
pub type Scores = HashMap<String, f64>;

/// What an emoji is picked or searched for: reactions rank by the use of
/// reactions, the rest by the use of emoji.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Intention {
    Chat,
    Reaction,
}

/// The key a reaction's emoji is counted under (see [`Library::usage_key`]),
/// as the client works it out (`MESSAGE_REACTION_ADD`, 121681): an id, or
/// the name of the emoji written out, which a skin tone is part of.
pub fn reaction_key(emoji: &crate::model::Emoji) -> Option<String> {
    match (emoji.id, emoji.name.as_deref()) {
        (Some(id), _) if id.0 != 0 => Some(id.0.to_string()),
        (_, Some(glyph)) => unicode_glyph(glyph).map(|e| e.names[0].to_owned()),
        _ => None,
    }
}

/// A message after its `:name:`s are written out.
#[derive(Debug, PartialEq)]
pub struct Translated {
    pub text: String,
    /// The custom emoji in it that Nitro would be needed for. The client
    /// sends the message all the same, and tells the sender.
    pub locked: Vec<GuildEmoji>,
    /// The keys (see [`Library::usage_key`]) of the emoji the message
    /// sends, one for each time one is written, as the client counts them
    /// when the message is sent: custom ones Nitro doesn't lock, and every
    /// Unicode one, written out or by its `:name:`.
    pub used: Vec<String>,
}

/// A server's top emoji, which the picker lists first for it
/// (`TopEmojiStore` in 354430, with the one-day life `topEmojisTTL` gives
/// them in 121681): the emoji Discord ranks highest, in order, as the ids or
/// characters it names them by.
#[derive(Debug, Default)]
pub struct TopEmojis {
    by_guild: HashMap<Snowflake, Top>,
}

#[derive(Debug, Default)]
struct Top {
    ids: Vec<String>,
    /// When what is held stops being fresh, in the clock's milliseconds.
    until: Option<u64>,
    fetching: bool,
}

const TOP_EMOJIS_LIFE_MS: u64 = 24 * 60 * 60 * 1000;

impl TopEmojis {
    /// Whether opening the picker for `guild` at `now_ms` asks (`V` in 17591):
    /// not while a fetch runs, nor while what we have is a day old at most.
    pub fn wants_fetch(&self, guild: Snowflake, now_ms: u64) -> bool {
        match self.by_guild.get(&guild) {
            None => true,
            Some(top) => !top.fetching && top.until.is_none_or(|until| now_ms >= until),
        }
    }

    pub fn fetch_started(&mut self, guild: Snowflake) {
        self.by_guild.entry(guild).or_default().fetching = true;
    }

    /// What the request answered, best first.
    pub fn fetched(&mut self, guild: Snowflake, ids: Vec<String>, now_ms: u64) {
        self.by_guild.insert(guild, Top { ids, until: Some(now_ms + TOP_EMOJIS_LIFE_MS), fetching: false });
    }

    /// A fetch that failed leaves what there was, and may be asked again.
    pub fn failed(&mut self, guild: Snowflake) {
        if let Some(top) = self.by_guild.get_mut(&guild) {
            top.fetching = false;
        }
    }

    pub fn ids(&self, guild: Snowflake) -> &[String] {
        self.by_guild.get(&guild).map_or(&[], |top| &top.ids)
    }
}

/// The top emoji a `GET /guilds/{id}/top-emojis` answer lists, by rank
/// (`emoji_rank`, lowest first).
pub fn top_emoji_ids(answer: &Value) -> Vec<String> {
    let mut items: Vec<(i64, String)> = answer["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let id = match &item["emoji_id"] {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                _ => return None,
            };
            Some((item["emoji_rank"].as_i64().unwrap_or(i64::MAX), id))
        })
        .collect();
    items.sort_by_key(|(rank, _)| *rank);
    items.into_iter().map(|(_, id)| id).collect()
}

/// How many emoji the `:name` list asks for (`s` in 496533): ten where
/// stickers may be sent too, which share its rows, else fifty.
pub fn autocomplete_search(stickers_allowed: bool) -> usize {
    if stickers_allowed { 10 } else { 50 }
}

/// How the `:name` list divides its rows between the `emoji` and the
/// `stickers` found, as `queryResults` in 496533 does: at most
/// `max(4, 8 - emoji)` stickers, then at most `max(6, search - stickers)`
/// emoji. Returns what to show of each.
pub fn autocomplete_rows(emoji: usize, stickers: usize, search: usize) -> (usize, usize) {
    let stickers = stickers.min(4.max(8usize.saturating_sub(emoji)));
    (emoji.min(6.max(search.saturating_sub(stickers))), stickers)
}

/// The emoji the open channel's account has: every server's custom ones we
/// may see, and the Unicode ones.
pub struct Library {
    pub servers: Vec<Server>,
    pub place: Place,
    /// Typed emoticons like `:)` become their emoji on [`translate`](Self::translate)
    /// (the account's "convert emoticons" setting).
    pub emoticons: bool,
    /// The emoji of packs that `:name:` and search offer, named after the
    /// servers' (see [`Self::with_packs`]).
    indexed: Vec<Named>,
    /// The packs the account pinned and what of theirs the picker lists.
    pub packs: Vec<PackSection>,
    /// How many times each name is taken by the Unicode emoji and the
    /// servers', which a pack's emoji continue.
    taken: HashMap<String, usize>,
}

/// A pinned pack's section of the picker.
#[derive(Clone, Debug)]
pub struct PackSection {
    pub id: Snowflake,
    pub name: String,
    pub emoji: Vec<Named>,
}

impl Library {
    /// `guilds` in the order the client lists servers: the channel's own
    /// first, then the rest as the rail has them.
    pub fn new<'a>(guilds: impl IntoIterator<Item = &'a Guild>, limits: &Limits, place: &Place) -> Library {
        // Unicode names are taken first, so a custom `:smile:` is `smile~1`.
        let mut taken: HashMap<String, usize> = listed().map(|e| (e.names[0].to_owned(), 1)).collect();
        let servers = guilds
            .into_iter()
            .map(|guild| {
                // An emoji of a subscription role is listed for everyone (`isUsable`, 121681).
                let subscription = |e: &GuildEmoji| guild.emoji_subscription(e, limits.me, place.guild);
                let mut usable: Vec<&GuildEmoji> = guild
                    .emojis
                    .iter()
                    .filter(|e| e.usable_with(&guild.my_roles) || subscription(e) != Subscription::No)
                    .collect();
                usable.sort_by(|a, b| a.name.cmp(&b.name));
                let emoji = usable
                    .into_iter()
                    .map(|e| {
                        let seen = taken.entry(e.name.clone()).or_insert(0);
                        let name = if *seen == 0 { e.name.clone() } else { format!("{}~{}", e.name, seen) };
                        *seen += 1;
                        Named { status: limits.emoji(e, place, subscription(e)), emoji: e.clone(), name }
                    })
                    .collect();
                Server { id: guild.id, name: guild.name.clone(), emoji }
            })
            .collect();
        Library { servers, place: *place, emoticons: false, indexed: Vec::new(), packs: Vec::new(), taken }
    }

    /// Adds the emoji packs (`getIndexablePackEmojis`, 121681): the emoji of
    /// every available pack are offered by `:name:` and search, named after
    /// the servers' emoji (a repeated name takes `~1`, …), and the packs the
    /// account pinned, in the order it pinned them, get a section of the
    /// picker, with those of their emoji that are indexed. Nothing is added
    /// while packs are off for the account.
    pub fn with_packs(mut self, packs: &EmojiPacks, pinned: &[u64], limits: &Limits) -> Library {
        self.set_packs(packs, pinned, limits);
        self
    }

    /// [`Self::with_packs`] on a library in use, which replaces what packs it had
    /// (the picker opens before the packs are fetched).
    pub fn set_packs(&mut self, packs: &EmojiPacks, pinned: &[u64], limits: &Limits) {
        let mut taken = self.taken.clone();
        self.indexed.clear();
        self.packs.clear();
        let enabled = emoji_packs::enabled(limits.experiments, limits.me);
        let status = limits.pack_emoji();
        let mut by_pack: HashMap<Snowflake, Vec<Named>> = HashMap::new();
        for (pack, emoji) in packs.indexable(enabled) {
            let seen = taken.entry(emoji.name.clone()).or_insert(0);
            let name = if *seen == 0 { emoji.name.clone() } else { format!("{}~{}", emoji.name, seen) };
            *seen += 1;
            let named = Named { emoji: emoji.guild_emoji(), name, status };
            by_pack.entry(pack.id).or_default().push(named.clone());
            self.indexed.push(named);
        }
        if enabled {
            self.packs = packs
                .pinned(pinned)
                .into_iter()
                .map(|pack| PackSection {
                    id: pack.id,
                    name: pack.name.clone(),
                    emoji: by_pack.remove(&pack.id).unwrap_or_default(),
                })
                .collect();
        }
    }

    /// A pack's emoji as the library offers one, for the page that lists
    /// whole packs, whether pinned or not: the name it would have here, and
    /// whether we may send it.
    pub fn pack_item(&self, pack: &Pack, emoji: &PackEmoji, limits: &Limits) -> Item {
        let status = match (pack.available && emoji.available, limits.pack_emoji()) {
            (false, _) => Err(Unavailable::ServerBoost),
            (true, status) => status,
        };
        let name =
            self.indexed.iter().find(|n| n.emoji.id == emoji.id).map_or_else(|| emoji.name.clone(), |n| n.name.clone());
        Item::Custom(Named { emoji: emoji.guild_emoji(), name, status })
    }

    /// The key the client files an emoji under in the favourites and the
    /// counts of use: a custom emoji's id, a Unicode one's base name (`C` in
    /// 554375).
    pub fn key(item: &Item) -> String {
        match item {
            Item::Unicode(e) => e.base_name().to_owned(),
            Item::Custom(n) => n.emoji.id.0.to_string(),
        }
    }

    /// The key the client counts a use of an emoji under (`id ?? uniqueName`):
    /// an id, or the emoji's own first name, a skin tone's included, which is
    /// not the base name a favourite is filed under.
    pub fn usage_key(item: &Item) -> String {
        match item {
            Item::Unicode(e) => e.names[0].to_owned(),
            Item::Custom(n) => n.emoji.id.0.to_string(),
        }
    }

    /// The emoji a key names, if we know it: a Unicode emoji's name first,
    /// as the client looks (`getByName` before the custom ones, 121681), and
    /// then a custom emoji's id.
    pub fn item(&self, key: &str) -> Option<Item> {
        if let Some(emoji) = unicode(key) {
            return Some(Item::Unicode(emoji));
        }
        let id = key.parse::<u64>().ok()?;
        self.custom().find(|n| n.emoji.id.0 == id).cloned().map(Item::Custom)
    }

    /// The emoji a server's top list names that the picker can show: a
    /// custom emoji by its id, a Unicode one by the character
    /// (`getTopEmojiWithoutFetchingLatest`, 121681), in the order given and
    /// without those the channel rules out.
    pub fn top(&self, ids: &[String]) -> Vec<Item> {
        ids.iter()
            .filter_map(|id| {
                let custom = id.parse::<u64>().ok().and_then(|id| self.custom().find(|n| n.emoji.id.0 == id));
                match custom {
                    Some(n) => (n.status != Err(Unavailable::NotHere)).then(|| Item::Custom(n.clone())),
                    None => unicode_glyph(id).map(Item::Unicode),
                }
            })
            .collect()
    }

    fn custom(&self) -> impl Iterator<Item = &Named> {
        self.servers.iter().flat_map(|s| &s.emoji).chain(&self.indexed)
    }

    /// The custom sections of the picker: each server's emoji, those we may
    /// send first, then those locked. The client hides what the channel's
    /// permissions rule out, and shows the rest locked.
    pub fn picker(&self) -> Vec<Server> {
        self.servers
            .iter()
            .filter_map(|server| {
                let (open, locked): (Vec<&Named>, Vec<&Named>) = server
                    .emoji
                    .iter()
                    .filter(|n| n.status != Err(Unavailable::NotHere))
                    .partition(|n| n.status.is_ok());
                let emoji: Vec<Named> = open.into_iter().chain(locked).cloned().collect();
                (!emoji.is_empty()).then(|| Server { id: server.id, name: server.name.clone(), emoji })
            })
            .collect()
    }

    /// Emoji matching `query`, best first: what we may send (at most `max`),
    /// and what Nitro would unlock. Matching ignores case, `_` and spaces,
    /// and finds the query anywhere in a name. A name that fits counts for
    /// more the more an emoji was used: `scores` has the score of each key
    /// (see [`Self::usage_key`]) that was, as [`crate::usage::History::scores`] says.
    pub fn search(&self, query: &str, max: usize, scores: &Scores) -> Found {
        let needle: String = query.to_lowercase().chars().filter(|c| !matches!(c, ' ' | '_')).collect();
        let plain = query.to_lowercase();
        let mut found: Vec<(f64, Item)> = Vec::new();
        let used = |item: &Item, fit: u32| match scores.get(&Self::usage_key(item)) {
            Some(score) => f64::from(fit) * (score / 100.0).max(1.0),
            None => f64::from(fit),
        };
        for e in listed() {
            if e.names.iter().any(|n| n.replace('_', "").contains(&needle)) {
                let item = Item::Unicode(e);
                found.push((used(&item, score(e.names[0], &plain)), item));
            }
        }
        for n in self.custom() {
            if n.name.to_lowercase().replace('_', "").contains(&needle) {
                let item = Item::Custom(n.clone());
                found.push((used(&item, score(&n.name, &plain)), item));
            }
        }
        found.sort_by(|(a, x), (b, y)| b.total_cmp(a).then_with(|| x.name().cmp(y.name())));
        let mut results = Found::default();
        for (_, item) in found {
            match item.unavailable() {
                None if results.unlocked.len() < max => results.unlocked.push(item),
                Some(Unavailable::Nitro) => results.locked.push(item),
                _ => {}
            }
        }
        results
    }

    /// The emoji `:name:` means here, found as [`Self::translate`] finds it:
    /// a custom one by the name this library gives it, else a Unicode one.
    pub fn find(&self, name: &str) -> Option<Item> {
        match self.custom().find(|n| n.name == name) {
            Some(named) => Some(Item::Custom(named.clone())),
            None => unicode(name).map(Item::Unicode),
        }
    }

    /// Writes out the `:name:`s of `text` as the client does when sending:
    /// a custom emoji's name becomes its markup, a Unicode one's the emoji.
    /// Code, links and markup already written are left alone, and a
    /// `:name:` that is no emoji stays as typed.
    pub fn translate(&self, text: &str) -> Translated {
        let by_name: HashMap<&str, &Named> = self.custom().map(|n| (n.name.as_str(), n)).collect();
        let by_id: HashMap<Snowflake, &Named> = self.custom().map(|n| (n.emoji.id, n)).collect();
        let mut locked: Vec<GuildEmoji> = Vec::new();
        let mut used: Vec<String> = Vec::new();
        // What Nitro locks is told to the sender; the rest counts as used.
        fn note(n: &Named, locked: &mut Vec<GuildEmoji>, used: &mut Vec<String>) {
            if matches!(n.status, Err(Unavailable::Nitro | Unavailable::RoleSubscription)) {
                locked.push(n.emoji.clone());
            } else {
                used.push(n.emoji.id.0.to_string());
            }
        }
        let chars: Vec<char> = text.chars().collect();
        let mut out = String::with_capacity(text.len());
        let mut i = 0;
        while i < chars.len() {
            let rest = &chars[i..];
            let skip = match rest[0] {
                '`' => code_len(rest),
                '<' => markup_len(rest),
                'h' => link_len(rest),
                _ => 0,
            };
            if skip > 0 {
                let span = &rest[..skip];
                if let Some(id) = raw_emoji_id(span)
                    && let Some(n) = by_id.get(&id)
                {
                    note(n, &mut locked, &mut used);
                }
                out.extend(span);
                i += skip;
                continue;
            }
            // An emoticon is written as the `:name:` it stands for.
            let emoticon =
                self.emoticons.then(|| emoticons::at(rest, i == 0 || chars[i - 1].is_whitespace())).flatten();
            let shortcode = match emoticon {
                Some((name, len)) => Some((name.to_owned(), len)),
                None if rest[0] == ':' => shortcode_len(rest).map(|len| (rest[1..len - 1].iter().collect(), len)),
                None => None,
            };
            if let Some((name, len)) = shortcode {
                match by_name.get(name.as_str()) {
                    Some(n) => {
                        note(n, &mut locked, &mut used);
                        out.push_str(&n.emoji.markup());
                    }
                    None => match unicode(&name) {
                        Some(e) => {
                            out.push_str(e.glyph);
                            // A skin tone written after the name is not counted.
                            let base = name.split_once("::skin-tone-").map_or(name.as_str(), |(base, _)| base);
                            used.push(unicode(base).unwrap_or(e).names[0].to_owned());
                        }
                        None => out.extend(&rest[..len]),
                    },
                }
                i += len;
                continue;
            }
            if starts_emoji(rest)
                && let Some((emoji, len)) = glyph_at(rest)
            {
                used.push(emoji.names[0].to_owned());
                out.extend(&rest[..len]);
                i += len;
                continue;
            }
            out.push(rest[0]);
            i += 1;
        }
        Translated { text: out, locked, used }
    }
}

/// Whether an emoji could start `rest`, which saves looking for one at
/// every letter: letters and spaces never do, and digits, `#` and `*` only
/// as a keycap.
fn starts_emoji(rest: &[char]) -> bool {
    match rest[0] {
        c if c.is_ascii_alphabetic() || c.is_whitespace() => false,
        '0'..='9' | '#' | '*' => matches!(rest.get(1), Some('\u{FE0F}' | '\u{20E3}')),
        c => !c.is_ascii(),
    }
}

/// How well a name fits a query (`getSearchResultsOrder`): 1, plus 4 for the
/// name being the query, 2 for it as a whole word of the name (words split
/// at `_`; a plural `s` is let by), and 1 for starting with it.
fn score(name: &str, query: &str) -> u32 {
    let lower = name.to_lowercase();
    1 + 4 * u32::from(lower == query)
        + 2 * u32::from(is_word(&lower, query) || is_word(name, query))
        + u32::from(lower.starts_with(query))
}

fn is_word(name: &str, query: &str) -> bool {
    let chars: Vec<char> = name.chars().collect();
    let query: Vec<char> = query.chars().collect();
    let boundary = |c: Option<&char>| c.is_none_or(|&c| c == '_' || c.is_ascii_uppercase());
    (0..=chars.len().saturating_sub(query.len())).any(|at| {
        let end = at + query.len();
        chars[at..].starts_with(&query)
            && (at == 0 || boundary(chars.get(at - 1)))
            && (boundary(chars.get(end)) || (chars.get(end) == Some(&'s') && boundary(chars.get(end + 1))))
    })
}

/// The length of the code span or block at the start of `rest`, or 0: a
/// run of backticks up to the next run of as many.
fn code_len(rest: &[char]) -> usize {
    let ticks = rest.iter().take_while(|&&c| c == '`').count();
    let mut at = ticks;
    while at < rest.len() {
        let run = rest[at..].iter().take_while(|&&c| c == '`').count();
        if run == ticks {
            return at + run;
        }
        at += run.max(1);
    }
    0
}

/// The length of `<a:name:id>`, `<:name:id>` or any other markup in angle
/// brackets (a mention, a timestamp) at the start of `rest`, or 0.
fn markup_len(rest: &[char]) -> usize {
    let inner = rest[1..].iter().take_while(|&&c| c != '>' && c != '<' && !c.is_whitespace()).count();
    if rest.get(1 + inner) == Some(&'>') && inner > 0 { inner + 2 } else { 0 }
}

/// The id of the emoji in `<a:name:id>` or `<:name:id>`.
fn raw_emoji_id(markup: &[char]) -> Option<Snowflake> {
    let inner: String = markup.get(1..markup.len() - 1)?.iter().collect();
    let inner = inner.strip_prefix('a').unwrap_or(&inner);
    let mut parts = inner.strip_prefix(':')?.splitn(2, ':');
    let (name, id) = (parts.next()?, parts.next()?);
    let word = !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_');
    word.then(|| id.parse().ok().map(Snowflake))?
}

/// The length of a link at the start of `rest`, or 0.
fn link_len(rest: &[char]) -> usize {
    let text: String = rest.iter().take(8).collect();
    if text.starts_with("http://") || text.starts_with("https://") {
        rest.iter().take_while(|c| !c.is_whitespace()).count()
    } else {
        0
    }
}

/// The length of the `:name:` at the start of `rest`, or `None`: the name is
/// anything but whitespace and colons, and may end in `::skin-tone-` and a
/// digit, as the client's parser takes it.
fn shortcode_len(rest: &[char]) -> Option<usize> {
    let name = rest[1..].iter().take_while(|&&c| c != ':' && !c.is_whitespace()).count();
    let tone: Vec<char> = "::skin-tone-".chars().collect();
    let at = 1 + name;
    let toned = rest[at..].starts_with(&tone) && rest.get(at + tone.len()).is_some_and(char::is_ascii_digit);
    let end = if toned { at + tone.len() + 1 } else { at };
    (name > 0 && rest.get(end) == Some(&':')).then_some(end + 1)
}

/// Why a message that carries locked emoji went out all the same: the words
/// the client says. `external` is Use External Emojis in the channel, where
/// Nitro is all that's missing.
pub fn locked_notice(locked: &[GuildEmoji], external: bool) -> &'static str {
    if locked.iter().any(|e| e.animated) {
        "This emoji doesn't work because it's animated. Discord Nitro can solve all of that, check User Settings > Nitro for details"
    } else if external {
        "This emoji doesn't work here because it's from a different server. Discord Nitro can solve all of that, check User Settings > Nitro for details"
    } else {
        "This emoji doesn't work here because it's from a different server. Upgrade to Discord Nitro to use emoji from other servers"
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::experiments::Experiments;
    use crate::limits::Nitro;

    const HOME: Snowflake = Snowflake(1);
    const OTHER: Snowflake = Snowflake(2);

    fn custom(id: &str, name: &str, extra: Value) -> Value {
        let mut e = json!({"id": id, "name": name, "available": true, "roles": []});
        e.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        e
    }

    fn guild(id: &str, roles: &[&str], emojis: Vec<Value>) -> Guild {
        let mut guild: Guild =
            serde_json::from_value(json!({"id": id, "name": format!("Server {id}"), "emojis": emojis})).unwrap();
        guild.my_roles = roles.iter().map(|r| Snowflake(r.parse().unwrap())).collect();
        guild
    }

    fn limits(nitro: &Nitro, experiments: &Experiments) -> Limits<'static> {
        // The limits only live for the call; leaking keeps the helper small.
        Limits {
            nitro: Box::leak(Box::new(nitro.clone())),
            experiments: Box::leak(Box::new(experiments.clone())),
            me: Snowflake(7),
        }
    }

    fn library(guilds: &[Guild], nitro: Value, place: Place) -> Library {
        let nitro = Nitro::from_user(&nitro);
        Library::new(guilds, &limits(&nitro, &Experiments::default()), &place)
    }

    fn here(external: bool) -> Place {
        Place { guild: Some(HOME), external }
    }

    fn names(item: &[Item]) -> Vec<&str> {
        item.iter().map(Item::name).collect()
    }

    /// The parts of a library the tests of emoticons don't use.
    fn bare() -> Library {
        Library {
            servers: vec![],
            place: Place { guild: None, external: true },
            emoticons: false,
            indexed: Vec::new(),
            packs: Vec::new(),
            taken: HashMap::new(),
        }
    }

    fn packs_answer() -> EmojiPacks {
        let emoji = |id: &str, name: &str| json!({"id": id, "name": name, "animated": false, "available": true});
        let mut packs = EmojiPacks::default();
        packs.start_fetch();
        packs.fetched(&json!([
            {"id": "10", "name": "Cats", "available": true, "emojis": [emoji("100", "tabby"), emoji("101", "plain")]},
            {"id": "20", "name": "Dogs", "available": true, "emojis": [emoji("200", "husky")]},
            {"id": "30", "name": "Gone", "available": false, "emojis": [emoji("300", "ghost")]},
        ]));
        packs
    }

    fn pack_limits(nitro: &Value, on: bool) -> Limits<'static> {
        let experiments =
            Experiments::from_ready(&json!({"apex_experiments": {"assignments": {"1": {"7": {"assignments": [
                [crate::experiments::murmur3(emoji_packs::EXPERIMENT), i64::from(on), 0, 1]
            ]}}}}}));
        limits(&Nitro::from_user(nitro), &experiments)
    }

    fn with_packs(nitro: Value, on: bool, pinned: &[u64]) -> Library {
        let guild: Guild = serde_json::from_value(json!({
            "id": "1", "name": "Server 1", "owner_id": "99", "emojis": [custom("5", "plain", json!({}))],
        }))
        .unwrap();
        let limits = pack_limits(&nitro, on);
        Library::new(&[guild], &limits, &here(true)).with_packs(&packs_answer(), pinned, &limits)
    }

    #[test]
    fn packs_add_their_emoji_to_the_names_and_a_section_for_each_pinned_one() {
        let nitro = json!({"premium_type": 2});
        let library = with_packs(nitro.clone(), true, &[20, 10, 30, 99]);
        let sections: Vec<(&str, Vec<&str>)> = library
            .packs
            .iter()
            .map(|p| (p.name.as_str(), p.emoji.iter().map(|n| n.name.as_str()).collect()))
            .collect();
        // The pinned order, and the pack that is gone listed with nothing.
        assert_eq!(sections, [("Dogs", vec!["husky"]), ("Cats", vec!["tabby", "plain~1"]), ("Gone", vec![])]);
        // Named after the server's `plain`, found by name, by id and by search.
        assert_eq!(library.find("plain~1").map(|i| i.text()), Some("<:plain:101>".to_owned()));
        assert!(library.item("200").is_some());
        let found = library.search("husky", 10, &Scores::default());
        assert_eq!(names(&found.unlocked), ["husky"]);
        // Setting them again on a library in use replaces them, with the same names.
        let mut again = with_packs(nitro.clone(), true, &[20]);
        again.set_packs(&packs_answer(), &[10, 20], &pack_limits(&nitro, true));
        again.set_packs(&packs_answer(), &[10, 20], &pack_limits(&nitro, true));
        assert_eq!(again.packs.len(), 2);
        assert_eq!(names(&[again.find("plain~1").unwrap()]), ["plain~1"]);
        assert!(again.find("plain~2").is_none(), "not named again");
        // Not pinned still offers its emoji by name, but not in the picker.
        let unpinned = with_packs(nitro.clone(), true, &[]);
        assert!(unpinned.packs.is_empty());
        assert!(unpinned.find("husky").is_some());
        // Typing one writes its markup, where it is open.
        assert_eq!(library.translate(":husky:").text, "<:husky:200>");
        assert!(library.translate(":husky:").locked.is_empty());
    }

    #[test]
    fn pack_emoji_need_nitro_and_nothing_else() {
        let library = with_packs(json!({"premium_type": 3}), true, &[10]);
        let dog = library.find("husky").unwrap();
        assert_eq!(dog.unavailable(), Some(Unavailable::Nitro), "Nitro Basic doesn't unlock them");
        assert_eq!(library.translate(":husky:").locked.len(), 1, "told as locked on sending");
        assert_eq!(library.search("husky", 10, &Scores::default()).locked.len(), 1, "a search offers them as Nitro's");
        // In a channel that keeps other servers' emoji out they are open to Nitro all the same.
        let nitro = Nitro::from_user(&json!({"premium_type": 2}));
        let experiments = Experiments::default();
        assert_eq!(limits(&nitro, &experiments).pack_emoji(), Ok(()));
        assert_eq!(limits(&Nitro::default(), &experiments).pack_emoji(), Err(Unavailable::Nitro));
    }

    #[test]
    fn packs_off_add_nothing() {
        let library = with_packs(json!({"premium_type": 2}), false, &[10]);
        assert!(library.packs.is_empty());
        assert!(library.find("husky").is_none(), "not offered by name");
        assert!(library.item("200").is_none());
        assert!(library.translate(":husky:").text == ":husky:");
    }

    #[test]
    fn the_picker_lists_a_subscription_roles_emoji_locked_unless_we_hold_it() {
        let build = |mine: &[&str]| {
            let mut home: Guild = serde_json::from_value(json!({
                "id": "1", "name": "Server 1", "owner_id": "99", "features": ["ROLE_SUBSCRIPTIONS_ENABLED"],
                "roles": [{"id": "7", "tags": {"subscription_listing_id": "70", "available_for_purchase": null}}],
                "emojis": [custom("5", "plain", json!({})),
                           custom("6", "paid", json!({"roles": ["7"], "animated": true}))],
            }))
            .unwrap();
            home.my_roles = mine.iter().map(|r| Snowflake(r.parse().unwrap())).collect();
            library(&[home], json!({}), here(true))
        };
        let status = |library: &Library, name: &str| library.custom().find(|n| n.name == name).map(|n| n.status);
        let locked = build(&[]);
        assert_eq!(status(&locked, "paid"), Some(Err(Unavailable::RoleSubscription)), "listed for everyone, locked");
        assert_eq!(status(&locked, "plain"), Some(Ok(())));
        assert_eq!(locked.picker()[0].emoji.last().map(|n| n.name.as_str()), Some("paid"), "after the open ones");
        let held = build(&["7"]);
        assert_eq!(status(&held, "paid"), Some(Ok(())), "held, and animated without Nitro");
        assert!(locked.search("paid", 10, &Scores::default()).unlocked.is_empty(), "never a search result");
        assert!(locked.translate(":paid:").locked.len() == 1, "and sending it is told as locked");
    }

    #[test]
    fn a_subscription_roles_emoji_is_open_to_its_holders_and_locked_to_the_rest() {
        let guild = |extra: serde_json::Value| -> Guild {
            let mut value = json!({"id": "1", "name": "G", "owner_id": "99", "features": ["ROLE_SUBSCRIPTIONS_ENABLED"],
                "roles": [{"id": "1", "permissions": "0"},
                          {"id": "7", "tags": {"subscription_listing_id": "70", "available_for_purchase": null}},
                          {"id": "8", "tags": {"subscription_listing_id": "80"}},
                          {"id": "9", "permissions": "8"}]});
            value.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            let mut guild: Guild = serde_json::from_value(value).unwrap();
            guild.my_roles = serde_json::from_value(extra["mine"].clone()).unwrap_or_default();
            guild
        };
        let emoji = |roles: &[u64]| GuildEmoji {
            roles: roles.iter().map(|&r| Snowflake(r)).collect(),
            ..GuildEmoji::from_value(Snowflake(1), &json!({"id": "5", "name": "x", "available": true})).unwrap()
        };
        let me = Snowflake(5);
        let here = Some(Snowflake(1));
        let sub = |g: &Guild, roles: &[u64], current| g.emoji_subscription(&emoji(roles), me, current);
        let g = guild(json!({}));
        assert_eq!(sub(&g, &[], here), Subscription::No, "no roles");
        assert_eq!(sub(&g, &[8], here), Subscription::No, "a role that isn't sold");
        assert_eq!(sub(&g, &[7], here), Subscription::Locked);
        assert_eq!(sub(&guild(json!({"mine": ["7"]})), &[7], here), Subscription::Held, "we hold it");
        assert_eq!(sub(&guild(json!({"mine": ["9"]})), &[7], here), Subscription::Held, "an administrator, here");
        assert_eq!(
            sub(&guild(json!({"mine": ["9"]})), &[7], Some(Snowflake(2))),
            Subscription::Locked,
            "not elsewhere"
        );
        assert_eq!(sub(&guild(json!({"owner_id": "5"})), &[7], here), Subscription::Held, "the owner");
        let restricted = guild(json!({"features": ["ROLE_SUBSCRIPTIONS_ENABLED", "CREATOR_MONETIZABLE_RESTRICTED"]}));
        assert_eq!(sub(&restricted, &[7], here), Subscription::Unavailable);
        let off = guild(json!({"features": []}));
        assert_eq!(sub(&off, &[7], here), Subscription::No, "without role subscriptions enabled");
    }

    #[test]
    fn a_servers_top_emoji_are_kept_for_a_day_and_named_by_id_or_character() {
        let guild = Snowflake(5);
        let mut top = TopEmojis::default();
        assert!(top.wants_fetch(guild, 0), "never asked");
        top.fetch_started(guild);
        assert!(!top.wants_fetch(guild, 1), "while it is out");
        top.failed(guild);
        assert!(top.wants_fetch(guild, 2), "a failed one is asked again");
        top.fetched(guild, vec!["7".into()], 1_000);
        assert!(!top.wants_fetch(guild, 1_000 + 86_399_999));
        assert!(top.wants_fetch(guild, 1_000 + 86_400_000));
        assert_eq!((top.ids(guild), top.ids(Snowflake(6))), (&["7".to_owned()][..], &[][..]));

        let answer = json!({"items": [{"emoji_id": "9", "emoji_rank": 2}, {"emoji_id": "🔥", "emoji_rank": 1},
                                      {"emoji_id": 4, "emoji_rank": 3}, {"emoji_rank": 4}]});
        assert_eq!(top_emoji_ids(&answer), ["🔥", "9", "4"]);
        assert!(top_emoji_ids(&json!({})).is_empty());
    }

    #[test]
    fn the_name_list_shares_its_rows_with_stickers() {
        assert_eq!((autocomplete_search(true), autocomplete_search(false)), (10, 50));
        // Ten emoji found, ten stickers: four stickers, and the emoji keep six.
        assert_eq!(autocomplete_rows(10, 10, 10), (6, 4));
        // Two emoji leave six rows of eight for stickers.
        assert_eq!(autocomplete_rows(2, 10, 10), (2, 6));
        assert_eq!(autocomplete_rows(0, 3, 10), (0, 3));
        assert_eq!(autocomplete_rows(8, 2, 10), (8, 2));
        // Without stickers nothing is taken from the emoji.
        assert_eq!(autocomplete_rows(50, 0, 50), (50, 0));
    }

    #[test]
    fn emojis_read_as_a_list_or_a_full_sync() {
        let list = json!([custom("9", "blob", json!({"animated": true, "managed": true, "roles": ["4"]}))]);
        let emoji = GuildEmoji::list(HOME, &list).unwrap();
        assert_eq!(emoji.len(), 1);
        let e = &emoji[0];
        assert_eq!((e.id, e.guild_id, e.name.as_str()), (Snowflake(9), HOME, "blob"));
        assert!(e.animated && e.managed && e.available);
        assert_eq!(e.roles, [Snowflake(4)]);
        assert_eq!(e.markup(), "<a:blob:9>");
        assert_eq!(GuildEmoji::list(HOME, &json!({"op": "full_sync", "items": list})), Some(emoji));
        assert_eq!(GuildEmoji::list(HOME, &json!({"op": "update", "writes": list, "deletes": []})), None);
        // The client reads the field as sent: without it, the server lost it.
        let bare = GuildEmoji::list(HOME, &json!([{"id": "9", "name": "blob"}])).unwrap();
        assert!(!bare[0].available && !bare[0].animated);
    }

    #[test]
    fn a_role_restricted_emoji_shows_only_to_those_with_the_role() {
        let emoji = vec![custom("9", "zclub", json!({"roles": ["40"]})), custom("10", "zall", json!({}))];
        let nitro = json!({"premium_type": 2});
        let listed = |roles: &[&str]| -> Vec<String> {
            let library = library(&[guild("1", roles, emoji.clone())], nitro.clone(), here(true));
            library.servers[0].emoji.iter().map(|n| n.name.clone()).collect()
        };
        assert_eq!(listed(&[]), ["zall"]);
        assert_eq!(listed(&["41"]), ["zall"]);
        assert_eq!(listed(&["40"]), ["zall", "zclub"]);
    }

    #[test]
    fn what_we_may_send_follows_the_client() {
        let own = GuildEmoji::list(HOME, &json!([custom("9", "own", json!({}))])).unwrap().remove(0);
        let foreign = GuildEmoji::list(OTHER, &json!([custom("10", "away", json!({}))])).unwrap().remove(0);
        let nitro = |v: Value| Nitro::from_user(&v);
        let (none, basic) = (nitro(json!({})), nitro(json!({"premium_type": 3})));
        let experiments = Experiments::default();
        let at = |n: &Nitro, e: &GuildEmoji, place| limits(n, &experiments).emoji(e, &place, Subscription::No);

        assert_eq!(at(&none, &own, here(false)), Ok(()), "a server's own emoji, to anyone");
        assert_eq!(at(&none, &foreign, here(true)), Err(Unavailable::Nitro));
        assert_eq!(at(&basic, &foreign, here(true)), Ok(()));
        assert_eq!(at(&basic, &foreign, here(false)), Err(Unavailable::NotHere), "no Use External Emojis");
        assert_eq!(at(&none, &foreign, here(false)), Err(Unavailable::NotHere), "the permission is asked first");
        let dm = Place { guild: None, external: true };
        assert_eq!(at(&none, &own, dm), Err(Unavailable::Nitro), "in a DM every server's emoji is another's");
        assert_eq!(at(&basic, &own, dm), Ok(()));

        let managed = GuildEmoji { managed: true, ..foreign.clone() };
        assert_eq!(at(&none, &managed, here(true)), Ok(()), "an integration's emoji skips Nitro");
        let animated = GuildEmoji { animated: true, ..own.clone() };
        assert_eq!(at(&none, &animated, here(true)), Err(Unavailable::Nitro));
        assert_eq!(
            at(&nitro(json!({"perks": {"active_perks_bitmask": [4]}})), &animated, here(true)),
            Err(Unavailable::Nitro)
        );
        assert_eq!(at(&nitro(json!({"perks": {"active_perks_bitmask": [2]}})), &animated, here(true)), Ok(()));
        let lost = GuildEmoji { available: false, ..own };
        assert_eq!(at(&nitro(json!({"premium_type": 2})), &lost, here(true)), Err(Unavailable::ServerBoost));
    }

    #[test]
    fn the_picker_hides_what_the_channel_rules_out_and_locks_the_rest() {
        let home = guild("1", &[], vec![custom("9", "zb", json!({"animated": true})), custom("8", "za", json!({}))]);
        let away = guild("2", &[], vec![custom("10", "zc", json!({}))]);
        let lost = guild("3", &[], vec![custom("11", "zd", json!({"available": false}))]);
        // Emojis Everywhere alone.
        let nitro = json!({"perks": {"active_perks_bitmask": [4]}});
        let guilds = [home, away, lost];

        let sections = library(&guilds, nitro.clone(), here(true)).picker();
        fn shown(s: &Server) -> Vec<(&str, bool)> {
            s.emoji.iter().map(|n| (n.name.as_str(), n.status.is_ok())).collect()
        }
        assert_eq!(shown(&sections[0]), [("za", true), ("zb", false)], "the usable first, the locked after");
        assert_eq!(shown(&sections[1]), [("zc", true)]);
        assert_eq!(shown(&sections[2]), [("zd", false)], "lost with the boosts: shown locked");

        let sections = library(&guilds, nitro, here(false)).picker();
        let ids: Vec<u64> = sections.iter().map(|s| s.id.0).collect();
        assert_eq!(
            ids,
            [1],
            "other servers' emoji are left out without Use External Emojis, a lost one's too, and so are their sections"
        );
    }

    #[test]
    fn same_names_take_a_number_after_unicode_and_the_first() {
        let home = guild("1", &[], vec![custom("9", "smile", json!({})), custom("8", "blob", json!({}))]);
        let away = guild("2", &[], vec![custom("10", "blob", json!({})), custom("11", "blob", json!({}))]);
        let library = library(&[home, away], json!({"premium_type": 2}), here(true));
        let names: Vec<&str> = library.servers.iter().flat_map(|s| s.emoji.iter().map(|n| n.name.as_str())).collect();
        assert_eq!(names, ["blob", "smile~1", "blob~1", "blob~2"]);
    }

    #[test]
    fn search_ranks_whole_names_first_and_splits_what_nitro_would_unlock() {
        let home = guild(
            "1",
            &[],
            vec![
                custom("9", "zonk_blob_party", json!({})),
                custom("8", "zonkblob", json!({})),
                custom("7", "zonk", json!({})),
            ],
        );
        let away = guild("2", &[], vec![custom("10", "zonk_far", json!({}))]);
        let free = library(&[home, away], json!({}), here(true));

        let found = free.search("zonk", 2, &Scores::new());
        assert_eq!(
            names(&found.unlocked),
            ["zonk", "zonk_blob_party"],
            "the whole name, then a word of it, up to the cap"
        );
        assert_eq!(names(&found.locked), ["zonk_far"], "the other server's, for Nitro");
        let all = free.search("zonk", 10, &Scores::new());
        assert_eq!(names(&all.unlocked), ["zonk", "zonk_blob_party", "zonkblob"]);

        assert_eq!(free.search("ZONK", 10, &Scores::new()).unlocked[0].name(), "zonk", "whatever the case");
        // Spaces and underscores don't count; the Unicode name finds too.
        assert_eq!(names(&free.search("zonk blob", 10, &Scores::new()).unlocked), ["zonk_blob_party", "zonkblob"]);
        let joy = free.search("joy", 50, &Scores::new()).unlocked;
        assert!(joy.iter().any(|i| matches!(i, Item::Unicode(e) if e.glyph == "😂")));
        assert!(joy.iter().all(|i| !matches!(i, Item::Unicode(e) if e.category.is_none())), "no variants");
        assert!(free.search("zzzzqq", 10, &Scores::new()).unlocked.is_empty());
    }

    #[test]
    fn a_default_tone_picks_the_variant_where_there_is_one() {
        let thumbs = unicode("thumbsup").unwrap();
        assert!(has_tones(thumbs));
        assert_eq!(thumbs.toned(None).glyph, "👍");
        assert_eq!(thumbs.toned(Some(Tone::Medium)).glyph, "👍🏽");
        assert_eq!(thumbs.toned(Some(Tone::Dark)).glyph, "👍🏿");
        let grinning = unicode("grinning").unwrap();
        assert!(!has_tones(grinning));
        assert_eq!(grinning.toned(Some(Tone::Light)).glyph, "😀", "nothing to tone");
        // A pair of hands has tones of its own for each, which no single tone picks.
        let handshake = unicode("handshake").unwrap();
        assert_eq!(handshake.toned(Some(Tone::Light)).glyph, "🤝🏻");
    }

    #[test]
    fn a_favourite_is_filed_under_the_emoji_without_its_tone() {
        let thumbs = unicode("thumbsup").unwrap();
        let toned = thumbs.toned(Some(Tone::Dark));
        assert_eq!(Library::key(&Item::Unicode(toned)), "thumbsup");
        assert_eq!(Library::key(&Item::Unicode(thumbs)), "thumbsup");
        let library =
            Library { servers: vec![], place: Place { guild: None, external: true }, emoticons: false, ..bare() };
        assert!(matches!(library.item("thumbsup"), Some(Item::Unicode(e)) if e.glyph == "👍"));
        assert!(library.item("no_such_emoji_at_all").is_none());
        assert!(library.item("12345").is_none(), "an id nobody has");
        // A name that is all digits is still a name.
        assert!(matches!(library.item("100"), Some(Item::Unicode(e)) if e.glyph == "💯"));
    }

    #[test]
    fn emoticons_become_emoji_only_where_the_client_converts_them() {
        let off = Library { servers: vec![], place: Place { guild: None, external: true }, emoticons: false, ..bare() };
        let on = Library { servers: vec![], place: off.place, emoticons: true, ..bare() };
        let said = |library: &Library, text: &str| library.translate(text).text;
        assert_eq!(said(&off, ":) hi"), ":) hi", "the setting is off");
        assert_eq!(said(&on, ":) hi <3\nx ;-)"), "🙂 hi ❤️\nx 😉");
        assert_eq!(said(&on, "hi:) :)x a:) `:)` <:)>"), "hi:) :)x a:) `:)` <:)>", "it stands alone, after a space");
        assert_eq!(said(&on, ":smile: :)"), "😄 🙂", "beside a shortcode");
    }

    #[test]
    fn tones_are_their_modifiers() {
        assert_eq!(Tone::from_modifier("🏽"), Some(Tone::Medium));
        assert_eq!(Tone::from_modifier(""), None);
        assert_eq!(Tone::from_modifier("x"), None);
        for tone in Tone::ALL {
            assert_eq!(Tone::from_modifier(tone.modifier()), Some(tone));
        }
        assert_eq!(unicode("skin-tone-3").map(|e| e.glyph), Some(Tone::Medium.modifier()));
    }

    #[test]
    fn unicode_emoji_by_name_alias_and_skin_tone() {
        let glyph = |name: &str| unicode(name).map(|e| e.glyph);
        assert_eq!(glyph("thumbsup"), Some("👍"));
        assert_eq!(glyph("+1"), Some("👍"));
        assert_eq!((glyph("slight_smile"), glyph("slightly_smiling_face")), (Some("🙂"), Some("🙂")));
        assert_eq!(glyph("no_such_emoji_at_all"), None);
        // A variant by its own names, and a single tone also as the client takes it after the name.
        assert_eq!(glyph("thumbsup_tone2"), Some("👍🏼"));
        assert_eq!(glyph("thumbsup::skin-tone-2"), Some("👍🏼"));
        assert_eq!(glyph("+1::skin-tone-5"), Some("👍🏿"));
        assert_eq!(glyph("handshake_light_skin_tone_dark_skin_tone"), Some("🫱🏻‍🫲🏿"));
        assert_eq!(glyph("skin-tone-3"), Some("🏽"));
        // Unicode 17's, which the client named in 683143.
        assert_eq!(glyph("distorted_face"), Some("🫪"));
        assert!(unicode_in(Category::Flags).any(|e| e.glyph == "🏁"));
        assert!(Category::ALL.iter().all(|&c| unicode_in(c).next().is_some()));
        // Variants and swatches are no picker emoji.
        assert!(Category::ALL.iter().flat_map(|&c| unicode_in(c)).all(|e| e.category.is_some() && !e.names.is_empty()));
        assert!(unicode_in(Category::People).all(|e| e.glyph != "👍🏼"));
        assert_eq!(catalog().emoji.iter().map(|e| e.names.len()).sum::<usize>(), 6276, "the client's names, all kept");
    }

    #[test]
    fn sending_writes_names_out_as_the_client_does() {
        let home =
            guild("1", &[], vec![custom("9", "blob", json!({})), custom("8", "spin", json!({"animated": true}))]);
        let away = guild("2", &[], vec![custom("10", "far", json!({}))]);
        let free = library(&[home.clone(), away.clone()], json!({}), here(true));
        let say = |text: &str| free.translate(text).text;

        assert_eq!(say("hi :blob: and :smile:"), "hi <:blob:9> and 😄");
        assert_eq!(say(":unknown: :blob"), ":unknown: :blob", "no emoji, no change");
        assert_eq!(say("a:blob:b"), "a<:blob:9>b");
        assert_eq!(
            say("`:blob:` ``:smile:`` ```\n:blob:\n``` :blob:"),
            "`:blob:` ``:smile:`` ```\n:blob:\n``` <:blob:9>"
        );
        assert_eq!(say("<:blob:9> <@5> https://x.test/:blob:"), "<:blob:9> <@5> https://x.test/:blob:");
        assert_eq!(say("::blob: :: :"), ":<:blob:9> :: :", "a name is no colons or spaces");

        // The whole message goes out, and says what Nitro would have done.
        let sent = free.translate(":blob: :far: <:spin:8> :spin:");
        assert_eq!(sent.text, "<:blob:9> <:far:10> <:spin:8> <a:spin:8>");
        let locked: Vec<&str> = sent.locked.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(locked, ["far", "spin", "spin"]);
        assert!(free.translate("<:unknown:99>").locked.is_empty(), "an emoji we don't know isn't checked");
        let full = library(&[home, away], json!({"premium_type": 2}), here(true));
        assert!(full.translate(":far: :spin:").locked.is_empty());
    }

    /// The client's parser (`emoji` rule, 451909) looks a typed `:name:` up
    /// among the emoji we can see, whoever may send them, and only a role we
    /// lack takes an emoji out of that list. `invalidEmojis` only collects
    /// the Nitro-locked ones for the notice: the content keeps the markup.
    #[test]
    fn a_typed_name_of_an_emoji_we_may_not_send_is_written_as_the_client_does() {
        let home = guild(
            "1",
            &[],
            vec![
                custom("9", "zlost", json!({"available": false})),
                custom("8", "zclub", json!({"roles": ["40"]})),
                custom("7", "zspin", json!({"animated": true})),
            ],
        );
        let away = guild("2", &[], vec![custom("10", "zfar", json!({}))]);
        let guilds = [home, away];
        let typed = ":zlost: :zclub: :zspin: :zfar:";

        // No Nitro: the other server's and the animated one are locked.
        let free = library(&guilds, json!({}), here(true)).translate(typed);
        assert_eq!(free.text, "<:zlost:9> :zclub: <a:zspin:7> <:zfar:10>");
        let locked: Vec<&str> = free.locked.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(locked, ["zspin", "zfar"], "only Nitro makes an emoji invalid");

        // Use External Emojis missing: written out, and nothing to tell.
        let nitro = json!({"premium_type": 2});
        let no_permission = library(&guilds, nitro.clone(), here(false)).translate(typed);
        assert_eq!(no_permission.text, "<:zlost:9> :zclub: <a:zspin:7> <:zfar:10>");
        assert!(no_permission.locked.is_empty());

        // The server lost the emoji's boosts: written out all the same.
        let lost = library(&guilds, nitro, here(true)).translate(":zlost:");
        assert_eq!((lost.text.as_str(), lost.locked.len()), ("<:zlost:9>", 0));

        // A role we lack: not an emoji for us, so the text stays.
        assert!(free.text.contains(":zclub:") && no_permission.text.contains(":zclub:"));
    }

    #[test]
    fn a_sent_message_counts_each_emoji_it_writes_but_those_nitro_locks() {
        let home =
            guild("1", &[], vec![custom("9", "blob", json!({})), custom("8", "spin", json!({"animated": true}))]);
        let free = library(&[home], json!({}), here(true));
        // Custom ones by id, a name for each Unicode one however written, in order, repeats counted.
        let sent = free.translate(":blob: 👍 :smile: <:blob:9> 😄 :slight_smile:");
        assert_eq!(sent.used, ["9", "thumbsup", "smile", "9", "smile", "slight_smile"]);
        assert_eq!(free.translate(":spin: :blob:").used, ["9"], "Nitro locks the animated one");
        // A skin tone is the emoji's own name when written out, and left off a typed name.
        assert_eq!(free.translate("👍🏽").used, ["thumbsup_tone3"]);
        assert_eq!(free.translate(":thumbsup::skin-tone-3: :thumbsup_tone3:").used, ["thumbsup", "thumbsup_tone3"]);
        // Code, links, other markup and what is no emoji count for nothing.
        assert!(free.translate("`😄` :nope: https://x.test/😄 <@5> abc 123 #1 *x*").used.is_empty());
        assert_eq!(free.translate("1️⃣ #️⃣").used, ["one", "hash"]);
    }

    #[test]
    fn a_search_ranks_what_was_used_ahead_by_its_score_over_a_hundred() {
        let home = guild(
            "1",
            &[],
            vec![
                custom("9", "zonk_blob_party", json!({})),
                custom("8", "zonkblob", json!({})),
                custom("7", "zonk", json!({})),
            ],
        );
        let free = library(&[home], json!({}), here(true));
        // `zonk` fits best (whole name: 1 + 4 + 2 + 1 = 8), a word of the others less (4).
        let plain = free.search("zonk", 10, &Scores::new());
        assert_eq!(names(&plain.unlocked), ["zonk", "zonk_blob_party", "zonkblob"]);
        // A score under a hundred changes nothing; 900 makes 4 into 36, over 8.
        let few: Scores = [("8".to_owned(), 90.0)].into();
        assert_eq!(names(&free.search("zonk", 10, &few).unlocked), ["zonk", "zonk_blob_party", "zonkblob"]);
        let many: Scores = [("8".to_owned(), 900.0)].into();
        assert_eq!(names(&free.search("zonk", 10, &many).unlocked)[0], "zonkblob");
        // A Unicode emoji is found by its own first name.
        let smile: Scores = [("smirk".to_owned(), 5000.0)].into();
        assert_eq!(free.search("smi", 3, &smile).unlocked[0].name(), "smirk");
    }

    #[test]
    fn a_reaction_is_counted_under_an_id_or_the_name_of_the_emoji_written_out() {
        use crate::model::Emoji;
        let custom = Emoji { id: Some(Snowflake(9)), name: Some("blob".into()), animated: false };
        assert_eq!(reaction_key(&custom).as_deref(), Some("9"));
        let unicode = |glyph: &str| Emoji { id: None, name: Some(glyph.into()), animated: false };
        assert_eq!(reaction_key(&unicode("👍")).as_deref(), Some("thumbsup"));
        assert_eq!(reaction_key(&unicode("👍🏽")).as_deref(), Some("thumbsup_tone3"), "a tone is part of it");
        assert_eq!(reaction_key(&unicode("not an emoji")), None);
    }

    #[test]
    fn typed_shortcodes_are_discords() {
        let say = |text: &str| library(&[], json!({}), here(true)).translate(text).text;
        assert_eq!(say(":slight_smile: :slightly_smiling_face: :+1:"), "🙂 🙂 👍");
        assert_eq!(say(":thumbsup::skin-tone-2: :thumbsup_tone2: :skin-tone-2:"), "👍🏼 👍🏼 🏼");
        assert_eq!(say(":thumbsup::skin-tone-9:"), ":thumbsup::skin-tone-9:", "tones are 1 to 5");
    }

    #[test]
    fn the_notice_says_what_nitro_would_do() {
        let animated = GuildEmoji {
            animated: true,
            ..GuildEmoji::list(HOME, &json!([custom("9", "a", json!({}))])).unwrap().remove(0)
        };
        let plain = GuildEmoji { animated: false, ..animated.clone() };
        assert!(locked_notice(&[plain.clone(), animated], true).contains("animated"));
        assert!(locked_notice(std::slice::from_ref(&plain), true).contains("can solve all of that"));
        assert!(locked_notice(std::slice::from_ref(&plain), false).contains("Upgrade to Discord Nitro"));
    }
    #[test]
    fn a_name_finds_its_emoji_and_a_pick_is_what_reactions_send() {
        let home = guild("1", &[], vec![custom("9", "smile", json!({"animated": true}))]);
        let away = guild("2", &[], vec![custom("10", "smile", json!({}))]);
        let library = library(&[home, away], json!({"premium_type": 2}), here(true));

        // Unicode names are the client's first, so a server's `smile` is `smile~1`.
        let unicode = library.find("smile").unwrap();
        assert_eq!(crate::model::Emoji::from(&unicode).id, None);
        let first = library.find("smile~1").unwrap();
        let second = library.find("smile~2").unwrap();
        let (first, second) = (crate::model::Emoji::from(&first), crate::model::Emoji::from(&second));
        assert_eq!((first.id, first.name.as_deref(), first.animated), (Some(Snowflake(9)), Some("smile"), true));
        assert_eq!((second.id, second.animated), (Some(Snowflake(10)), false));
        assert!(library.find("nothing_like_this").is_none());

        let fire = library.find("fire").unwrap();
        assert_eq!(crate::model::Emoji::from(&fire).name.as_deref(), Some("🔥"));
    }
}
