// Films & series pictures (docs/plans/native-films.md, F3). Each one is asked for at the size it is drawn (Jellyfin's fillWidth/fillHeight,
// TMDB's w185…w1280, the w/h of Ciné Pierro's image route), fetched and decoded on a worker thread, cut to that size there, and only then
// sent to the GPU, on the draw thread, at most one big picture a frame. The GPU copies sit in two pools with their own budget, posters and
// stills (16 MB) and backdrops (two 1280 × 720), each dropping the picture drawn longest ago (pictures.rs). Everything is let go when Lumen
// goes to the background and when the player opens (`let_go_all`): the TV has little memory to spare (docs/plans/native-rewrite.md).
#![allow(dead_code)] // the Films & series screens (U1, U2) use the rest

use crate::draw::Decoded;
use crate::pictures::Pictures;
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

pub const POSTER_BUDGET_BYTES: usize = 16 * 1024 * 1024;
pub const BACKDROP_W: u32 = 1280;
pub const BACKDROP_H: u32 = 720;
pub const BACKDROP_BUDGET_BYTES: usize = 2 * (BACKDROP_W * BACKDROP_H * 4) as usize;
/// A picture this big or bigger goes to the GPU alone in its frame (a 1280 × 720 upload is 3.7 MB)
const BIG_BYTES: usize = 1024 * 1024;
/// Small pictures sent to the GPU in one frame, at most
const SMALL_BYTES_A_FRAME: usize = 2 * 1024 * 1024;
/// Pictures waiting for the worker; past this, the one asked for longest ago is forgotten (it has scrolled away)
const WAITING_MOST: usize = 48;
/// Asked sizes are rounded up to this, so a poster drawn a pixel wider shares its picture
const SIZE_STEP: u32 = 8;
/// A seek-bar picture is a JPEG of about 10 KB; a file past this is a whole sheet (3200 × 1800, 25 MB decoded), which the TV never decodes
pub const TILE_BYTES_MOST: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// 2:3, cut to fill
    Poster,
    /// 16:9 episode still or landscape card, cut to fill
    Still,
    /// a title's logo, shown whole inside its box
    Logo,
    /// the full-screen picture behind a title, always 1280 × 720, scaled up behind the shade
    Backdrop,
    /// one seek-bar picture over the player's jump pill (lot P4), cut out of its sheet by the server (a plugin's `{sheets}/{n}.jpg?tile=k`):
    /// shown whole inside its box, as a logo; a file bigger than TILE_BYTES_MOST is a whole sheet and is never decoded
    Tile,
}

impl Kind {
    fn fills(self) -> bool {
        !matches!(self, Kind::Logo | Kind::Tile)
    }

    fn name(self) -> &'static str {
        match self {
            Kind::Poster => "poster",
            Kind::Still => "still",
            Kind::Logo => "logo",
            Kind::Backdrop => "backdrop",
            Kind::Tile => "tile",
        }
    }
}

/// The pixel size to ask for a picture drawn `w` × `h` (design pixels, which are the screen's) at `scale` at most (a focused poster grows):
/// rounded up to SIZE_STEP; a backdrop is always 1280 × 720.
pub fn asked_size(kind: Kind, w: f32, h: f32, scale: f32) -> (u32, u32) {
    if kind == Kind::Backdrop {
        return (BACKDROP_W, BACKDROP_H);
    }
    let up = |v: f32| (((v * scale.max(1.0)).ceil() as u32).max(1)).div_ceil(SIZE_STEP) * SIZE_STEP;
    (up(w), up(h))
}

const TMDB_POSTER: [u32; 6] = [92, 154, 185, 342, 500, 780];
const TMDB_LANDSCAPE: [u32; 3] = [300, 780, 1280];
const TMDB_LOGO: [u32; 6] = [45, 92, 154, 185, 300, 500];

