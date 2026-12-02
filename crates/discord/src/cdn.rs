//! Build Discord CDN URLs for avatars, guild icons and custom emoji, and
//! sized requests to the media proxy.
//!
//! Pictures are asked for as WebP where the official client asks for it
//! (`canUseWebp`, true in the browser Neucord says it is; decoded by
//! [`crate::webp`]), and as PNG where it asks for PNG. `a_`-prefixed hashes
//! are animated: their URL carries `animated=true`, and without it the CDN
//! sends the first frame. `size` is a power of two in 16..=4096, or another
//! size the client asks for ([`asset_size`]).

const CDN: &str = "https://cdn.discordapp.com";
const CDN_HOST: &str = "cdn.discordapp.com";

/// The query of an avatar, icon or emoji (`size`, then `animated` for what
/// moves, as `T` in 486020 puts them).
fn query(size: u16, animated: bool) -> String {
    if animated { format!("size={size}&animated=true") } else { format!("size={size}") }
}

/// True when the asset hash denotes an animated image.
pub fn is_animated(hash: &str) -> bool {
    hash.starts_with("a_")
}

/// An avatar, animated if its hash says so ([`still`] for its first frame).
pub fn avatar_url(user_id: u64, hash: &str, size: u16) -> String {
    format!("{CDN}/avatars/{user_id}/{hash}.webp?{}", query(size, is_animated(hash)))
}

/// A picture someone set for one server.
pub fn member_avatar_url(guild_id: u64, user_id: u64, hash: &str, size: u16) -> String {
    format!("{CDN}/guilds/{guild_id}/users/{user_id}/avatars/{hash}.webp?{}", query(size, is_animated(hash)))
}

/// A profile banner, still even where animated: the client animates one
/// only for a pointer on it.
pub fn banner_url(user_id: u64, hash: &str, size: u16) -> String {
    format!("{CDN}/banners/{user_id}/{hash}.png?size={size}")
}

pub fn member_banner_url(guild_id: u64, user_id: u64, hash: &str, size: u16) -> String {
    format!("{CDN}/guilds/{guild_id}/users/{user_id}/banners/{hash}.png?size={size}")
}

/// An avatar decoration of the collectibles shop, as a still image.
pub fn decoration_url(sku: &str) -> String {
    format!("{CDN}/media/v1/collectibles-shop/{sku}/static")
}

/// One of the older preset decorations, as a still image.
pub fn decoration_preset_url(asset: &str, size: u16) -> String {
    format!("{CDN}/avatar-decoration-presets/{asset}.png?size={size}&passthrough=false")
}

/// The sizes the client asks the CDN for (the list `kr` in 776231 picks
/// from, anchored by `3072, 4096`).
const SIZES: [u16; 31] = [
    16, 20, 22, 24, 28, 32, 40, 44, 48, 56, 60, 64, 80, 96, 100, 128, 160, 240, 256, 300, 320, 480, 512, 600, 640,
    1024, 1280, 1536, 2048, 3072, 4096,
];

/// The size to ask for an image shown `px` pixels wide: the smallest the
/// client asks for that holds it, or the largest if none does.
pub fn asset_size(px: u32) -> u16 {
    SIZES.iter().copied().find(|&size| u32::from(size) >= px).unwrap_or(SIZES[SIZES.len() - 1])
}

/// The pixels an image shown `logical` pixels wide takes on a screen with
/// `scale` device pixels to a pixel (`window.devicePixelRatio`, fractional on
/// many desktops): rounded up, as the sizes the CDN is asked for are
/// compared with it (`kr` in 776231).
pub fn device_px(logical: u32, scale: f64) -> u32 {
    (f64::from(logical) * scale).ceil() as u32
}

/// The size to ask the CDN for an emoji shown `logical` pixels wide
/// (`getEmojiURL`, 486020: `kr(size * devicePixelRatio)`).
pub fn emoji_size(logical: u32, scale: f64) -> u16 {
    shown_size(logical, scale)
}

/// The size to ask the CDN for an avatar or icon shown `logical` pixels
/// wide: `kr(size * devicePixelRatio)`, which `getUserAvatarURL` and the
/// guild and channel icons compute from the size they are given, the one the
/// avatar or icon is drawn at (`FT` in 778712 is that size).
pub fn shown_size(logical: u32, scale: f64) -> u16 {
    asset_size(device_px(logical, scale))
}

/// The size to ask the media proxy for a sticker shown `logical` pixels
/// wide: the ratio counts up to 2 only, then the size the CDN list holds
/// (`zg` in 378058: `kr(size * min(2, devicePixelRatio))`).
pub fn sticker_size(logical: u32, scale: f64) -> u32 {
    u32::from(asset_size(device_px(logical, scale.min(2.0))))
}

pub fn badge_icon_url(icon: &str) -> String {
    format!("{CDN}/badge-icons/{icon}.png")
}

pub fn guild_icon_url(guild_id: u64, hash: &str, size: u16) -> String {
    format!("{CDN}/icons/{guild_id}/{hash}.webp?{}", query(size, is_animated(hash)))
}

/// The still of a CDN image asked for animated (an avatar, icon or emoji):
/// the same without `animated=true`, which is how the client asks for a
/// picture it doesn't move. Any other URL comes back unchanged.
pub fn still(url: &str) -> String {
    let Some(rest) = url.strip_prefix(CDN) else { return url.to_owned() };
    let Some((path, query)) = rest.split_once('?') else { return url.to_owned() };
    let kept: Vec<&str> = query.split('&').filter(|param| *param != "animated=true").collect();
    format!("{CDN}{path}?{}", kept.join("&"))
}

/// A guild icon without its animation, even for an animated one.
pub fn guild_icon_still_url(guild_id: u64, hash: &str, size: u16) -> String {
    format!("{CDN}/icons/{guild_id}/{hash}.webp?{}", query(size, false))
}

pub fn group_dm_icon_url(channel_id: u64, hash: &str, size: u16) -> String {
    format!("{CDN}/channel-icons/{channel_id}/{hash}.png?size={size}")
}

/// An application's own icon, always a still PNG (486020 `k`/`x`:
/// `canWebP: false`, `canAnimate: false`).
pub fn app_icon_url(app_id: u64, hash: &str, size: u16) -> String {
    format!("{CDN}/app-icons/{app_id}/{hash}.png?size={size}")
}

/// An app's bot user, as far as its picture goes.
#[derive(Clone, Copy, Debug)]
pub struct IconBot<'a> {
    pub id: u64,
    pub avatar: Option<&'a str>,
    pub discriminator: &'a str,
    /// The user's `bot` flag: only a bot gets the bundled pictures.
    pub bot: bool,
}

/// The pictures the client bundles for some bots, by avatar "hash"
/// (`BOT_AVATARS` in 9320).
const BUNDLED_BOT_AVATARS: [&str; 3] = ["clyde", "nitro", "nitro_wumpus"];

/// What a bot's own avatar resolves to (`C` in 486020, still).
enum BotPicture {
    Url(String),
    /// A picture the client bundles: no request, and the chain stops.
    Bundled,
    None,
}

fn bot_picture(bot: IconBot, size: u16) -> BotPicture {
    if bot.bot {
        match bot.avatar {
            Some(hash) if BUNDLED_BOT_AVATARS.contains(&hash) => return BotPicture::Bundled,
            None if bot.discriminator == "0000" => return BotPicture::Bundled,
            _ => {}
        }
    }
    match bot.avatar {
        Some(hash) => BotPicture::Url(still(&avatar_url(bot.id, hash, size))),
        None => BotPicture::None,
    }
}

