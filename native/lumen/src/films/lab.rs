// A test scene for the Films & series pictures and text (images.rs, layout.rs), seen only in a host shot: `host-shot.sh out.png films-lab`.
// A backdrop under a shade, a title, an overview wrapped to three lines, plugin labels with their marks, and a row of posters with the
// first one focused. The pictures come from fixtures/films through the same worker and GPU cache as on the TV; the log gives the GPU memory
// the scene holds.
use super::images::{Images, Kind};
use crate::draw::{Draw, Style};
use crate::ffi::*;
use crate::gfx::{Tex, DESIGN_H, DESIGN_W};
use crate::layout::{label, Layout};
use std::ffi::CString;
use std::time::{Duration, Instant};

const INK: [f32; 3] = [0.96, 0.96, 0.97];
const DIM: [f32; 3] = [0.74, 0.75, 0.78];
const TITLE: Style = Style { px: 64, weight: "700", spacing_em: -0.01, feature: "", ink: INK, shadows: &[] };
const FACTS: Style = Style { px: 26, weight: "500", spacing_em: 0.0, feature: "", ink: DIM, shadows: &[] };
const OVERVIEW: Style = Style { px: 28, weight: "400", spacing_em: 0.0, feature: "", ink: INK, shadows: &[] };
const LABEL: Style = Style { px: 24, weight: "600", spacing_em: 0.0, feature: "", ink: INK, shadows: &[] };
const POSTER_LABEL: Style = Style { px: 22, weight: "500", spacing_em: 0.0, feature: "", ink: DIM, shadows: &[] };

const LEFT: f32 = 120.0;
const OVERVIEW_W: f32 = 900.0;
const OVERVIEW_LINE: f32 = 40.0;
const POSTER_W: f32 = 200.0;
const POSTER_H: f32 = 300.0;
const POSTER_GAP: f32 = 34.0;
const POSTERS_TOP: f32 = 690.0;
const FOCUS_SCALE: f32 = 1.1;
const SETTLE_MOST: Duration = Duration::from_secs(10);

const NAME: &str = "Dune : deuxième partie";
const FACTS_LINE: &str = "2024 · 2\u{a0}h\u{a0}46 · Science-fiction · 4K · Dolby\u{a0}Vision · VF";
const OVERVIEW_TEXT: &str = "Paul Atréides s'allie à Chani et aux Fremen pour mener la révolte contre ceux qui ont anéanti sa famille. Hanté par de \
    sombres prémonitions, il se trouve confronté au plus grand des dilemmes : choisir entre l'amour de sa vie et le destin de l'univers. \
    Pendant ce temps, l'empereur et les Harkonnen préparent une riposte anticonstitutionnellement démesurée, et rien ne garantit que \
    la prophétie dise vrai.";
const LABELS: [&str; 3] = ["⚡ Préparer", "🌙 Cette nuit", "🤫 Pas pour moi"];
const POSTERS: [(&str, &str); 8] = [
    ("a", "Dune"),
    ("b", "Le Comte de Monte-Cristo"),
    ("c", "Anatomie d'une chute"),
    ("d", "Amélie"),
    ("e", "Oppenheimer"),
    ("f", "Les Trois Mousquetaires : D'Artagnan"),
    ("g", "Perfect Days"),
    ("h", "Past Lives"),
];

pub struct FilmsLab {
    images: Images<Tex>,
    layout: Layout,
    dir: String,
}

impl FilmsLab {
    pub fn new() -> FilmsLab {
        let dir = std::env::var("LUMEN_FIXTURES").unwrap_or_else(|_| "fixtures".into());
        FilmsLab { images: Images::new(), layout: Layout::new(), dir: format!("{dir}/films") }
    }