/// TMDB's width for a picture `w` wide: the smallest it serves that is not narrower, else its widest
pub fn tmdb_width(kind: Kind, w: u32) -> u32 {
    let widths: &[u32] = match kind {
        Kind::Poster => &TMDB_POSTER,
        Kind::Logo => &TMDB_LOGO,
        Kind::Still | Kind::Backdrop | Kind::Tile => &TMDB_LANDSCAPE,
    };
    widths.iter().copied().find(|&s| s >= w).unwrap_or(widths[widths.len() - 1])
}

fn with_query(url: &str, drop: &[&str], add: &[(&str, String)]) -> String {
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let mut parts: Vec<String> = query.split('&').filter(|p| !p.is_empty()).filter(|p| !drop.iter().any(|d| p.split('=').next().is_some_and(|n| n.eq_ignore_ascii_case(d)))).map(String::from).collect();
    parts.extend(add.iter().map(|(k, v)| format!("{k}={v}")));
    if parts.is_empty() {
        path.to_string()
    } else {
        format!("{path}?{}", parts.join("&"))
    }
}

/// The picture's URL asking for `w` × `h`:
/// - Jellyfin (`…/Items/<id>/Images/<type>…`): fillWidth, fillHeight and quality, in place of any size it had;
/// - TMDB (`…/t/p/<size>/<file>`): the size TMDB serves just above `w`;
/// - Ciné Pierro's image route (`…/api/tv/v1/img/…`): w and h;
/// - anything else (a file, another server) as it is: the worker cuts it to size before the GPU sees it.
pub fn sized_url(url: &str, kind: Kind, w: u32, h: u32) -> String {
    let lower = url.to_ascii_lowercase();
    if let Some(at) = lower.find("/t/p/") {
        let size_from = at + "/t/p/".len();
        if let Some(size_len) = url[size_from..].find('/') {
            return format!("{}w{}{}", &url[..size_from], tmdb_width(kind, w), &url[size_from + size_len..]);
        }
    }
    if lower.contains("/api/tv/v1/img/") {
        return with_query(url, &["w", "h"], &[("w", w.to_string()), ("h", h.to_string())]);
    }
    if lower.contains("/items/") && lower.contains("/images/") {
        let sizes = ["width", "height", "maxWidth", "maxHeight", "fillWidth", "fillHeight", "quality"];
        let quality = if kind == Kind::Backdrop { 80 } else { 90 };
        let add = if kind.fills() { vec![("fillWidth", w.to_string()), ("fillHeight", h.to_string())] } else { vec![("maxWidth", w.to_string()), ("maxHeight", h.to_string())] };
        let add: Vec<(&str, String)> = add.into_iter().chain([("quality", quality.to_string())]).collect();
        return with_query(url, &sizes, &add);
    }
    url.to_string()
}

