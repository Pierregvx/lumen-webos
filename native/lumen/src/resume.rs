// The Resume row (Films & séries): the titles in progress in Jellyfin, under the apps and above Live TV, as on the web Lumen's home screen.
// The web Lumen reads them (through Ciné Pierro's plugin when it is on) and writes the row it draws to /var/lib/homehook/resume.json
// (app/src/hooks/useMedia.ts): each title's id, names, progress, place and image addresses. This module copies that file, fetches the images
// from Jellyfin into the store, draws the row, and on OK opens the web Lumen with {"play":{"id","ticks"}}, which plays the title there.
// A module of home (declared in home.rs), so it shares the tile drawing and the row layout.
use crate::i18n::t;
use super::*;
use crate::{note, post, store, App};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

pub const FILE: &str = "resume.json";
pub const WEB_LUMEN: &str = "com.samrenfrew.lumen";
pub const PREFIX: &str = "resume:";
const IMAGE_DIR: &str = "resume";
const MOST: usize = 30;
const URL_MOST: usize = 2048;
/// from a Resume tile's top to the Live TV tiles' top: the focused tile's two lines under it, then Live TV's title
const ROW_STEP: f32 = TILE_H + LIVE_INFO_GAP + 110.0 + LIVE_TITLE_H;
const TITLE_BELOW: f32 = 40.0;
const SUBTITLE_BELOW: f32 = 76.0;
/// Settings > Home Screen > Resume picture (the web's `resumePicture`): how long the focus rests on a tile before its picture shows
const QUICK_MS: u64 = 300;
const NORMAL_MS: u64 = 700;
const BACKDROP_FADE_MS: f32 = 300.0;
/// the web's --media-shade, baked into the picture once so it costs one full-screen picture a frame
const SHADE: [f32; 3] = [5.0 / 255.0, 7.0 / 255.0, 15.0 / 255.0];
/// counts the focus's moves on and off the row: a picture asked for before the last move is not shown
static MOVES: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, PartialEq, Debug)]
pub struct Title {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub progress: f32,
    pub ticks: u64,
    pub image: Option<String>,
    pub backdrop: Option<String>,
}

struct Shown {
    title: Title,
    tile: Tile,
}

struct Backdrop {
    id: String,
    picture: Tex,
    alpha: Anim,
}

pub struct Row {
    shown: Vec<Shown>,
    pub on: bool,
    at: usize,
    offset: Anim,
    backdrop: Option<Backdrop>,
    under: Tex,
    rested_on: Option<String>,
}

impl Row {
    pub fn new() -> Row {
        Row { shown: Vec::new(), on: false, at: 0, offset: Anim::still(0.0), backdrop: None, under: Tex::default(), rested_on: None }
    }

    pub fn is_empty(&self) -> bool {
        self.shown.is_empty()
    }
}