/// An app's picture, as `getApplicationIconURL` (486020 `x`) picks it: the
/// bot's picture in `member`'s server, then (with `bot_icon_first`) the
/// bot's avatar, then the app icon, then the bot's avatar. `None` is the
/// client's bundled picture (no request), which Neucord draws as a symbolic
/// icon. Every image is a still. `member` is the bot's avatar hash in that
/// server, if it is a member there and has one; the client passes `bot`
/// only where it knows the bot (969508's `P`: a member of the selected
/// server), so callers decide that too. `size` is what the caller asks
/// (`asset_size` of 128 × scale, whatever it draws). An icon that is a
/// `data:` URL (which the client shows as is) is left to the fallback:
/// Neucord loads only network images.
pub fn application_icon(
    app_id: u64,
    icon: Option<&str>,
    bot: Option<IconBot>,
    member: Option<(u64, &str)>,
    bot_icon_first: bool,
    size: u16,
) -> Option<String> {
    if let (Some(bot), Some((guild, hash))) = (bot, member) {
        return Some(still(&member_avatar_url(guild, bot.id, hash, size)));
    }
    let from_bot = |bot| match bot_picture(bot, size) {
        BotPicture::Url(url) => Some(Some(url)),
        BotPicture::Bundled => Some(None),
        BotPicture::None => None,
    };
    if let Some(bot) = bot.filter(|_| bot_icon_first)
        && let Some(picture) = from_bot(bot)
    {
        return picture;
    }
    if let Some(hash) = icon {
        return (!hash.starts_with("data:")).then(|| app_icon_url(app_id, hash, size));
    }
    bot.and_then(from_bot).flatten()
}

/// An emoji, moving if `animated` (`getEmojiURL`, 486020).
pub fn emoji_url(emoji_id: u64, animated: bool, size: u16) -> String {
    format!("{CDN}/emojis/{emoji_id}.webp?{}", query(size, animated))
}

/// How an image of the media proxy is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    /// A picture that doesn't move, or the first frame of one that does:
    /// WebP (`getFormatQuality`, 619517).
    Still,
    /// A picture left moving: a GIF stays a GIF, and anything else says it
    /// moves, as WebP.
    Moving,
}

/// Ask Discord's media proxy for an image as the client's image component
/// does (`getFormatQuality` in 619517 and `AE` in 776231): as WebP when it
/// is a still (lossless when the original is a PNG or AVIF, so a lossy
/// WebP doesn't degrade it), and when it moves left alone if a GIF, else
/// with `animated=true` and as WebP (`Go` and `mp` in 373570, called from
/// `AE`), and scaled down to `size`, so it downloads and decodes at the
/// size it is shown. An AVIF always comes as WebP. Only the proxy converts
/// and resizes, so any other URL comes back unchanged.
pub fn proxy_image(url: &str, size: Option<(u32, u32)>, shown: Shown) -> String {
    let host = url.strip_prefix("https://").and_then(|rest| rest.split(['/', '?']).next()).unwrap_or_default();
    let proxied =
        host == "media.discordapp.net" || (host.starts_with("images-ext-") && host.ends_with(".discordapp.net"));
    if !proxied {
        return url.to_owned();
    }
    let path = url.split(['?', '#']).next().unwrap_or_default().to_ascii_lowercase();
    let avif = path.ends_with(".avif");
    let mut set: Vec<(&str, String)> = Vec::new();
    match shown {
        Shown::Still => {
            set.push(("format", "webp".to_owned()));
            if path.ends_with(".png") || avif {
                set.push(("quality", "lossless".to_owned()));
            }
        }
        // In the order the client sets them.
        Shown::Moving if !path.ends_with(".gif") => {
            set.push(("animated", "true".to_owned()));
            if !path.ends_with(".webp") {
                set.push(("format", "webp".to_owned()));
            }
        }
        Shown::Moving => {}
    }
    if let Some((width, height)) = size {
        set.push(("width", width.to_string()));
        set.push(("height", height.to_string()));
    }
    if set.is_empty() {
        return url.to_owned();
    }
    let set: Vec<(&str, &str)> = set.iter().map(|(name, value)| (*name, value.as_str())).collect();
    with_params(url, &set)
}

/// A link to a file of Discord's own: an attachment of the CDN or the media
/// proxy, or the proxy's `/external/` copy of another site's file (`E` and
/// `v4`, 679164 and 534573).
pub fn is_media(url: &str) -> bool {
    parse(url).is_some_and(|parsed| is_attachment(&parsed) || is_external(&parsed))
}

/// An attachment (`E`, 679164): on a host of the CDN or media proxy, under
/// `/attachments/` or `/ephemeral-attachments/`.
fn is_attachment(url: &Url) -> bool {
    is_cdn_host(&url.host)
        && ["/attachments/", "/ephemeral-attachments/"].iter().any(|prefix| url.path.starts_with(prefix))
}

/// The proxy's copy of another site's file (`v4`, 534573).
fn is_external(url: &Url) -> bool {
    url.host.starts_with("images-ext-") && url.host.ends_with(".discordapp.net") && url.path.starts_with("/external/")
}

/// An image of Discord's media proxy asked to stay animated, as the GIF
/// picker's previews are (`F` in 884037): a WebP or AVIF of the proxy's
/// `/external/` or of an attachment says `animated=true`, and a GIF there
/// is asked for as an animated WebP. Any other URL comes back unchanged.
pub fn animated(url: &str) -> String {
    let Some(parsed) = parse(url) else { return url.to_owned() };
    if !(is_attachment(&parsed) || is_external(&parsed)) {
        return url.to_owned();
    }
    let path = parsed.path.to_ascii_lowercase();
    if path.ends_with(".webp") || path.ends_with(".avif") {
        with_params(url, &[("animated", "true")])
    } else if path.ends_with(".gif") {
        with_params(url, &[("format", "webp"), ("animated", "true")])
    } else {
        url.to_owned()
    }
}

/// The picture a favourite GIF stores (the rewrite inside `wg`, 497685), for
/// a link of Discord's own: a WebP says `animated=true`, and an AVIF or GIF
/// is asked for as an animated WebP, which `animated` does only for a GIF.
pub fn stored_animated(url: &str) -> String {
    let Some(parsed) = parse(url) else { return url.to_owned() };
    let path = parsed.path.to_ascii_lowercase();
    if path.ends_with(".webp") {
        with_params(url, &[("animated", "true")])
    } else if path.ends_with(".avif") || path.ends_with(".gif") {
        with_params(url, &[("format", "webp"), ("animated", "true")])
    } else {
        url.to_owned()
    }
}

/// An attachment's link without the signature that expires (`T` and `w6`,
/// 497685 and 679164): the key a favourite GIF is filed under. Any other
/// link is its own key.
pub fn without_signature(url: &str) -> String {
    let Some(parsed) = parse(url).filter(is_attachment) else { return url.to_owned() };
    let (rest, fragment) = url.split_once('#').map_or((url, None), |(rest, fragment)| (rest, Some(fragment)));
    let base = rest.split_once('?').map_or(rest, |(base, _)| base);
    let kept: Vec<&str> = parsed
        .query
        .split('&')
        .filter(|param| !param.is_empty() && !matches!(param.split('=').next(), Some("ex" | "is" | "hm")))
        .collect();
    let query = if kept.is_empty() { String::new() } else { format!("?{}", kept.join("&")) };
    format!("{base}{query}{}", fragment.map_or(String::new(), |fragment| format!("#{fragment}")))
}