/// The picture cut to `w` × `h` without stretching it: scaled down by averaging (never up, which would only cost memory), then trimmed to
/// the box's shape around its middle. A logo is only scaled down to fit inside the box, never trimmed. Colours come out premultiplied by
/// their alpha, as Draw::picture blends them.
pub fn sized(picture: Decoded, kind: Kind, w: u32, h: u32) -> Decoded {
    let (sw, sh) = (picture.w.max(1) as f32, picture.h.max(1) as f32);
    let (bw, bh) = (w.max(1) as f32, h.max(1) as f32);
    let (crop_w, crop_h, out_w, out_h) = if kind.fills() {
        let scale = (bw / sw).max(bh / sh);
        let (cw, ch) = ((bw / scale).min(sw), (bh / scale).min(sh));
        let (ow, oh) = if scale < 1.0 { (bw, bh) } else { (cw, ch) };
        (cw, ch, ow, oh)
    } else {
        let scale = (bw / sw).min(bh / sh).min(1.0);
        (sw, sh, sw * scale, sh * scale)
    };
    let (out_w, out_h) = ((out_w.round() as i32).max(1), (out_h.round() as i32).max(1));
    if out_w == picture.w && out_h == picture.h && picture.rgba.chunks_exact(4).all(|px| px[3] == 255) {
        return picture;
    }
    let (x0, y0) = ((sw - crop_w) / 2.0, (sh - crop_h) / 2.0);
    let (step_x, step_y) = (crop_w / out_w as f32, crop_h / out_h as f32);
    let src_w = picture.w as usize;
    let mut rgba = vec![0u8; out_w as usize * out_h as usize * 4];
    let span = |start: f32, step: f32, limit: i32| -> (usize, usize) {
        let from = start.floor() as i32;
        let to = ((start + step).ceil() as i32).max(from + 1).min(limit);
        (from.clamp(0, limit - 1) as usize, to as usize)
    };
    for oy in 0..out_h as usize {
        let (ya, yb) = span(y0 + oy as f32 * step_y, step_y, picture.h);
        for ox in 0..out_w as usize {
            let (xa, xb) = span(x0 + ox as f32 * step_x, step_x, picture.w);
            let mut sum = [0u32; 4];
            for y in ya..yb {
                for px in picture.rgba[(y * src_w + xa) * 4..(y * src_w + xb) * 4].chunks_exact(4) {
                    let a = px[3] as u32;
                    for c in 0..3 {
                        sum[c] += px[c] as u32 * a;
                    }
                    sum[3] += a;
                }
            }
            let n = ((yb - ya) * (xb - xa)) as u32;
            let out = &mut rgba[(oy * out_w as usize + ox) * 4..][..4];
            for c in 0..3 {
                out[c] = ((sum[c] / 255 + n / 2) / n) as u8;
            }
            out[3] = ((sum[3] + n / 2) / n) as u8;
        }
    }
    Decoded { rgba, w: out_w, h: out_h }
}

/// Where a picture's bytes come from: the network for http(s), else a file (fixtures, the store; a query is left out)
fn fetched(url: &str) -> Result<Vec<u8>, String> {
    if url.starts_with("http://") || url.starts_with("https://") {
        // a plugin's server signs its own pictures (plugin API v2: `picture_headers`)
        let headers = crate::plugins::registry().map(|r| r.picture_headers(url)).unwrap_or_default();
        if headers.is_empty() {
            return crate::util::http_get(url);
        }
        let request = lumen_plugin_api::HttpRequest { method: "GET".into(), url: url.to_string(), headers, body: None };
        let answer = crate::plugins::http_call(&request)?;
        if answer.status != 200 {
            return Err(format!("status {}", answer.status));
        }
        Ok(answer.body)
    } else {
        let path = url.strip_prefix("file://").unwrap_or(url);
        std::fs::read(path.split('?').next().unwrap_or(path)).map_err(|e| e.to_string())
    }
}

/// The GPU side, so the cache can be tested without one: send a picture, free some.
pub trait Gpu {
    type Picture: Copy;
    fn upload(&mut self, picture: &Decoded) -> Self::Picture;
    fn free(&mut self, pictures: Vec<Self::Picture>);
}

impl Gpu for crate::gfx::Gfx {
    type Picture = crate::gfx::Tex;
    fn upload(&mut self, picture: &Decoded) -> crate::gfx::Tex {
        self.upload_rgba(&picture.rgba, picture.w, picture.h)
    }
    fn free(&mut self, pictures: Vec<crate::gfx::Tex>) {
        self.free_all(pictures);
    }
}

struct Job {
    key: String,
    url: String,
    kind: Kind,
    w: u32,
    h: u32,
}

#[derive(Default)]
struct Inner {
    wanted: Vec<Job>,
    ready: Vec<(String, Kind, Decoded)>,
    failed: Vec<String>,
    working: bool,
    /// bumped by let_go_all: a picture the worker finishes for an older one is thrown away
    round: u64,
}

pub struct Images<T: Copy> {
    posters: Pictures<T>,
    backdrops: Pictures<T>,
    inner: Arc<Mutex<Inner>>,
    asked: HashSet<String>,
    failed: HashSet<String>,
    /// false in tests: asked pictures wait in `wanted`, and `arrived` stands for the worker
    worker: bool,
}