fn id_ok(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn url_ok(url: &str) -> bool {
    (url.starts_with("http://") || url.starts_with("https://")) && url.len() <= URL_MOST && url.bytes().all(|b| b > b' ' && b < 0x7f)
}

/// The titles in the web Lumen's resume.json, in its order. A title without a Jellyfin id is left out (OK could not play it); an image
/// address that is not plain http(s) is dropped.
pub fn parse(text: &str) -> Vec<Title> {
    let Ok(file) = serde_json::from_str::<Value>(text) else { return Vec::new() };
    let Some(items) = file["items"].as_array() else { return Vec::new() };
    let url = |v: &Value| v.as_str().filter(|u| url_ok(u)).map(String::from);
    items
        .iter()
        .filter_map(|it| {
            let id = it["id"].as_str().filter(|id| id_ok(id))?;
            let title = it["title"].as_str().map(str::trim).filter(|t| !t.is_empty())?;
            Some(Title {
                id: id.to_string(),
                title: title.to_string(),
                subtitle: it["subtitle"].as_str().unwrap_or("").trim().to_string(),
                progress: it["progress"].as_f64().unwrap_or(0.0).clamp(0.0, 1.0) as f32,
                ticks: it["ticks"].as_f64().filter(|t| t.is_finite() && *t >= 0.0).map_or(0, |t| t.round() as u64),
                image: url(&it["image"]),
                backdrop: url(&it["backdrop"]),
            })
        })
        .take(MOST)
        .collect()
}

/// What the web Lumen is launched with to play a title from where it was left (app/src/lib/launchParams.ts)
pub fn play_params(title: &Title) -> Value {
    json!({"play": {"id": title.id, "ticks": title.ticks}})
}

/// How long the focus rests before the title's picture shows, from the web's setting; None is Off
pub fn picture_after_ms(saved: &Value) -> Option<u64> {
    let config = if saved["config"].is_object() { &saved["config"] } else { saved };
    match config["resumePicture"].as_str() {
        Some("off") => None,
        Some("quick") => Some(QUICK_MS),
        _ => Some(NORMAL_MS),
    }
}

fn image_file(id: &str, kind: &str) -> String {
    format!("{IMAGE_DIR}/{id}-{kind}.jpg")
}

fn face_key(id: &str) -> String {
    icon_key(&format!("{PREFIX}{id}"))
}

/// A tile's picture: its image filling the tile, or its title on a colour, as a channel without a logo shows its name
fn face(fonts: &crate::text::Fonts, title: &Title) -> Decoded {
    let Some(image) = decoded(&store::path(&image_file(&title.id, "thumb"))) else {
        return crate::card::channel_card(fonts, &title.title, None, &crate::card::TILE_CARD);
    };
    let (w, h) = (TILE_W as usize, TILE_H as usize);
    let mut rgba: Vec<u8> = std::iter::repeat([34u8, 38, 58, 255]).take(w * h).flatten().collect();
    scaled_into(&mut rgba, w, (0, 0, w, h), &image, 0.0);
    Decoded { rgba, w: w as i32, h: h as i32 }
}

fn shade_alpha(x: f32, y: f32) -> (f32, f32) {
    let across = |stops: &[(f32, f32)], t: f32| {
        let mut out = stops[stops.len() - 1].1;
        for pair in stops.windows(2) {
            let ((t0, a0), (t1, a1)) = (pair[0], pair[1]);
            if t <= t0 {
                out = a0;
                break;
            }
            if t <= t1 {
                out = a0 + (a1 - a0) * (t - t0) / (t1 - t0);
                break;
            }
        }
        out
    };
    (across(&[(0.0, 0.92), (0.45, 0.55), (0.75, 0.1), (1.0, 0.1)], x), across(&[(0.0, 0.95), (0.42, 0.6), (0.62, 0.0), (1.0, 0.0)], 1.0 - y))
}

/// The title's picture for the home screen's background, with the web's shade over it (dark on the left and along the bottom)
pub fn shaded_backdrop(mut picture: Decoded) -> Decoded {
    let (w, h) = (picture.w as usize, picture.h as usize);
    for y in 0..h {
        for x in 0..w {
            let (left, bottom) = shade_alpha((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            let p = &mut picture.rgba[(y * w + x) * 4..][..4];
            for c in 0..3 {
                let v = p[c] as f32 / 255.0;
                let v = v * (1.0 - bottom) + SHADE[c] * bottom;
                let v = v * (1.0 - left) + SHADE[c] * left;
                p[c] = (v * 255.0) as u8;
            }
            p[3] = 255;
        }
    }
    picture
}

fn backdrop_of(id: &str, url: Option<&str>, online: bool) -> Option<Decoded> {
    let file = image_file(id, "backdrop");
    if !store::has(&file) {
        let url = url.filter(|_| online)?;
        let bytes = crate::util::http_get(url).ok()?;
        let _ = std::fs::create_dir_all(store::path(IMAGE_DIR));
        store::write(&file, &bytes);
    }
    decoded(&store::path(&file)).map(shaded_backdrop)
}

impl Home {
    pub fn set_resume(&mut self, d: &mut Draw, titles: Vec<Title>, now: u32) {
        if titles.iter().eq(self.resume.shown.iter().map(|s| &s.title)) {
            return;
        }
        let mut old = std::mem::take(&mut self.resume.shown);
        for title in titles {
            let id = format!("{PREFIX}{}", title.id);
            let kept = old.iter().position(|s| s.title.id == title.id && s.title.title == title.title && s.title.image == title.image).map(|at| old.remove(at));
            let tile = match kept {
                Some(s) => s.tile,
                None => {
                    let key = tile_key(&id);
                    d.let_go(|k| k == face_key(&title.id) || k == key || k.starts_with(&format!("{key}:")));
                    let color = crate::card::colour_of(&title.title);
                    Tile { bg: color, app: super::Shown { id, title: title.title.clone(), icon_file: None, glyph: None, color: Some(color), inside: None }, focus: Anim::still(0.0) }
                }
            };
            self.resume.shown.push(Shown { title, tile });
        }
        if self.resume.shown.is_empty() && self.in_live && self.resume.on {
            self.resume.on = false;
            if self.live.is_empty() {
                self.in_live = false;
                self.focus = first_of(self.row_count() - 1, self.bar_count, self.cols);
            }
        }
        self.resume.at = self.resume.at.min(self.resume.shown.len().saturating_sub(1));
        self.settle(now);
    }

    /// the images fetched since the row was drawn: their tiles are made again from the files
    pub fn resume_images_arrived(&mut self, d: &mut Draw, ids: &[String]) {
        for id in ids {
            let key = tile_key(&format!("{PREFIX}{id}"));
            d.let_go(|k| k == face_key(id) || k == key || k.starts_with(&format!("{key}:")));
        }
    }

    pub(super) fn resume_height(&self) -> f32 {
        if self.resume.is_empty() { 0.0 } else { ROW_STEP }
    }

    pub(super) fn resume_top(&self) -> f32 {
        row_top(self.row_count()) + LIVE_TITLE_H
    }

    fn resume_focused(&self) -> bool {
        self.engaged && self.in_live && self.resume.on && self.zone == Zone::Rows
    }

    pub fn resume_focus(&self) -> Option<&Title> {
        self.resume_focused().then(|| self.resume.shown.get(self.resume.at).map(|s| &s.title)).flatten()
    }

    /// Down from the last row of apps: onto the Resume row when it has titles, else Live TV
    pub(super) fn into_lower_rows(&mut self) {
        let col = self.place_of(self.focus).1;
        self.in_live = true;
        self.resume.on = !self.resume.is_empty();
        if self.resume.on {
            self.resume.at = col.min(self.resume.shown.len() - 1);
        } else {
            self.live_at = col.min(self.live.len().saturating_sub(1));
        }
        self.focus_changed = true;
    }

    /// Up from Live TV, when the Resume row is there
    pub(super) fn up_into_resume(&mut self) -> bool {
        if self.resume.is_empty() {
            return false;
        }
        self.resume.on = true;
        self.resume.at = self.live_at.min(self.resume.shown.len() - 1);
        self.focus_changed = true;
        true
    }

    pub(super) fn resume_key(&mut self, key: Key) -> Option<Action> {
        let last_row = self.row_count() - 1;
        match key {
            Key::Left if self.resume.at > 0 => self.resume.at -= 1,
            Key::Right if self.resume.at + 1 < self.resume.shown.len() => self.resume.at += 1,
            Key::Down if !self.live.is_empty() => {
                self.resume.on = false;
                self.live_at = self.resume.at.min(self.live.len() - 1);
            }
            Key::Up => {
                self.in_live = false;
                self.resume.on = false;
                self.focus = first_of(last_row, self.bar_count, self.cols) + self.resume.at.min(row_len(last_row, self.tiles.len(), self.bar_count, self.cols).max(1) - 1);
            }
            Key::Back => {
                self.in_live = false;
                self.resume.on = false;
                self.focus = self.resume.at.min(self.bar_count.saturating_sub(1));
            }
            Key::Ok => return self.resume.shown.get(self.resume.at).map(|s| Action::Resume(s.title.id.clone())),
            _ => return None,
        }
        self.focus_changed = true;
        None
    }

    pub(super) fn resume_settle(&mut self) {
        let shown = self.resume_focused();
        for (at, s) in self.resume.shown.iter_mut().enumerate() {
            s.tile.focus.set(if shown && at == self.resume.at { 1.0 } else { 0.0 });
        }
        self.resume.offset.set(live_offset(self.resume.at, self.resume.shown.len(), self.live_slot));
    }

    pub(super) fn resume_animate(&mut self, d: &Draw, now: u32) {
        let shown = self.resume_focused();
        let focus_ms = self.ms(d.look.focus_ms);
        for (at, s) in self.resume.shown.iter_mut().enumerate() {
            s.tile.focus.go(if shown && at == self.resume.at { 1.0 } else { 0.0 }, focus_ms, &EASE_OUT, now);
        }
        let offset = live_offset(self.resume.at, self.resume.shown.len(), self.live_slot);
        self.resume.offset.go(offset, self.ms(d.look.scroll_ms), &EASE_SCROLL, now);
    }

    pub(super) fn resume_moving(&self, now: u32) -> bool {
        self.resume.offset.busy(now) || self.resume.shown.iter().any(|s| s.tile.focus.busy(now)) || self.resume.backdrop.as_ref().is_some_and(|b| b.alpha.busy(now))
    }

    pub(super) fn resume_where(&self) -> Option<Value> {
        let s = self.resume.shown.get(self.resume.at)?;
        Some(json!({"part": "tile", "label": s.title.title, "id": s.tile.app.id, "index": self.resume.at, "in": "Resume"}))
    }

    fn resume_face(d: &mut Draw, s: &Shown) -> Tex {
        let key = face_key(&s.title.id);
        if let Some(face) = d.pictures.find(&key) {
            return face;
        }
        let made = face(&d.fonts, &s.title);
        let picture = d.gfx.upload_rgba(&made.rgba, made.w, made.h);
        d.keep(&key, picture);
        picture
    }

    /// before drawing to the screen: the resting tiles in view, each drawn once into a picture
    pub(super) fn resume_prepare(&mut self, d: &mut Draw, now: u32) {
        if self.resume.is_empty() || self.resume_top() + self.row_offset(self.row_count(), now) - LIVE_TITLE_H > DESIGN_H {
            return;
        }
        let offset = self.resume.offset.at(now);
        for at in (0..self.resume.shown.len()).filter(|&at| live_in_view(at, offset)) {
            let face = Self::resume_face(d, &self.resume.shown[at]);
            Self::resting_tile(d, &mut self.resume.shown[at].tile, face, d.look.grid_shadow);
        }
    }

    pub(super) fn draw_resume(&mut self, d: &mut Draw, now: u32) {
        if self.resume.is_empty() {
            return;
        }
        let top = self.resume_top() + self.row_offset(self.row_count(), now);
        if top - LIVE_TITLE_H > DESIGN_H {
            return;
        }
        let lit = self.resume_focused() || !self.engaged;
        if let Some(title) = d.text(t("Resume"), &ROW_TITLE) {
            title.draw(d, ROWS_EDGE, top - LIVE_TITLE_ABOVE, if lit { 1.0 } else { 0.72 });
        }
        let offset = self.resume.offset.at(now);
        let step = TILE_W + TILE_GAP;
        let order: Vec<usize> = (0..self.resume.shown.len()).filter(|&at| at != self.resume.at).chain(std::iter::once(self.resume.at)).collect();
        for at in order.into_iter().filter(|&at| live_in_view(at, offset) && at < self.resume.shown.len()) {
            let left = ROWS_EDGE + at as f32 * step - offset;
            let f = self.resume.shown[at].tile.focus.at(now);
            let scale = 1.0 + (LIFT_GRID - 1.0) * f;
            let (w, h) = (TILE_W * scale, TILE_H * scale);
            let (x, y) = (left + TILE_W / 2.0 - w / 2.0, top + TILE_H / 2.0 - LIFT_RISE * f * scale - h / 2.0);
            let face = Self::resume_face(d, &self.resume.shown[at]);
            let resting = if f <= 0.0 { d.pictures.find(&resting_key(&self.resume.shown[at].tile.app.id, d.look.grid_shadow)) } else { None };
            if let Some(resting) = resting {
                d.picture(resting, left - TILE_MARGIN, top - TILE_MARGIN, TILE_W + 2.0 * TILE_MARGIN, TILE_H + 2.0 * TILE_MARGIN, 1.0);
            } else {
                let shadow = shaded([0, 1, 2].map(|i| SHADOW_REST[i] + (SHADOW_GRID[i] - SHADOW_REST[i]) * f), d.look.grid_shadow);
                let margin = shadow[0] + shadow[1] + 4.0;
                Self::tile_uniforms(d, &self.resume.shown[at].tile, face, (x, y, w, h), TILE_RADIUS * scale, shadow, f);
                d.p.tile.set1(c"u_turn", 0.0);
                d.gfx.quad(&d.p.tile, x - margin, y - margin, w + 2.0 * margin, h + 2.0 * margin);
            }
            let title = self.resume.shown[at].title.clone();
            let (bx, by, bw) = (x + 22.0 * scale, y + h - (16.0 + 6.0) * scale, w - 44.0 * scale);
            d.plate(&BAR_PLATE, bx, by, bw, 6.0 * scale, 1.0);
            if title.progress > 0.0 {
                d.plate(&BAR_FILL, bx, by, (bw * title.progress).max(6.0 * scale), 6.0 * scale, 1.0);
            }
            if f > 0.0 {
                let below = top + TILE_H + LIVE_INFO_GAP;
                if let Some(text) = d.text_fit(&title.title, &INFO_TITLE, LIVE_INFO_W) {
                    text.draw(d, left, below + TITLE_BELOW, f);
                }
                if !title.subtitle.is_empty() {
                    if let Some(text) = d.text_fit(&title.subtitle, &INFO_LINE, LIVE_INFO_W) {
                        text.draw(d, left, below + SUBTITLE_BELOW, 0.78 * f);
                    }
                }
            }
        }
    }

    /// the focused title's picture in the wallpaper's place, over the lower view's veil and under the rows
    pub(super) fn draw_resume_backdrop(&mut self, d: &mut Draw, now: u32) {
        let Some(b) = self.resume.backdrop.as_ref() else { return };
        let alpha = b.alpha.at(now);
        let (picture, gone) = (b.picture, alpha <= 0.0 && !b.alpha.busy(now));
        if gone {
            self.resume_backdrop_free(d);
            return;
        }
        if self.resume.under.tex != 0 {
            if alpha >= 1.0 && !b.alpha.busy(now) {
                d.gfx.free(&mut self.resume.under);
            } else {
                d.picture(self.resume.under, 0.0, 0.0, DESIGN_W, DESIGN_H, 1.0);
            }
        }
        d.picture(picture, 0.0, 0.0, DESIGN_W, DESIGN_H, alpha);
    }

    fn resume_backdrop_free(&mut self, d: &mut Draw) {
        if let Some(mut b) = self.resume.backdrop.take() {
            d.gfx.free(&mut b.picture);
        }
        d.gfx.free(&mut self.resume.under);
    }

    pub fn show_resume_backdrop(&mut self, d: &mut Draw, id: &str, picture: &Decoded, fade: bool, now: u32) {
        if self.resume_focus().map(|t| t.id.as_str()) != Some(id) {
            return;
        }
        let picture = d.gfx.upload_rgba(&picture.rgba, picture.w, picture.h);
        d.gfx.free(&mut self.resume.under);
        if let Some(old) = self.resume.backdrop.take() {
            if old.alpha.at(now) >= 1.0 {
                self.resume.under = old.picture;
            } else {
                let mut gone = old.picture;
                d.gfx.free(&mut gone);
            }
        }
        let mut alpha = Anim::still(if fade && !self.reduce_motion { 0.0 } else { 1.0 });
        alpha.go(1.0, self.ms(BACKDROP_FADE_MS), &EASE_OUT, now);
        self.resume.backdrop = Some(Backdrop { id: id.to_string(), picture, alpha });
    }

    /// the focus left the title whose picture shows: it fades back to the wallpaper
    pub fn resume_backdrop_out(&mut self, d: &mut Draw, now: u32) {
        let ms = self.ms(BACKDROP_FADE_MS);
        d.gfx.free(&mut self.resume.under);
        if let Some(b) = self.resume.backdrop.as_mut() {
            b.alpha.go(0.0, ms, &EASE_OUT, now);
        }
    }

    pub fn resume_backdrop_id(&self) -> Option<&str> {
        self.resume.backdrop.as_ref().filter(|b| b.alpha.target() > 0.0).map(|b| b.id.as_str())
    }

    pub(super) fn resume_hidden(&mut self, d: &mut Draw) {
        self.resume_backdrop_free(d);
        self.resume.rested_on = None;
    }
}

impl App {
    /// the row as last copied, drawn at once on a start
    pub fn load_resume(&mut self) {
        let titles = store::read(FILE).map(|text| parse(&text)).unwrap_or_default();
        self.fetch_resume_images(&titles);
        self.home.set_resume(&mut self.draw, titles, crate::ticks());
        self.redraw = true;
    }

    /// copies the web Lumen's resume.json again (on a start, and each time Lumen comes to the front)
    pub fn read_resume(&mut self) {
        if self.on_its_own() {
            return;
        }
        crate::root::copy_shared_file(FILE, store::dir(), |copied| match copied {
            Ok(_) => post(|app| app.load_resume()),
            Err(why) => note!("resume: {}", why),
        });
    }

    /// fetches the tiles' images not yet in the store, and lets go of those of titles no longer on the row
    fn fetch_resume_images(&mut self, titles: &[Title]) {
        if let Ok(files) = std::fs::read_dir(store::path(IMAGE_DIR)) {
            for file in files.flatten() {
                let name = file.file_name().to_string_lossy().into_owned();
                if !titles.iter().any(|t| name.starts_with(&format!("{}-", t.id))) {
                    let _ = std::fs::remove_file(file.path());
                }
            }
        }
        if !self.fetch_wallpapers {
            return;
        }
        let wanted: Vec<(String, String)> = titles.iter().filter_map(|t| Some((t.id.clone(), t.image.clone()?))).filter(|(id, _)| !store::has(&image_file(id, "thumb"))).collect();
        if wanted.is_empty() {
            return;
        }
        std::thread::spawn(move || {
            let _ = std::fs::create_dir_all(store::path(IMAGE_DIR));
            let mut got = Vec::new();
            for (id, url) in wanted {
                match crate::util::http_get(&url) {
                    Ok(bytes) if store::write(&image_file(&id, "thumb"), &bytes) => got.push(id),
                    Ok(_) => note!("resume: could not keep an image"),
                    Err(why) => note!("resume: image {}", why),
                }
            }
            if !got.is_empty() {
                post(move |app| {
                    app.home.resume_images_arrived(&mut app.draw, &got);
                    app.redraw = true;
                });
            }
        });
    }

    /// OK on a title: the web Lumen opens and plays it from where it was left
    pub fn play_resume(&mut self, id: String) {
        let Some(title) = store::read(FILE).map(|text| parse(&text)).unwrap_or_default().into_iter().find(|t| t.id == id) else { return };
        note!("resume: play {} in the web Lumen", id);
        crate::bus::call(crate::LAUNCH, json!({"id": WEB_LUMEN, "params": play_params(&title)}), 6000, move |reply| {
            if let Err(why) = reply {
                note!("resume: {}: {}", id, why);
                crate::toast(t("Lumen did not open").to_string(), true);
            }
        });
    }

    /// after each key on home: a moment after the focus rests on a title, its picture takes the wallpaper's place (Settings > Home Screen >
    /// Resume picture in the web Lumen); off the row, the wallpaper comes back
    pub fn resume_focus_moved(&mut self) {
        let focus = self.home.resume_focus().cloned();
        let (now, focused_id) = (crate::ticks(), focus.as_ref().map(|t| t.id.clone()));
        if self.home.resume_backdrop_id().is_some() && self.home.resume_backdrop_id() != focused_id.as_deref() {
            self.home.resume_backdrop_out(&mut self.draw, now);
        }
        if self.home.resume.rested_on == focused_id {
            return;
        }
        self.home.resume.rested_on = focused_id;
        let seq = MOVES.fetch_add(1, Ordering::SeqCst) + 1;
        let (Some(title), Some(wait)) = (focus, picture_after_ms(&self.saved)) else { return };
        if title.backdrop.is_none() && !store::has(&image_file(&title.id, "backdrop")) {
            return;
        }
        if !self.fetch_wallpapers {
            if let Some(picture) = backdrop_of(&title.id, None, false) {
                self.home.show_resume_backdrop(&mut self.draw, &title.id, &picture, false, now);
            }
            return;
        }
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(wait));
            if MOVES.load(Ordering::SeqCst) != seq {
                return;
            }
            let Some(picture) = backdrop_of(&title.id, title.backdrop.as_deref(), true) else { return };
            post(move |app| {
                if MOVES.load(Ordering::SeqCst) == seq {
                    app.home.show_resume_backdrop(&mut app.draw, &title.id, &picture, true, crate::ticks());
                    app.redraw = true;
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_web_lumens_row_is_read_with_each_titles_place_and_pictures() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/resume.json")).unwrap();
        let titles = parse(&text);
        assert_eq!(titles.len(), 3);
        let first = &titles[0];
        assert_eq!(first.id, "0123456789abcdef0123456789abcdef");
        assert_eq!(first.title, "The Long Road");
        assert_eq!(first.subtitle, "S2 E4 · Crossing");
        assert!((first.progress - 0.42).abs() < 1e-6);
        assert_eq!(first.ticks, 18_000_000_000);
        assert!(first.image.as_deref().is_some_and(|u| u.starts_with("http://jellyfin.invalid/")));
        assert_eq!(titles[2].image, None);
        assert_eq!(play_params(first), json!({"play": {"id": "0123456789abcdef0123456789abcdef", "ticks": 18_000_000_000u64}}));
    }

    #[test]
    fn a_title_that_could_not_be_played_or_a_strange_address_is_left_out() {
        let text = r#"{"version":1,"items":[
            {"id":"not-a-jellyfin-id","title":"A"},
            {"id":"ABCDEF0123456789ABCDEF0123456789","title":"Capitals"},
            {"id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","title":"  "},
            {"id":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","title":"B","progress":3,"ticks":-5,"image":"file:///etc/passwd","backdrop":"http://x/a b"}
        ]}"#;
        let titles = parse(text);
        assert_eq!(titles.len(), 1);
        assert_eq!((titles[0].progress, titles[0].ticks, titles[0].image.clone(), titles[0].backdrop.clone()), (1.0, 0, None, None));
        assert!(parse("not json").is_empty());
        assert!(parse(r#"{"items":{}}"#).is_empty());
    }

    #[test]
    fn the_picture_waits_as_the_web_setting_says() {
        assert_eq!(picture_after_ms(&json!({"config": {"resumePicture": "off"}})), None);
        assert_eq!(picture_after_ms(&json!({"config": {"resumePicture": "quick"}})), Some(QUICK_MS));
        assert_eq!(picture_after_ms(&json!({"resumePicture": "quick"})), Some(QUICK_MS));
        assert_eq!(picture_after_ms(&Value::Null), Some(NORMAL_MS));
    }

    #[test]
    fn the_shade_darkens_the_left_and_the_bottom_and_leaves_the_top_right() {
        let (left, bottom) = shade_alpha(0.0, 1.0);
        assert!(left > 0.9 && bottom > 0.9);
        assert_eq!(shade_alpha(1.0, 0.0), (0.1, 0.0));
    }

    fn tile(id: &str) -> Tile {
        Tile { app: super::super::Shown { id: id.into(), title: id.into(), icon_file: None, glyph: None, color: None, inside: None }, bg: [0.0; 3], focus: Anim::still(0.0) }
    }

    #[test]
    fn down_from_the_apps_reaches_resume_then_live_tv_and_ok_plays_the_title() {
        let mut home = Home::new();
        home.tiles = ["a", "b", "c"].iter().map(|id| tile(id)).collect();
        home.bar_count = 3;
        let title = |id: &str| Title { id: id.repeat(32), title: id.into(), subtitle: String::new(), progress: 0.5, ticks: 0, image: None, backdrop: None };
        home.resume.shown = ["a", "b"].iter().map(|id| Shown { title: title(id), tile: tile(id) }).collect();
        let shown = |id: &str| LiveShown { id: id.into(), number: String::new(), name: id.into(), logo: None, now: None, next: None, loading: false };
        home.live = [GUIDE_TILE, "1_41_1"].iter().map(|id| LiveTile { shown: shown(id), tile: tile(id) }).collect();
        home.engaged = true;
        home.react(Key::Right);
        home.react(Key::Right);
        home.react(Key::Down);
        assert_eq!(home.resume_focus().map(|t| t.title.as_str()), Some("b"));
        assert_eq!(home.react(Key::Ok), Some(Action::Resume("b".repeat(32))));
        assert!(!home.live_focused());
        home.react(Key::Down);
        assert_eq!(home.resume_focus(), None);
        assert_eq!(home.react(Key::Ok), Some(Action::Channel("1_41_1".into())));
        home.react(Key::Up);
        assert_eq!(home.resume_focus().map(|t| t.title.as_str()), Some("b"));
        home.react(Key::Up);
        assert_eq!(home.react(Key::Ok), Some(Action::Open("b".into())));
    }
}