/// Set query parameters on a URL, replacing any it already has by those names.
pub fn with_params(url: &str, set: &[(&str, &str)]) -> String {
    let (base, query) = url.split_once('?').unwrap_or((url, ""));
    let mut params: Vec<String> = query
        .split('&')
        .filter(|p| !p.is_empty() && !set.iter().any(|(name, _)| p.split('=').next() == Some(*name)))
        .map(String::from)
        .collect();
    params.extend(set.iter().map(|(name, value)| format!("{name}={value}")));
    format!("{base}?{}", params.join("&"))
}

/// Whether a link is the CDN's or the media proxy's own (`isDiscordAssetUrl`
/// in 998218). The client counts the GIF providers' hosts too; Neucord
/// never fetches from those, so it doesn't.
pub fn is_asset(url: &str) -> bool {
    parse(url).is_some_and(|url| url.host == CDN_HOST || url.host.ends_with(".discordapp.net"))
}

/// A file's type as the client names it (`U` in 229531): by the content
/// type if it has one of an image or video, else the last bit of the path
/// if that is short enough to be an extension.
pub fn extension(url: &str, content_type: Option<&str>) -> Option<String> {
    let kind = content_type.map(str::to_ascii_lowercase);
    if let Some(kind) = kind.as_deref().filter(|k| k.starts_with("image/") || k.starts_with("video/")) {
        return Some(match kind {
            "image/jpeg" => "jpg".to_owned(),
            "video/quicktime" => "mov".to_owned(),
            other => other.split('/').nth(1).unwrap_or_default().to_owned(),
        });
    }
    let path = parse(url)?.path;
    // `pathname.split(".").pop()`: with no dot, the whole path.
    let last = path.rsplit('.').next().unwrap_or(path);
    (last.len() <= 5).then(|| last.to_ascii_lowercase())
}

/// A link to the file itself, as Open in Browser and the copies take it
/// (`XW` in 803316): the proxy's `media.discordapp.net` is the CDN's
/// `cdn.discordapp.com`, and the size and format asked of the proxy go.
/// A file of no known type gets `format` instead, if one is given. The
/// CDN's own links stay as they are.
pub fn original(url: &str, content_type: Option<&str>, format: Option<&str>) -> String {
    let Some(parsed) = parse(url) else { return url.to_owned() };
    let Some((scheme, rest)) = url.split_once("://") else { return url.to_owned() };
    if parsed.host == CDN_HOST {
        return url.to_owned();
    }
    let (rest, fragment) = rest.split_once('#').map_or((rest, ""), |(rest, fragment)| (rest, fragment));
    let (rest, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (authority, path) = rest.find('/').map_or((rest, ""), |at| rest.split_at(at));
    let authority = if scheme == "https" && authority == "media.discordapp.net" { CDN_HOST } else { authority };
    let mut params: Vec<String> = query
        .split('&')
        .filter(|param| {
            let name = param.split('=').next().unwrap_or_default();
            !param.is_empty() && !["width", "height", "quality", "size", "format"].contains(&name)
        })
        .map(String::from)
        .collect();
    if let Some(format) = format.filter(|_| extension(url, content_type).is_none()) {
        params.push(format!("format={format}"));
    }
    let query = if params.is_empty() { String::new() } else { format!("?{}", params.join("&")) };
    let fragment = if fragment.is_empty() { String::new() } else { format!("#{fragment}") };
    format!("{scheme}://{authority}{path}{query}{fragment}")
}

/// Fit `size` into `max` keeping its aspect ratio, without enlarging (`Uj`
/// in 515718): rounded after each of the two cuts, as the client does.
pub fn fit(size: (u32, u32), max: (u32, u32)) -> (u32, u32) {
    let ((mut width, mut height), (max_width, max_height)) = ((f64::from(size.0), f64::from(size.1)), max);
    let (max_width, max_height) = (f64::from(max_width), f64::from(max_height));
    if width != max_width || height != max_height {
        let by_width = if width > max_width { max_width / width } else { 1.0 };
        width = (width * by_width).round();
        height = (height * by_width).round();
        let by_height = if height > max_height { max_height / height } else { 1.0 };
        width = (width * by_height).round();
        height = (height * by_height).round();
    }
    (width as u32, height as u32)
}

/// How much of its size `size` keeps in `max` (`U8` in 515718).
fn ratio(size: (u32, u32), max: (u32, u32)) -> f64 {
    let (width, height) = (f64::from(size.0), f64::from(size.1));
    let by_width = if width > f64::from(max.0) { f64::from(max.0) / width } else { 1.0 };
    let height = (height * by_width).round();
    let by_height = if height > f64::from(max.1) { f64::from(max.1) / height } else { 1.0 };
    (by_width * by_height).min(1.0)
}

/// The sizes the client's image requests snap to while
/// `2026-07-attachment-image-ladder` is on for the account (`getSrc…` in
/// 776231, over `v7` in 459830): a request for a size between two rungs asks
/// for a rung instead, so the proxy sees few distinct sizes.
#[derive(Clone, Debug, PartialEq)]
pub struct Ladder {
    rungs: Vec<u32>,
    max_upscale: f64,
    min_snap_down_dpr: f64,
}

impl Ladder {
    const RUNGS: [u32; 14] = [128, 192, 256, 320, 384, 512, 640, 768, 1024, 1280, 1536, 2048, 3072, 4096];

    /// The experiment's variant 1 carries its settings as JSON, each one
    /// optional. A config out of range is no config: the client's check
    /// throws, and an experiment that fails to read gives its default
    /// (`E` in 400845), which is no ladder.
    pub fn from_config(config: &str) -> Option<Ladder> {
        let value: serde_json::Value = serde_json::from_str(config).ok()?;
        let number = |key: &str, default: f64, range: std::ops::RangeInclusive<f64>| {
            let n = match value.get(key) {
                None | Some(serde_json::Value::Null) => default,
                Some(n) => n.as_f64()?,
            };
            range.contains(&n).then_some(n)
        };
        let max_upscale = number("maxUpscale", 1.1, 1.0..=1.5)?;
        let min_snap_down_dpr = number("minSnapDownDpr", 2.0, 1.0..=4.0)?;
        let mut rungs: Vec<u32> = match value.get("ladder") {
            None | Some(serde_json::Value::Null) => Self::RUNGS.to_vec(),
            Some(serde_json::Value::Array(rungs)) if (1..=32).contains(&rungs.len()) => rungs
                .iter()
                .map(|rung| rung.as_f64().filter(|n| n.fract() == 0.0 && (16.0..=4096.0).contains(n)).map(|n| n as u32))
                .collect::<Option<_>>()?,
            Some(_) => return None,
        };
        rungs.sort_unstable();
        Some(Ladder { rungs, max_upscale, min_snap_down_dpr })
    }

    /// `v7`: `target` is the size wanted, in device pixels, of an image of
    /// `source` size when it is known.
    fn snap(&self, target: (u32, u32), source: Option<(u32, u32)>, dpr: f64) -> (u32, u32) {
        let (width, height) = target;
        let longest = width.max(height);
        if longest == 0 {
            return target;
        }
        let rung = self.rungs.iter().copied().find(|&r| longest <= r).unwrap_or(self.rungs[self.rungs.len() - 1]);
        let source_fits = |size: u32| source.is_some_and(|(w, h)| w.max(h) <= size);
        // A screen sharp enough to tell takes the rung below, if the image is
        // only a little larger than it.
        let upscale = (dpr >= self.min_snap_down_dpr).then_some(self.max_upscale);
        let mut size = rung;
        if upscale.is_some_and(|up| up > 1.0) && !source_fits(rung) {
            let below = self.rungs.iter().copied().take_while(|&r| r <= longest).last();
            if let (Some(below), Some(up)) = (below, upscale)
                && f64::from(longest) <= f64::from(below) * up
            {
                size = below;
            }
        }
        if let Some(source) = source.filter(|_| source_fits(size)) {
            return source;
        }
        let scale = f64::from(size) / f64::from(longest);
        let (w, h) =
            ((f64::from(width) * scale).round().max(1.0) as u32, (f64::from(height) * scale).round().max(1.0) as u32);
        match source {
            Some((sw, sh)) => (w.min(sw), h.min(sh)),
            None => (w, h),
        }
    }
}

/// What the client asks the proxy for an image of `source` size (when known)
/// shown at `target` device pixels: nothing, when that is the size it has
/// already, else the size to ask for, up to 4096 a side and snapped to the
/// `ladder` if the account has one (`AE` in 776231).
pub fn requested_size(
    target: (u32, u32),
    source: Option<(u32, u32)>,
    ladder: Option<&Ladder>,
    dpr: f64,
) -> Option<(u32, u32)> {
    let target = fit(target, (MAX_SIDE, MAX_SIDE));
    if source == Some(target) {
        return None;
    }
    let asked = ladder.map_or(target, |ladder| ladder.snap(target, source, dpr));
    (source != Some(asked)).then_some(asked)
}

/// The largest side the client asks the proxy for.
const MAX_SIDE: u32 = 4096;

/// An image of the media viewer as the client asks for it (`AE` in 776231,
/// with the ratio `getRatio` in 619517 gives): the proxy's version of
/// `size` scaled down to what fits `fit`, at the screen's `scale`, up to
/// 4096 a side, and only if that is not its size already. The CDN's own
/// links are never sized, nor is anything else but the proxy's.
pub fn modal_url(
    src: &str,
    size: (u32, u32),
    fit_in: (u32, u32),
    scale: f64,
    animated: bool,
    ladder: Option<&Ladder>,
) -> String {
    if parse(src).is_none_or(|url| url.host == CDN_HOST) {
        return src.to_owned();
    }
    let ratio = ratio(size, fit_in);
    let mut shown = size;
    if ratio < 1.0 {
        shown = ((f64::from(size.0) * ratio).round() as u32, (f64::from(size.1) * ratio).round() as u32);
    }
    let scale = scale.max(1.0);
    let target = ((f64::from(shown.0) * scale).round() as u32, (f64::from(shown.1) * scale).round() as u32);
    let mut url = src.to_owned();
    // An animated WebP or AVIF is asked to stay animated.
    let path = parse(src).map(|url| url.path.to_ascii_lowercase()).unwrap_or_default();
    if animated && (path.ends_with(".webp") || path.ends_with(".avif")) {
        url = with_params(&url, &[("animated", "true")]);
    }
    if let Some((width, height)) = requested_size(target, Some(size), ladder, scale) {
        url = with_params(&url, &[("width", &width.to_string()), ("height", &height.to_string())]);
    }
    url
}

/// How long before its `ex` a signed link counts as expired.
const EXPIRY_MARGIN_MS: u64 = 60 * 60 * 1000;

/// The parts of an absolute URL that expiry looks at.
struct Url<'a> {
    host: String,
    path: &'a str,
    query: &'a str,
}