fn key_of(url: &str, kind: Kind, w: u32, h: u32) -> String {
    format!("{}:{w}x{h}:{url}", kind.name())
}

impl<T: Copy> Images<T> {
    pub fn new() -> Images<T> {
        Images { posters: Pictures::new(POSTER_BUDGET_BYTES), backdrops: Pictures::new(BACKDROP_BUDGET_BYTES), inner: Arc::default(), asked: HashSet::new(), failed: HashSet::new(), worker: true }
    }

    fn pool(&mut self, kind: Kind) -> &mut Pictures<T> {
        if kind == Kind::Backdrop {
            &mut self.backdrops
        } else {
            &mut self.posters
        }
    }

    /// The picture for `url` drawn `w` × `h` (growing to `scale` when focused), when it is on the GPU; else it is asked for, once, and None
    /// until it comes (draw a plain tile meanwhile).
    pub fn get(&mut self, url: &str, kind: Kind, w: f32, h: f32, scale: f32) -> Option<T> {
        if url.is_empty() {
            return None;
        }
        let (pw, ph) = asked_size(kind, w, h, scale);
        let key = key_of(url, kind, pw, ph);
        if let Some(picture) = self.pool(kind).find(&key) {
            return Some(picture);
        }
        if self.failed.contains(&key) || !self.asked.insert(key.clone()) {
            return None;
        }
        self.ask(Job { key, url: sized_url(url, kind, pw, ph), kind, w: pw, h: ph });
        None
    }

    fn ask(&mut self, job: Job) {
        let Ok(mut inner) = self.inner.lock() else { return };
        inner.wanted.push(job);
        if inner.wanted.len() > WAITING_MOST {
            let forgotten = inner.wanted.remove(0);
            self.asked.remove(&forgotten.key);
        }
        if inner.working || !self.worker {
            return;
        }
        inner.working = true;
        let shared = self.inner.clone();
        std::thread::spawn(move || loop {
            let next = shared.lock().ok().and_then(|mut inner| {
                let next = inner.wanted.pop().map(|job| (job, inner.round));
                if next.is_none() {
                    inner.working = false;
                }
                next
            });
            let Some((job, round)) = next else { return };
            let made = fetched(&job.url)
                .ok()
                .filter(|bytes| job.kind != Kind::Tile || bytes.len() <= TILE_BYTES_MOST)
                .and_then(|bytes| crate::draw::decoded_bytes(&bytes))
                .map(|p| sized(p, job.kind, job.w, job.h));
            if let Ok(mut inner) = shared.lock() {
                if inner.round == round {
                    match made {
                        Some(picture) => inner.ready.push((job.key, job.kind, picture)),
                        None => inner.failed.push(job.key),
                    }
                }
            }
            crate::wake();
        });
    }

    /// After the frame is drawn: the pictures the worker has ready go to the GPU, at most one big one or SMALL_BYTES_A_FRAME of small ones,
    /// the first asked first, then a new frame starts for the pools (a picture drawn in the frame just ended is never the one dropped). Gives
    /// true while pictures are still on their way, so the caller draws again.
    pub fn frame_done<G: Gpu<Picture = T>>(&mut self, gpu: &mut G) -> bool {
        let (ready, failed) = {
            let Ok(mut inner) = self.inner.lock() else { return false };
            let mut taken = Vec::new();
            let mut bytes = 0;
            while let Some((_, _, p)) = inner.ready.first() {
                let size = p.rgba.len();
                let big = size >= BIG_BYTES;
                if !taken.is_empty() && (big || bytes + size > SMALL_BYTES_A_FRAME) {
                    break;
                }
                taken.push(inner.ready.remove(0));
                bytes += size;
                if big {
                    break;
                }
            }
            (taken, std::mem::take(&mut inner.failed))
        };
        for key in failed {
            self.asked.remove(&key);
            self.failed.insert(key);
        }
        for (key, kind, picture) in ready {
            self.asked.remove(&key);
            let uploaded = gpu.upload(&picture);
            let dropped = self.pool(kind).keep(&key, uploaded, picture.rgba.len());
            gpu.free(dropped);
        }
        self.posters.next_frame();
        self.backdrops.next_frame();
        !self.asked.is_empty()
    }