    pub fn draw(&mut self, d: &mut Draw) {
        d.gfx.into_screen();
        unsafe {
            glClearColor(0.0, 0.0, 0.0, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
            glDisable(GL_BLEND);
        }
        if let Some(backdrop) = self.images.get(&format!("{}/backdrop.jpg", self.dir), Kind::Backdrop, DESIGN_W, DESIGN_H, 1.0) {
            d.picture(backdrop, 0.0, 0.0, DESIGN_W, DESIGN_H, 1.0);
        }
        unsafe {
            glEnable(GL_BLEND);
            glBlendFuncSeparate(GL_ONE, GL_ONE_MINUS_SRC_ALPHA, GL_ZERO, GL_ONE);
        }
        d.fill(0.0, 0.0, DESIGN_W, DESIGN_H, 0.0, [0.0, 0.0, 0.0, 0.55]);

        if let Some(t) = d.text(NAME, &TITLE) {
            t.draw(d, LEFT, 170.0, 1.0);
        }
        let facts = self.layout.fit(&d.fonts, FACTS_LINE, &FACTS, OVERVIEW_W);
        if let Some(t) = d.text(&facts, &FACTS) {
            t.draw(d, LEFT, 222.0, 1.0);
        }
        self.layout.draw_wrapped(d, OVERVIEW_TEXT, &OVERVIEW, LEFT, 290.0, OVERVIEW_LINE, OVERVIEW_W, 3, 1.0);

        let mut x = LEFT;
        for text in LABELS {
            let (mark, words) = label(text);
            let tw = self.layout.width(&d.fonts, &words, &LABEL);
            let w = tw + 56.0 + if mark.is_some() { 34.0 } else { 0.0 };
            d.fill(x, 450.0, w, 56.0, 28.0, [0.18, 0.18, 0.2, 0.85]);
            let mut tx = x + 28.0;
            if let Some(mark) = mark {
                let glyph = d.glyph(mark.path, 26, 2.2);
                d.inked_picture(glyph, tx, 465.0, 26.0, 26.0, [INK[0], INK[1], INK[2], 1.0]);
                tx += 34.0;
            }
            if let Some(t) = d.text(&words, &LABEL) {
                t.draw(d, tx, 486.0, 1.0);
            }
            x += w + 18.0;
        }

        for (n, (file, name)) in POSTERS.iter().enumerate() {
            let focused = n == 0;
            let scale = if focused { FOCUS_SCALE } else { 1.0 };
            let (w, h) = (POSTER_W * scale, POSTER_H * scale);
            let x = LEFT + n as f32 * (POSTER_W + POSTER_GAP) - (w - POSTER_W) / 2.0;
            let y = POSTERS_TOP - (h - POSTER_H) / 2.0;
            match self.images.get(&format!("{}/poster-{file}.jpg", self.dir), Kind::Poster, POSTER_W, POSTER_H, FOCUS_SCALE) {
                Some(poster) => d.picture(poster, x, y, w, h, 1.0),
                None => d.fill(x, y, w, h, 12.0, [0.25, 0.25, 0.28, 1.0]),
            }
            if focused {
                let name = self.layout.wrap(&d.fonts, name, &POSTER_LABEL, POSTER_W + POSTER_GAP - 8.0, 2);
                for (k, line) in name.iter().enumerate() {
                    if let Some(t) = d.text(line, &POSTER_LABEL) {
                        t.draw(d, x, y + h + 34.0 + k as f32 * 28.0, 1.0);
                    }
                }
            }
        }
    }

    /// Drawn again until every picture has come (the worker fetches and decodes them), or SETTLE_MOST
    fn settle(&mut self, d: &mut Draw) {
        let began = Instant::now();
        loop {
            self.draw(d);
            d.pictures.next_frame();
            if !self.images.frame_done(&mut d.gfx) || began.elapsed() > SETTLE_MOST {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        // one more round, for pictures that came in the last frame
        self.draw(d);
        while self.images.frame_done(&mut d.gfx) {}
    }
}

fn rss_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status").ok().and_then(|s| s.lines().find(|l| l.starts_with("VmRSS:")).and_then(|l| l.split_whitespace().nth(1)?.parse().ok())).unwrap_or(0)
}

/// `lumen --shot <out.png> films-lab`: the scene, its pictures settled, saved as a PNG; the GPU memory it holds goes to the log.
pub fn shot(d: &mut Draw, out: Option<&str>) -> i32 {
    let Some(out) = out else { return 2 };
    let mut lab = FilmsLab::new();
    lab.settle(d);
    lab.draw(d);
    unsafe { glFinish() };
    let (posters, backdrops) = lab.images.bytes();
    crate::note!(
        "films lab: {} pictures, posters {} kB, backdrops {} kB, text and marks {} kB ({} pictures), rss {} kB",
        lab.images.count(),
        posters / 1024,
        backdrops / 1024,
        d.pictures.bytes() / 1024,
        d.pictures.count(),
        rss_kb()
    );
    let shot = d.gfx.read_screen();
    let saved = !shot.is_null() && unsafe { IMG_SavePNG(shot, CString::new(out).unwrap_or_default().as_ptr()) } == 0;
    println!("{} {}", if saved { "saved" } else { "could not save" }, out);
    lab.images.let_go_all(&mut d.gfx);
    crate::note!("films lab: let go, {} pictures left", lab.images.count());
    if saved {
        0
    } else {
        1
    }
}