fn parse(url: &str) -> Option<Url<'_>> {
    let (scheme, rest) = url.split_once("://")?;
    if scheme.is_empty() {
        return None;
    }
    let rest = rest.split('#').next()?;
    let (rest, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (authority, path) = rest.find('/').map_or((rest, "/"), |at| rest.split_at(at));
    let host = authority.rsplit('@').next()?.split(':').next()?.to_ascii_lowercase();
    Some(Url { host, path, query })
}

/// A host of Discord's CDN or media proxy: the host itself, a subdomain of
/// it, or a sibling that takes the first label as a prefix (`cdn-1`).
fn is_cdn_host(host: &str) -> bool {
    ["cdn.discordapp.com", "media.discordapp.net"].iter().any(|base| {
        if host == *base || host.strip_suffix(base).is_some_and(|rest| rest.ends_with('.')) {
            return true;
        }
        let (Some((base_label, base_rest)), Some((label, rest))) = (base.split_once('.'), host.split_once('.')) else {
            return false;
        };
        rest == base_rest && label.strip_prefix(base_label).is_some_and(|dash| dash.len() > 1 && dash.starts_with('-'))
    })
}

/// A signed link's `ex`, in seconds since the epoch, read as `parseInt(.., 16)`
/// does: up to the first character that isn't a digit.
fn expires(query: &str) -> Option<u64> {
    let value = query.split('&').find_map(|param| param.strip_prefix("ex="))?;
    let digits = value.len() - value.trim_start_matches(|c: char| c.is_ascii_hexdigit()).len();
    u64::from_str_radix(&value[..digits], 16).ok()
}

fn ends_within_margin(url: &Url, now_ms: u64) -> bool {
    expires(url.query).is_none_or(|ex| ex.saturating_mul(1000) <= now_ms + EXPIRY_MARGIN_MS)
}

fn attachment_expired(url: &str, now_ms: u64) -> bool {
    parse(url).is_some_and(|url| ends_within_margin(&url, now_ms))
}

/// Media of the CDN that is signed, or is an attachment and so should be.
fn media_expired(media: Option<&crate::embed::EmbedMedia>, now_ms: u64) -> bool {
    let Some(url) = media.and_then(|media| media.url.as_deref()).and_then(parse) else { return false };
    let signed = url.query.split('&').any(|param| param.starts_with("ex="));
    let attachment = ["/attachments/", "/ephemeral-attachments/"].iter().any(|prefix| url.path.starts_with(prefix));
    is_cdn_host(&url.host)
        && !url.path.starts_with("/external/")
        && (signed || attachment)
        && ends_within_margin(&url, now_ms)
}