    /// Lumen went to the background, or the player opened: every picture leaves the GPU, and nothing asked comes back.
    pub fn let_go_all<G: Gpu<Picture = T>>(&mut self, gpu: &mut G) {
        gpu.free(self.posters.let_go(|_| true));
        gpu.free(self.backdrops.let_go(|_| true));
        if let Ok(mut inner) = self.inner.lock() {
            inner.wanted.clear();
            inner.ready.clear();
            inner.failed.clear();
            inner.round += 1;
        }
        self.asked.clear();
        self.failed.clear();
    }

    /// Bytes held on the GPU: posters and stills, backdrops
    pub fn bytes(&self) -> (usize, usize) {
        (self.posters.bytes(), self.backdrops.bytes())
    }

    pub fn count(&self) -> usize {
        self.posters.count() + self.backdrops.count()
    }

    #[cfg(test)]
    pub fn without_worker() -> Images<T> {
        Images { worker: false, ..Images::new() }
    }

    /// the addresses waiting for the worker, the first asked first
    #[cfg(test)]
    pub fn waiting(&self) -> Vec<String> {
        self.inner.lock().map(|i| i.wanted.iter().map(|j| j.url.clone()).collect()).unwrap_or_default()
    }

    /// what the worker would do with the job asked longest ago (true: it decoded; false: it failed)
    #[cfg(test)]
    fn arrived(&mut self, decoded: bool) -> Option<(String, String, u32, u32)> {
        let mut inner = self.inner.lock().ok()?;
        if inner.wanted.is_empty() {
            return None;
        }
        let job = inner.wanted.remove(0);
        let seen = (job.key.clone(), job.url.clone(), job.w, job.h);
        if decoded {
            let picture = Decoded { rgba: vec![255; (job.w * job.h * 4) as usize], w: job.w as i32, h: job.h as i32 };
            inner.ready.push((job.key, job.kind, picture));
        } else {
            inner.failed.push(job.key);
        }
        Some(seen)
    }
}

impl<T: Copy> Default for Images<T> {
    fn default() -> Self {
        Images::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct FakeGpu {
        next: u32,
        uploads: Vec<usize>,
        freed: Vec<u32>,
    }

    impl Gpu for FakeGpu {
        type Picture = u32;
        fn upload(&mut self, picture: &Decoded) -> u32 {
            self.next += 1;
            self.uploads.push(picture.rgba.len());
            self.next
        }
        fn free(&mut self, pictures: Vec<u32>) {
            self.freed.extend(pictures);
        }
    }

    #[test]
    fn the_size_asked_is_the_drawn_size_grown_for_focus_and_rounded_up() {
        assert_eq!(asked_size(Kind::Poster, 200.0, 300.0, 1.0), (200, 304));
        assert_eq!(asked_size(Kind::Poster, 200.0, 300.0, 1.1), (224, 336));
        assert_eq!(asked_size(Kind::Poster, 201.0, 300.0, 0.5), (208, 304), "a picture is never asked smaller than drawn");
        assert_eq!(asked_size(Kind::Backdrop, 1920.0, 1080.0, 1.0), (1280, 720), "a backdrop is 1280 × 720, scaled up behind the shade");
        assert_eq!(asked_size(Kind::Backdrop, 400.0, 200.0, 1.0), (1280, 720));
    }

    #[test]
    fn tmdb_serves_the_size_just_above() {
        assert_eq!(tmdb_width(Kind::Poster, 150), 154);
        assert_eq!(tmdb_width(Kind::Poster, 185), 185);
        assert_eq!(tmdb_width(Kind::Poster, 224), 342);
        assert_eq!(tmdb_width(Kind::Poster, 2000), 780);
        assert_eq!(tmdb_width(Kind::Backdrop, 1280), 1280);
        assert_eq!(tmdb_width(Kind::Still, 400), 780);
        assert_eq!(
            sized_url("https://image.tmdb.org/t/p/original/abc.jpg", Kind::Poster, 224, 336),
            "https://image.tmdb.org/t/p/w342/abc.jpg"
        );
        assert_eq!(sized_url("https://image.tmdb.org/t/p/w500/x.jpg", Kind::Backdrop, 1280, 720), "https://image.tmdb.org/t/p/w1280/x.jpg");
    }

    #[test]
    fn jellyfin_is_asked_for_the_size_in_place_of_the_one_it_had() {
        assert_eq!(
            sized_url("http://jf.local:8096/Items/abc/Images/Primary?tag=9f&maxWidth=600&quality=96", Kind::Poster, 224, 336),
            "http://jf.local:8096/Items/abc/Images/Primary?tag=9f&fillWidth=224&fillHeight=336&quality=90"
        );
        assert_eq!(sized_url("http://jf/Items/abc/Images/Backdrop/0", Kind::Backdrop, 1280, 720), "http://jf/Items/abc/Images/Backdrop/0?fillWidth=1280&fillHeight=720&quality=80");
        assert_eq!(sized_url("http://jf/Items/abc/Images/Logo?tag=1", Kind::Logo, 400, 160), "http://jf/Items/abc/Images/Logo?tag=1&maxWidth=400&maxHeight=160&quality=90", "a logo fits inside its box");
    }

    #[test]
    fn the_server_route_gets_w_and_h_and_other_urls_stay_as_they_are() {
        assert_eq!(sized_url("http://server/api/tv/v1/img/jf/abc/poster", Kind::Poster, 224, 336), "http://server/api/tv/v1/img/jf/abc/poster?w=224&h=336");
        assert_eq!(sized_url("http://server/api/tv/v1/img/tmdb/603/backdrop?w=10&v=2", Kind::Backdrop, 1280, 720), "http://server/api/tv/v1/img/tmdb/603/backdrop?v=2&w=1280&h=720");
        assert_eq!(sized_url("fixtures/posters/a.jpg", Kind::Poster, 224, 336), "fixtures/posters/a.jpg");
    }

    fn flat(w: i32, h: i32, rgba: [u8; 4]) -> Decoded {
        Decoded { rgba: rgba.repeat((w * h) as usize), w, h }
    }

    #[test]
    fn a_big_picture_is_scaled_down_and_trimmed_to_the_box() {
        let p = sized(flat(1000, 1500, [200, 100, 50, 255]), Kind::Poster, 224, 336);
        assert_eq!((p.w, p.h), (224, 336));
        assert_eq!(&p.rgba[..4], &[200, 100, 50, 255]);
        let wide = sized(flat(1920, 1080, [10, 20, 30, 255]), Kind::Poster, 200, 300);
        assert_eq!((wide.w, wide.h), (200, 300), "a landscape picture in a poster is trimmed at the sides");
        let backdrop = sized(flat(1920, 1080, [1, 2, 3, 255]), Kind::Backdrop, 1280, 720);
        assert_eq!((backdrop.w, backdrop.h, backdrop.rgba.len()), (1280, 720, 1280 * 720 * 4));
    }

    #[test]
    fn a_small_picture_is_never_scaled_up_only_trimmed_to_shape() {
        let p = sized(flat(100, 100, [9, 9, 9, 255]), Kind::Poster, 200, 300);
        assert_eq!((p.w, p.h), (67, 100));
        let same = sized(flat(200, 300, [9, 9, 9, 255]), Kind::Poster, 200, 300);
        assert_eq!((same.w, same.h), (200, 300));
    }

    #[test]
    fn a_logo_is_shown_whole_and_averaging_keeps_its_clear_edges_clean() {
        let mut logo = flat(800, 200, [255, 255, 255, 255]);
        for px in logo.rgba.chunks_exact_mut(4).step_by(2) {
            px.copy_from_slice(&[0, 0, 0, 0]);
        }
        let p = sized(logo, Kind::Logo, 400, 400);
        assert_eq!((p.w, p.h), (400, 100));
        assert_eq!(&p.rgba[..4], &[128, 128, 128, 128], "premultiplied, as Draw::picture blends");
        let kept = sized(flat(10, 10, [200, 0, 0, 0]), Kind::Logo, 400, 400);
        assert_eq!((kept.w, &kept.rgba[..4]), (10, &[0u8, 0, 0, 0][..]), "a clear picture at its size is premultiplied too");
    }

    #[test]
    fn a_seek_bar_picture_keeps_its_shape_and_its_address() {
        let scope = sized(flat(320, 133, [9, 9, 9, 255]), Kind::Tile, 320, 184);
        assert_eq!((scope.w, scope.h), (320, 133), "never trimmed, never grown");
        let wide = sized(flat(640, 360, [9, 9, 9, 255]), Kind::Tile, 320, 184);
        assert_eq!((wide.w, wide.h), (320, 180));
        let url = "http://cine.example:8787/api/tv/v1/play/AbC/trickplay/2.jpg?tile=26";
        assert_eq!(sized_url(url, Kind::Tile, 320, 184), url, "the server's tile is asked as it is");
        assert!(TILE_BYTES_MOST < 1024 * 1024, "a whole sheet (a few hundred KB or more) is refused before it is decoded");
    }

    #[test]
    fn each_picture_is_asked_for_once_at_its_drawn_size() {
        let mut images: Images<u32> = Images::without_worker();
        let mut gpu = FakeGpu::default();
        assert_eq!(images.get("http://jf/Items/a/Images/Primary", Kind::Poster, 200.0, 300.0, 1.1), None);
        assert_eq!(images.get("http://jf/Items/a/Images/Primary", Kind::Poster, 200.0, 300.0, 1.1), None);
        let (_, url, w, h) = images.arrived(true).unwrap();
        assert_eq!((url.as_str(), w, h), ("http://jf/Items/a/Images/Primary?fillWidth=224&fillHeight=336&quality=90", 224, 336));
        assert!(images.arrived(true).is_none(), "asked once");
        assert!(!images.frame_done(&mut gpu));
        assert_eq!(images.get("http://jf/Items/a/Images/Primary", Kind::Poster, 200.0, 300.0, 1.1), Some(1));
        assert_eq!(images.bytes(), (224 * 336 * 4, 0));
    }

    #[test]
    fn a_picture_that_fails_is_not_asked_again_until_everything_is_let_go() {
        let mut images: Images<u32> = Images::without_worker();
        let mut gpu = FakeGpu::default();
        images.get("x.jpg", Kind::Poster, 100.0, 150.0, 1.0);
        images.arrived(false);
        images.frame_done(&mut gpu);
        images.get("x.jpg", Kind::Poster, 100.0, 150.0, 1.0);
        assert!(images.arrived(true).is_none());
        images.let_go_all(&mut gpu);
        images.get("x.jpg", Kind::Poster, 100.0, 150.0, 1.0);
        assert!(images.arrived(true).is_some());
    }

    #[test]
    fn at_most_one_big_picture_goes_to_the_gpu_a_frame() {
        let mut images: Images<u32> = Images::without_worker();
        let mut gpu = FakeGpu::default();
        images.get("a.jpg", Kind::Backdrop, 1920.0, 1080.0, 1.0);
        images.get("b.jpg", Kind::Backdrop, 1920.0, 1080.0, 1.0);
        for n in 0..10 {
            images.get(&format!("p{n}.jpg"), Kind::Poster, 240.0, 360.0, 1.0);
        }
        while images.arrived(true).is_some() {}
        assert!(images.frame_done(&mut gpu));
        assert_eq!(gpu.uploads, [1280 * 720 * 4], "the first backdrop, alone");
        images.frame_done(&mut gpu);
        assert_eq!(gpu.uploads.len(), 2, "the second backdrop, alone");
        images.frame_done(&mut gpu);
        let posters = gpu.uploads.len() - 2;
        assert_eq!(posters, SMALL_BYTES_A_FRAME / (240 * 360 * 4), "then as many posters as fit in a frame's allowance");
        while images.frame_done(&mut gpu) {}
        images.frame_done(&mut gpu);
        assert_eq!(gpu.uploads.len(), 12);
        assert_eq!(images.count(), 12);
    }

    #[test]
    fn backdrops_keep_two_and_posters_keep_sixteen_megabytes() {
        let mut images: Images<u32> = Images::without_worker();
        let mut gpu = FakeGpu::default();
        for n in 0..3 {
            images.get(&format!("b{n}.jpg"), Kind::Backdrop, 1920.0, 1080.0, 1.0);
            images.arrived(true);
            images.frame_done(&mut gpu);
            images.frame_done(&mut gpu);
        }
        assert_eq!(images.bytes().1, 2 * 1280 * 720 * 4);
        assert_eq!(gpu.freed, [1], "the third backdrop pushed out the first");
        assert_eq!(images.get("b0.jpg", Kind::Backdrop, 1920.0, 1080.0, 1.0), None, "and it is asked again when drawn again");
        assert!(images.arrived(true).is_some());

        let poster = 240 * 360 * 4;
        for n in 0..60 {
            images.get(&format!("p{n}.jpg"), Kind::Poster, 240.0, 360.0, 1.0);
            images.arrived(true);
            while images.frame_done(&mut gpu) {}
            images.frame_done(&mut gpu);
            assert!(images.bytes().0 <= POSTER_BUDGET_BYTES);
        }
        assert_eq!(images.bytes().0, POSTER_BUDGET_BYTES / poster * poster);
    }

    #[test]
    fn a_picture_drawn_this_frame_is_not_the_one_pushed_out() {
        let mut images: Images<u32> = Images::without_worker();
        let mut gpu = FakeGpu::default();
        for n in 0..2 {
            images.get(&format!("b{n}.jpg"), Kind::Backdrop, 1.0, 1.0, 1.0);
            images.arrived(true);
            images.frame_done(&mut gpu);
        }
        assert!(images.get("b0.jpg", Kind::Backdrop, 1.0, 1.0, 1.0).is_some());
        images.get("b2.jpg", Kind::Backdrop, 1.0, 1.0, 1.0);
        images.arrived(true);
        images.frame_done(&mut gpu);
        assert!(images.get("b0.jpg", Kind::Backdrop, 1.0, 1.0, 1.0).is_some(), "b0 was drawn, so b1 went");
        assert!(images.get("b1.jpg", Kind::Backdrop, 1.0, 1.0, 1.0).is_none());
    }

    #[test]
    fn letting_everything_go_frees_the_gpu_and_forgets_what_was_on_its_way() {
        let mut images: Images<u32> = Images::without_worker();
        let mut gpu = FakeGpu::default();
        images.get("a.jpg", Kind::Poster, 100.0, 150.0, 1.0);
        images.arrived(true);
        images.frame_done(&mut gpu);
        images.get("b.jpg", Kind::Backdrop, 1.0, 1.0, 1.0);
        images.get("c.jpg", Kind::Poster, 100.0, 150.0, 1.0);
        images.arrived(true);
        images.let_go_all(&mut gpu);
        assert_eq!(gpu.freed, [1]);
        assert_eq!((images.bytes(), images.count()), ((0, 0), 0));
        assert!(!images.frame_done(&mut gpu), "nothing is waiting any more");
        assert_eq!(gpu.uploads.len(), 1);
    }
}