/// Whether the client throws away a channel holding this message instead of
/// showing it: a link in it has expired, or is within an hour of it
/// (`$r` in 679164). Attachments are judged by their signature alone, embeds
/// by it only on Discord's own hosts. Embeds sharing a `url` are one in the
/// client, which keeps the first one's video and every one's image.
pub fn links_expired(message: &crate::Message, now_ms: u64) -> bool {
    if message.attachments.iter().any(|attachment| attachment_expired(&attachment.url, now_ms)) {
        return true;
    }
    let mut seen = Vec::new();
    message.embeds.iter().any(|embed| {
        let first = embed.url.as_ref().is_none_or(|url| {
            let first = !seen.contains(&url);
            seen.push(url);
            first
        });
        let (image, video) = embed.client_media();
        media_expired(image, now_ms) || (first && media_expired(video, now_ms))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn avatars_and_icons_are_asked_for_at_the_size_they_are_shown() {
        // A 40 px avatar: 40 at ratio 1, then the list's 60 at 1.25, 80 at 2; a 32 px icon at 1.5 is 48.
        assert_eq!(
            [shown_size(40, 1.0), shown_size(40, 1.25), shown_size(40, 2.0), shown_size(32, 1.5)],
            [40, 56, 80, 48]
        );
    }

    #[test]
    fn stickers_count_the_pixel_ratio_up_to_two() {
        assert_eq!([sticker_size(160, 1.0), sticker_size(160, 1.5), sticker_size(160, 2.0)], [160, 240, 320]);
        assert_eq!([sticker_size(160, 3.0), sticker_size(80, 1.25), sticker_size(40, 1.0)], [320, 100, 40]);
    }

    #[test]
    fn sizes_follow_the_screens_real_pixel_ratio() {
        assert_eq!([device_px(22, 1.0), device_px(22, 1.25), device_px(22, 1.5), device_px(22, 2.0)], [22, 28, 33, 44]);
        // The emoji the client asks for are the sizes of its list, not powers of two.
        assert_eq!(
            [emoji_size(22, 1.0), emoji_size(22, 1.5), emoji_size(22, 2.0), emoji_size(48, 1.0)],
            [22, 40, 44, 48]
        );
        // A ratio of 1.75 is not "at least 2": the ladder doesn't take the rung below.
        let ladder = Ladder::from_config(r#"{"maxUpscale":1.1}"#).unwrap();
        assert_eq!(ladder.snap((330, 200), Some((4000, 3000)), 1.75), (384, 233));
        assert_eq!(ladder.snap((330, 200), Some((4000, 3000)), 2.0), (320, 194));
    }

    #[test]
    fn previews_of_the_media_proxy_are_asked_to_animate() {
        let external = "https://images-ext-1.discordapp.net/external/x/https/example.test/a";
        assert_eq!(animated(&format!("{external}.webp")), format!("{external}.webp?animated=true"));
        assert_eq!(animated(&format!("{external}.gif?a=b")), format!("{external}.gif?a=b&format=webp&animated=true"));
        let attachment = "https://cdn.discordapp.com/attachments/1/2/a.avif?ex=1";
        assert_eq!(animated(attachment), format!("{attachment}&animated=true"));
        // Neither a still, nor another host, nor another path of the proxy.
        assert_eq!(
            animated("https://images-ext-1.discordapp.net/external/x/a.png"),
            "https://images-ext-1.discordapp.net/external/x/a.png"
        );
        assert_eq!(animated("https://static.example.test/a.webp"), "https://static.example.test/a.webp");
        assert_eq!(
            animated("https://cdn.discordapp.com/avatars/1/a.webp"),
            "https://cdn.discordapp.com/avatars/1/a.webp"
        );
    }

    #[test]
    fn a_favourite_gif_stores_a_webp_where_an_avif_is_only_kept_animated() {
        let external = "https://images-ext-1.discordapp.net/external/x/https/example.test/a";
        assert_eq!(stored_animated(&format!("{external}.avif")), format!("{external}.avif?format=webp&animated=true"));
        assert_eq!(animated(&format!("{external}.avif")), format!("{external}.avif?animated=true"));
        assert_eq!(stored_animated(&format!("{external}.webp")), format!("{external}.webp?animated=true"));
        assert_eq!(stored_animated(&format!("{external}.png")), format!("{external}.png"));
    }

    #[test]
    fn a_link_is_discords_media_on_the_proxy_externally_and_on_the_cdn_for_attachments() {
        assert!(is_media("https://images-ext-2.discordapp.net/external/x/a.gif"));
        assert!(is_media("https://cdn.discordapp.com/attachments/1/2/a.gif?ex=1"));
        assert!(is_media("https://media.discordapp.net/ephemeral-attachments/1/2/a.gif"));
        assert!(!is_media("https://images-ext-1.discordapp.net/a.gif"));
        assert!(!is_media("https://cdn.discordapp.com/avatars/1/a.gif"));
        assert!(!is_media("//cdn.discordapp.com/attachments/1/2/a.gif"), "no scheme, no host");
        assert!(!is_media("https://example.test/attachments/1/2/a.gif"));
    }

    #[test]
    fn an_attachments_signature_is_dropped_and_nothing_else_is() {
        let base = "https://cdn.discordapp.com/attachments/1/2/a.gif";
        assert_eq!(without_signature(&format!("{base}?ex=65a0&is=6590&hm=ab&")), base);
        assert_eq!(
            without_signature(&format!("{base}?ex=65a0&format=webp&is=6590&hm=ab#t")),
            format!("{base}?format=webp#t")
        );
        assert_eq!(without_signature(base), base);
        // Only attachments are signed: anything else is its own key.
        let external = "https://images-ext-1.discordapp.net/external/x/a.gif?ex=1";
        assert_eq!(without_signature(external), external);
        assert_eq!(without_signature("https://tenor.com/view/x?ex=1"), "https://tenor.com/view/x?ex=1");
    }

    #[test]
    fn static_avatar() {
        assert_eq!(avatar_url(5, "abcdef", 64), "https://cdn.discordapp.com/avatars/5/abcdef.webp?size=64");
    }

    #[test]
    fn animated_avatar_asks_for_the_animation() {
        assert!(avatar_url(5, "a_1234", 64).ends_with("a_1234.webp?size=64&animated=true"));
        assert!(is_animated("a_1234"));
        assert!(!is_animated("plain"));
    }

    #[test]
    fn the_still_of_an_animation_is_the_same_without_asking_it_to_move() {
        assert_eq!(still(&avatar_url(5, "a_1234", 64)), "https://cdn.discordapp.com/avatars/5/a_1234.webp?size=64");
        assert_eq!(still(&emoji_url(7, true, 48)), "https://cdn.discordapp.com/emojis/7.webp?size=48");
        assert_eq!(
            still(&member_avatar_url(9, 5, "a_x", 64)),
            "https://cdn.discordapp.com/guilds/9/users/5/avatars/a_x.webp?size=64"
        );
        let plain = avatar_url(5, "b", 64);
        assert_eq!(still(&plain), plain);
        let elsewhere = "https://example.com/a.webp?size=64&animated=true";
        assert_eq!(still(elsewhere), elsewhere, "only the CDN answers to it");
    }

    #[test]
    fn profile_pictures() {
        assert_eq!(
            member_avatar_url(9, 5, "a_x", 64),
            "https://cdn.discordapp.com/guilds/9/users/5/avatars/a_x.webp?size=64&animated=true"
        );
        assert_eq!(banner_url(5, "a_b", 600), "https://cdn.discordapp.com/banners/5/a_b.png?size=600");
        assert_eq!(
            member_banner_url(9, 5, "b", 600),
            "https://cdn.discordapp.com/guilds/9/users/5/banners/b.png?size=600"
        );
        assert_eq!(decoration_url("5"), "https://cdn.discordapp.com/media/v1/collectibles-shop/5/static");
        assert_eq!(
            decoration_preset_url("a_x", 128),
            "https://cdn.discordapp.com/avatar-decoration-presets/a_x.png?size=128&passthrough=false"
        );
        assert_eq!(badge_icon_url("i"), "https://cdn.discordapp.com/badge-icons/i.png");
    }

    #[test]
    fn asset_size_is_the_clients_next_size_up() {
        // The popout's banner is 300 wide, the panel's 340, on a screen of scale 1 and 2.
        assert_eq!([300, 340, 600, 680].map(asset_size), [300, 480, 600, 1024]);
        assert_eq!([1, 16, 17].map(asset_size), [16, 16, 20]);
        assert_eq!(asset_size(5000), 4096);
    }

    #[test]
    fn icon_and_emoji() {
        assert_eq!(guild_icon_url(9, "ic", 48), "https://cdn.discordapp.com/icons/9/ic.webp?size=48");
        assert_eq!(guild_icon_url(9, "a_ic", 48), "https://cdn.discordapp.com/icons/9/a_ic.webp?size=48&animated=true");
        assert_eq!(guild_icon_still_url(9, "a_ic", 32), "https://cdn.discordapp.com/icons/9/a_ic.webp?size=32");
        assert_eq!(emoji_url(42, false, 48), "https://cdn.discordapp.com/emojis/42.webp?size=48");
        assert_eq!(emoji_url(42, true, 48), "https://cdn.discordapp.com/emojis/42.webp?size=48&animated=true");
    }

    #[test]
    fn what_the_client_asks_as_png_stays_png() {
        // Banners move only for a pointer on them, group icons and apps' own icons never.
        assert_eq!(group_dm_icon_url(3, "g", 64), "https://cdn.discordapp.com/channel-icons/3/g.png?size=64");
        assert_eq!(app_icon_url(3, "i", 64), "https://cdn.discordapp.com/app-icons/3/i.png?size=64");
    }

    #[test]
    fn proxy_requests_carry_the_shown_size() {
        let at = |url, size| proxy_image(url, size, Shown::Moving);
        assert_eq!(
            at("https://images-ext-1.discordapp.net/external/abc/https/e.com/a.gif", Some((400, 300))),
            "https://images-ext-1.discordapp.net/external/abc/https/e.com/a.gif?width=400&height=300"
        );
        // Signed attachment URLs keep their signature; an old size is replaced.
        assert_eq!(
            at("https://media.discordapp.net/attachments/1/2/a.gif?ex=1&hm=2&width=9", Some((80, 60))),
            "https://media.discordapp.net/attachments/1/2/a.gif?ex=1&hm=2&width=80&height=60"
        );
        assert_eq!(
            proxy_image("https://cdn.discordapp.com/avatars/5/a.png?size=64", Some((1, 1)), Shown::Still),
            "https://cdn.discordapp.com/avatars/5/a.png?size=64"
        );
        assert_eq!(
            proxy_image("https://evil.com/images-ext-1.discordapp.net", Some((1, 1)), Shown::Still),
            "https://evil.com/images-ext-1.discordapp.net"
        );
    }

    #[test]
    fn a_still_is_asked_for_as_webp_and_lossless_from_a_png_or_avif() {
        let still = |url| proxy_image(url, Some((400, 300)), Shown::Still);
        assert_eq!(
            still("https://media.discordapp.net/attachments/1/2/a.jpg?ex=1&hm=2"),
            "https://media.discordapp.net/attachments/1/2/a.jpg?ex=1&hm=2&format=webp&width=400&height=300"
        );
        assert_eq!(
            still("https://media.discordapp.net/attachments/1/2/a.PNG?ex=1"),
            "https://media.discordapp.net/attachments/1/2/a.PNG?ex=1&format=webp&quality=lossless&width=400&height=300"
        );
        assert_eq!(
            still("https://images-ext-1.discordapp.net/external/k/https/e.com/a.avif"),
            "https://images-ext-1.discordapp.net/external/k/https/e.com/a.avif?format=webp&quality=lossless&width=400&height=300"
        );
        // The first frame of a GIF is lossy WebP, as the client's frozen image is.
        assert_eq!(
            still("https://media.discordapp.net/attachments/1/2/a.gif"),
            "https://media.discordapp.net/attachments/1/2/a.gif?format=webp&width=400&height=300"
        );
        // Still asked for in WebP without a size when the picture is that size already.
        assert_eq!(
            proxy_image("https://media.discordapp.net/attachments/1/2/a.png", None, Shown::Still),
            "https://media.discordapp.net/attachments/1/2/a.png?format=webp&quality=lossless"
        );
        assert_eq!(
            still("https://media.discordapp.net/attachments/1/2/a.png?format=png&width=9"),
            "https://media.discordapp.net/attachments/1/2/a.png?format=webp&quality=lossless&width=400&height=300",
            "what was asked before is replaced"
        );
    }

    #[test]
    fn a_moving_picture_is_left_as_it_is_and_a_flagged_webp_says_it_moves() {
        let moving = |url, size| proxy_image(url, size, Shown::Moving);
        assert_eq!(
            moving("https://media.discordapp.net/attachments/1/2/a.gif?ex=1", Some((80, 60))),
            "https://media.discordapp.net/attachments/1/2/a.gif?ex=1&width=80&height=60"
        );
        assert_eq!(
            moving("https://media.discordapp.net/attachments/1/2/a.webp?ex=1", Some((80, 60))),
            "https://media.discordapp.net/attachments/1/2/a.webp?ex=1&animated=true&width=80&height=60"
        );
        assert_eq!(
            moving("https://media.discordapp.net/attachments/1/2/a.avif", Some((80, 60))),
            "https://media.discordapp.net/attachments/1/2/a.avif?animated=true&format=webp&width=80&height=60",
            "an AVIF is always WebP"
        );
        assert_eq!(
            moving("https://media.discordapp.net/attachments/1/2/a.png", Some((80, 60))),
            "https://media.discordapp.net/attachments/1/2/a.png?animated=true&format=webp&width=80&height=60",
            "a flagged PNG moves, as WebP"
        );
        let gif = "https://media.discordapp.net/attachments/1/2/a.gif?ex=1";
        assert_eq!(moving(gif, None), gif, "nothing to ask: no `?` added");
    }

    fn message(attachments: &[&str], embeds: serde_json::Value) -> crate::Message {
        let attachments: Vec<_> = attachments
            .iter()
            .enumerate()
            .map(|(id, url)| serde_json::json!({"id": id.to_string(), "filename": "a.png", "url": url}))
            .collect();
        serde_json::from_value(serde_json::json!({
            "id": "9", "channel_id": "1", "author": {"id": "5", "username": "a"}, "content": "",
            "timestamp": "2026-10-26T00:00:00+00:00", "attachments": attachments, "embeds": embeds
        }))
        .unwrap()
    }

    // 0x10000 seconds, which is 65536000 ms, and the hour the client allows.
    const NOW: u64 = 65_536_000 - EXPIRY_MARGIN_MS - 1;

    #[test]
    fn an_attachment_link_expires_an_hour_early() {
        let live =
            message(&["https://cdn.discordapp.com/attachments/1/2/a.png?ex=10000&is=1&hm=2"], serde_json::json!([]));
        assert!(!links_expired(&live, NOW));
        assert!(links_expired(&live, NOW + 1), "within the hour of its `ex`");
    }

    #[test]
    fn an_attachment_without_a_usable_signature_has_expired() {
        let url = |url| message(&[url], serde_json::json!([]));
        assert!(links_expired(&url("https://cdn.discordapp.com/attachments/1/2/a.png"), 0), "no `ex`");
        assert!(links_expired(&url("https://cdn.discordapp.com/attachments/1/2/a.png?ex=zz"), 0), "NaN");
        assert!(!links_expired(&url("https://cdn.discordapp.com/attachments/1/2/a.png?ex=ffffffff"), 0));
        assert!(!links_expired(&url("not a url"), 0), "the client can't parse it either");
    }

    #[test]
    fn a_signature_reads_up_to_the_first_non_digit() {
        // `parseInt("ffffffffzz", 16)`.
        let m = message(&["https://cdn.discordapp.com/attachments/1/2/a.png?ex=ffffffffzz"], serde_json::json!([]));
        assert!(!links_expired(&m, 0));
    }

    fn image(url: &str) -> serde_json::Value {
        serde_json::json!({"type": "rich", "url": "https://e.com/p", "image": {"url": url, "width": 8, "height": 8}})
    }

    #[test]
    fn an_embed_expires_only_on_discords_hosts() {
        let m = |url| message(&[], serde_json::json!([image(url)]));
        assert!(links_expired(&m("https://media.discordapp.net/attachments/1/2/a.png?ex=1"), 2_000));
        assert!(links_expired(&m("https://cdn.discordapp.com/attachments/1/2/a.png"), 0), "an attachment is signed");
        assert!(
            !links_expired(&m("https://cdn.discordapp.com/avatars/5/a.png"), 0),
            "neither signed nor an attachment"
        );
        assert!(!links_expired(&m("https://example.com/attachments/1/2/a.png?ex=1"), 2_000), "someone else's host");
        assert!(
            !links_expired(&m("https://media.discordapp.net/external/x/a.png?ex=1"), 2_000),
            "proxied from elsewhere"
        );
        assert!(
            links_expired(&m("https://media-2.discordapp.net/attachments/1/2/a.png?ex=1"), 2_000),
            "a sibling host"
        );
        assert!(!links_expired(&m("https://media-.discordapp.net/attachments/1/2/a.png?ex=1"), 2_000));
    }

    #[test]
    fn embeds_of_one_link_keep_the_first_ones_video_and_all_the_images() {
        let video = |url| {
            serde_json::json!({"type": "video", "url": "https://e.com/p", "thumbnail": {"url": "https://e.com/t.png", "width": 8, "height": 8},
                "video": {"url": url, "width": 8, "height": 8}})
        };
        let old = "https://cdn.discordapp.com/attachments/1/2/a.mp4?ex=1";
        let first = message(&[], serde_json::json!([video(old)]));
        assert!(links_expired(&first, 2_000));
        let second = message(&[], serde_json::json!([image("https://e.com/a.png"), video(old)]));
        assert!(!links_expired(&second, 2_000), "merged into the first, which has no video");
        let separate = message(
            &[],
            serde_json::json!([{"type": "video", "url": "https://e.com/q", "video": {"url": old, "width": 8, "height": 8},
                "thumbnail": {"url": "https://e.com/t.png", "width": 8, "height": 8}}]),
        );
        assert!(links_expired(&separate, 2_000));
        let later_image = message(
            &[],
            serde_json::json!([
                image("https://e.com/a.png"),
                image("https://cdn.discordapp.com/attachments/1/2/b.png?ex=1")
            ]),
        );
        assert!(links_expired(&later_image, 2_000));
    }

    #[test]
    fn a_pasted_attachment_link_expires_through_its_thumbnail() {
        // The client takes an image or article embed's picture from its thumbnail
        // (`fK` in 659674), which is where Discord puts it for a pasted link.
        let embed = |kind: &str, size: u32| {
            serde_json::json!([{"type": kind, "url": "https://cdn.discordapp.com/attachments/1/2/a.png?ex=1",
                "thumbnail": {"url": "https://cdn.discordapp.com/attachments/1/2/a.png?ex=1", "width": size, "height": size}}])
        };
        assert!(links_expired(&message(&[], embed("image", 8)), 2_000));
        assert!(links_expired(&message(&[], embed("article", 8)), 2_000));
        assert!(!links_expired(&message(&[], embed("rich", 8)), 2_000), "a small picture of a rich embed, not media");
        assert!(!links_expired(&message(&[], embed("image", 0)), 2_000), "without a size the client drops it");
    }

    #[test]
    fn a_video_needs_its_still_and_isnt_sketchfabs() {
        let old = "https://cdn.discordapp.com/attachments/1/2/a.mp4?ex=1";
        let video = |extra: serde_json::Value| {
            let mut embed = serde_json::json!({"type": "video", "url": "https://e.com/p", "video": {"url": old, "width": 8, "height": 8}});
            embed.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            message(&[], serde_json::json!([embed]))
        };
        let still = serde_json::json!({"thumbnail": {"url": "https://e.com/t.png", "width": 8, "height": 8}});
        assert!(!links_expired(&video(serde_json::json!({})), 2_000), "no still, no video");
        assert!(links_expired(&video(still.clone()), 2_000));
        let sketchfab = serde_json::json!({"thumbnail": still["thumbnail"], "provider": {"name": "Sketchfab"}});
        assert!(!links_expired(&video(sketchfab), 2_000), "never shown");
    }

    #[test]
    fn the_original_of_a_proxied_file_is_the_cdns() {
        let proxied =
            "https://media.discordapp.net/attachments/1/2/a.png?ex=1&width=100&height=50&format=webp&quality=lossless";
        assert_eq!(original(proxied, None, None), "https://cdn.discordapp.com/attachments/1/2/a.png?ex=1");
        // The CDN's own links are untouched, size parameters and all.
        let cdn = "https://cdn.discordapp.com/attachments/1/2/a.png?ex=1&width=3";
        assert_eq!(original(cdn, None, Some("png")), cdn);
        // Other hosts keep theirs; a file of no known type is asked as `format`.
        let external = "https://images-ext-1.discordapp.net/external/x/https/e.test/a?width=1&height=1#top";
        assert_eq!(original(external, None, None), "https://images-ext-1.discordapp.net/external/x/https/e.test/a#top");
        assert_eq!(original("https://e.test/video", None, Some("png")), "https://e.test/video?format=png");
        assert_eq!(original("https://e.test/video", Some("image/gif"), Some("png")), "https://e.test/video");
        assert_eq!(
            original("https://media.discordapp.net:8443/a.png", None, None),
            "https://media.discordapp.net:8443/a.png"
        );
    }

    #[test]
    fn a_files_type_is_its_content_type_then_its_extension() {
        assert_eq!(extension("https://e.test/a.PNG?x=1", None).as_deref(), Some("png"));
        assert_eq!(extension("https://e.test/a.png", Some("image/jpeg")).as_deref(), Some("jpg"));
        assert_eq!(extension("https://e.test/a.png", Some("video/quicktime")).as_deref(), Some("mov"));
        assert_eq!(extension("https://e.test/a.png", Some("text/plain")).as_deref(), Some("png"));
        assert_eq!(extension("https://e.test/a/file.longext", None), None);
        assert_eq!(extension("https://e.test/a/file", None), None);
    }

    #[test]
    fn only_discords_own_hosts_are_assets() {
        assert!(is_asset("https://cdn.discordapp.com/a.png"));
        assert!(is_asset("https://media.discordapp.net/a.png"));
        assert!(is_asset("https://images-ext-2.discordapp.net/external/x"));
        assert!(!is_asset("https://media.tenor.com/a.gif"));
        assert!(!is_asset("https://discordapp.net.evil.test/a.png"));
        assert!(!is_asset("https://notdiscordapp.com/a.png"));
    }

    #[test]
    fn fitting_rounds_after_each_cut() {
        assert_eq!(fit((4000, 2000), (1000, 1000)), (1000, 500));
        assert_eq!(fit((2000, 4000), (1000, 1000)), (500, 1000));
        assert_eq!(fit((300, 200), (1000, 1000)), (300, 200), "never enlarged");
        assert_eq!(fit((1001, 7), (1000, 1000)), (1000, 7));
        assert_eq!(fit((10, 4000), (100, 100)), (0, 100), "a sliver rounds away");
    }

    #[test]
    fn the_viewer_asks_the_proxy_for_the_size_it_shows() {
        let proxy = "https://media.discordapp.net/attachments/1/2/a.png?ex=1&is=2&hm=3&";
        // Shown at 1000x500 of 4000x2000 on a screen at twice the scale.
        assert_eq!(
            modal_url(proxy, (4000, 2000), (1000, 500), 2.0, false, None),
            "https://media.discordapp.net/attachments/1/2/a.png?ex=1&is=2&hm=3&width=2000&height=1000"
        );
        // At its own size the proxy is not asked to resize.
        assert_eq!(modal_url(proxy, (1000, 500), (1000, 500), 1.0, false, None), proxy);
        // Never above 4096 a side.
        let huge = modal_url(proxy, (9000, 4500), (9000, 4500), 1.0, false, None);
        assert!(huge.ends_with("width=4096&height=2048"), "{huge}");
        // The CDN's own links, and anything not a link, are loaded as they are.
        let cdn = "https://cdn.discordapp.com/attachments/1/2/a.png?ex=1";
        assert_eq!(modal_url(cdn, (4000, 2000), (1000, 500), 2.0, false, None), cdn);
        // An animated WebP stays animated.
        let webp = "https://media.discordapp.net/attachments/1/2/a.webp?ex=1";
        assert_eq!(modal_url(webp, (10, 10), (10, 10), 1.0, true, None), format!("{webp}&animated=true"));
        assert_eq!(modal_url(webp, (10, 10), (10, 10), 1.0, false, None), webp);
    }

    /// `v7` (459830) run on these inputs gave these sizes.
    #[test]
    fn the_ladder_snaps_sizes_as_the_clients_does() {
        let ladder = Ladder::from_config("{}").unwrap();
        let snap = |target, source, dpr| ladder.snap(target, source, dpr);
        // dpr 2 can take the rung below (1.1 above it at most) ...
        assert_eq!(snap((300, 200), Some((4000, 3000)), 2.0), (320, 213));
        assert_eq!(snap((330, 200), Some((4000, 3000)), 2.0), (320, 194));
        assert_eq!(snap((340, 200), Some((4000, 3000)), 2.0), (320, 188));
        // ... and dpr 1 never does.
        assert_eq!(snap((330, 200), Some((4000, 3000)), 1.0), (384, 233));
        // An image smaller than its rung is asked for whole.
        assert_eq!(snap((500, 500), Some((400, 300)), 2.0), (400, 300));
        assert_eq!(snap((100, 60), Some((90, 50)), 2.0), (90, 50));
        // Unknown size: the rung below, up to the last rung.
        assert_eq!(snap((5000, 100), None, 2.0), (4096, 82));
        assert_eq!(snap((700, 350), None, 2.0), (640, 320));
        assert_eq!(snap((0, 0), Some((10, 10)), 2.0), (0, 0));
        assert_eq!(snap((1000, 563), Some((1920, 1080)), 2.0), (1024, 577));
        // A ladder of its own.
        let own = Ladder::from_config(r#"{"ladder":[2000,100,1000],"maxUpscale":1.4}"#).unwrap();
        assert_eq!(own.snap((1000, 563), Some((1920, 1080)), 2.0), (1000, 563));
        let tiny = Ladder::from_config(r#"{"ladder":[32,16]}"#).unwrap();
        assert_eq!(tiny.snap((1, 1), Some((1920, 1080)), 2.0), (16, 16));
        assert_eq!(tiny.snap((5000, 5000), Some((6000, 6000)), 2.0), (32, 32));
    }

    #[test]
    fn a_ladder_config_out_of_range_is_no_ladder() {
        assert!(Ladder::from_config(r#"{"maxUpscale":1.5,"minSnapDownDpr":4}"#).is_some());
        for bad in [
            "not json",
            r#"{"maxUpscale":0.9}"#,
            r#"{"maxUpscale":1.6}"#,
            r#"{"minSnapDownDpr":0.5}"#,
            r#"{"minSnapDownDpr":"2"}"#,
            r#"{"ladder":[]}"#,
            r#"{"ladder":[15]}"#,
            r#"{"ladder":[4097]}"#,
            r#"{"ladder":[100.5]}"#,
            r#"{"ladder":"128"}"#,
        ] {
            assert_eq!(Ladder::from_config(bad), None, "{bad}");
        }
        let thirty_three = format!("{{\"ladder\":{:?}}}", (0..33).map(|n| 16 + n).collect::<Vec<u32>>());
        assert_eq!(Ladder::from_config(&thirty_three), None, "at most 32 rungs");
        assert_eq!(Ladder::from_config(r#"{"ladder":[128.0, 16]}"#).map(|l| l.rungs), Some(vec![16, 128]));
    }

    #[test]
    fn an_app_picture_follows_the_clients_chain() {
        let bot = IconBot { id: 9, avatar: Some("b1"), discriminator: "4242", bot: true };
        let bare = IconBot { avatar: None, ..bot };
        let app = |icon, bot, member, first| application_icon(8, icon, bot, member, first, 128);
        // The bot's picture in the server comes first, a still even when animated.
        assert_eq!(
            app(Some("i1"), Some(bot), Some((5, "a_m1")), true).as_deref(),
            Some("https://cdn.discordapp.com/guilds/5/users/9/avatars/a_m1.webp?size=128")
        );
        // Then its avatar, before the app icon only when asked.
        assert_eq!(
            app(Some("i1"), Some(IconBot { avatar: Some("a_b1"), ..bot }), None, true).as_deref(),
            Some("https://cdn.discordapp.com/avatars/9/a_b1.webp?size=128")
        );
        assert_eq!(
            app(Some("i1"), Some(bot), None, false).as_deref(),
            Some("https://cdn.discordapp.com/app-icons/8/i1.png?size=128")
        );
        // A bot with no avatar gives way to the app icon.
        let bare_discriminated = IconBot { discriminator: "4242", ..bare };
        assert_eq!(
            app(Some("i1"), Some(bare_discriminated), None, true).as_deref(),
            Some("https://cdn.discordapp.com/app-icons/8/i1.png?size=128")
        );
        // No app icon: the bot's avatar after all, else the bundled picture.
        assert_eq!(
            app(None, Some(bot), None, false).as_deref(),
            Some("https://cdn.discordapp.com/avatars/9/b1.webp?size=128")
        );
        assert_eq!(app(None, Some(bare_discriminated), None, true), None);
        assert_eq!(app(None, None, None, true), None);
        // A member without a bot to name is no member (the client needs `bot.id`).
        assert_eq!(
            app(Some("i1"), None, Some((5, "m1")), true).as_deref(),
            Some("https://cdn.discordapp.com/app-icons/8/i1.png?size=128")
        );
    }

    #[test]
    fn a_bundled_bot_picture_stops_the_chain_before_the_app_icon() {
        let app = |bot| application_icon(8, Some("i1"), Some(bot), None, true, 128);
        let bot = IconBot { id: 9, avatar: None, discriminator: "0000", bot: true };
        assert_eq!(app(bot), None);
        assert_eq!(app(IconBot { avatar: Some("clyde"), discriminator: "1", ..bot }), None);
        // Only a bot gets them: a user with that hash is fetched as any avatar.
        assert_eq!(
            app(IconBot { avatar: Some("clyde"), bot: false, ..bot }).as_deref(),
            Some("https://cdn.discordapp.com/avatars/9/clyde.webp?size=128")
        );
        assert_eq!(
            app(IconBot { bot: false, ..bot }).as_deref(),
            Some("https://cdn.discordapp.com/app-icons/8/i1.png?size=128")
        );
        // An icon that is already a picture is left to the fallback.
        assert_eq!(application_icon(8, Some("data:image/png;base64,AA"), None, None, true, 128), None);
    }

    #[test]
    fn no_size_is_asked_for_an_image_at_its_own() {
        assert_eq!(requested_size((400, 300), Some((400, 300)), None, 1.0), None);
        assert_eq!(requested_size((200, 150), Some((400, 300)), None, 1.0), Some((200, 150)));
        assert_eq!(requested_size((200, 150), None, None, 1.0), Some((200, 150)));
        assert_eq!(requested_size((9000, 4500), None, None, 1.0), Some((4096, 2048)));
        let ladder = Ladder::from_config("{}").unwrap();
        // The ladder may land on the image's own size: nothing to ask for.
        assert_eq!(requested_size((500, 500), Some((400, 300)), Some(&ladder), 2.0), None);
        assert_eq!(requested_size((300, 200), Some((4000, 3000)), Some(&ladder), 2.0), Some((320, 213)));
        // The viewer names it all the same.
        let proxy = "https://media.discordapp.net/attachments/1/2/a.png?ex=1";
        assert_eq!(
            modal_url(proxy, (4000, 3000), (330, 248), 2.0, false, Some(&ladder)),
            format!("{proxy}&width=640&height=481")
        );
    }
}
