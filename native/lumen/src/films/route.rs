// Lot I1 (docs/plans/native-films.md): where Films & series and a play go. Two settings of Settings > Films & series decide
// (settings_films.rs, both web until the owner flips them):
// - Open Films & series in: the home's Films & series tile and the launches `{"view":"films"}` and `{"view":"tonight"}` open Lumen
//   Native's own screens (films/screen.rs, « Ce soir ? » over it), else the web Lumen's, as before I1;
// - Play in: the Resume row's OK, Play or Resume in native Films and the launch `{"play":{"id","ticks"}}` open the native player
//   (player/mod.rs), else the web Lumen plays the title, as before I1.
// A launch's `from` (an app id, as the web's app/src/lib/launchParams.ts reads it) is where Back goes once native Films or the player
// opened by that launch closes; with none, or this app, Back stays on this home. Forwarded to the web Lumen, a launch keeps its `from`, or
// names this app, so the web's Back comes back here.
use super::library::Card;
use crate::home::resume::Title as Resumed;
use crate::i18n::t;
use crate::player::PlayRequest;
use crate::{bus, note, settings_films, App, APP_ID, LAUNCH};
use serde_json::{json, Value};

pub const WEB_LUMEN: &str = super::WEB_LUMEN;
/// Jellyfin's ticks are tenths of a microsecond
const TICKS_PER_S: f64 = 10_000_000.0;

/// Where a tile, a row or a launch goes.
#[derive(Debug, PartialEq)]
pub enum Route {
    /// native Films & series (`tonight`: « Ce soir ? » over it); Back goes to `from`
    Films { tonight: bool, from: Option<String> },
    /// the native player; Back goes to `from` when nothing is under it
    Player { id: String, from_s: Option<f64>, title: String, title_id: Option<String>, from: Option<String> },
    /// the web Lumen, launched with these parameters
    Web(Value),
}

/// Both settings, read once per decision.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Places {
    pub films_native: bool,
    pub play_native: bool,
}

impl Places {
    pub fn now() -> Places {
        let p = settings_films::prefs();
        Places { films_native: p.films_native, play_native: p.play_native }
    }
}

fn app_id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 128 && id.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

fn jellyfin_id_ok(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The app Back returns to: another app's id; this app (or one of its side apps) or none is this home.
fn back_to(params: &Value) -> Option<String> {
    params["from"].as_str().filter(|f| app_id_ok(f) && !f.starts_with(APP_ID)).map(String::from)
}

/// The web Lumen's parameters for a forwarded launch: the same, with its `from`, else this app's id
fn forwarded(mut params: Value, from: Option<&str>) -> Value {
    params["from"] = json!(from.unwrap_or(APP_ID));
    params
}

/// The home's Films & series tile
pub fn of_tile(places: Places) -> Route {
    if places.films_native {
        Route::Films { tonight: false, from: None }
    } else {
        Route::Web(super::launch_payload()["params"].clone())
    }
}

/// OK on a Resume tile: the title from where it was left
pub fn of_resume(places: Places, title: &Resumed) -> Route {
    if places.play_native {
        Route::Player { id: title.id.clone(), from_s: Some(title.ticks as f64 / TICKS_PER_S), title: title.title.clone(), title_id: None, from: None }
    } else {
        Route::Web(crate::home::resume::play_params(title))
    }
}

/// Play or Resume on a title of native Films; none: it is not in the library
pub fn of_card(places: Places, card: &Card) -> Option<Route> {
    let params = super::screen::play_params(card)?;
    if !places.play_native {
        return Some(Route::Web(params));
    }
    let id = params["play"]["id"].as_str()?.to_string();
    let title_id = card.item.as_ref().and_then(|it| it.series_id.clone());
    Some(Route::Player { id, from_s: None, title: card.title.clone(), title_id, from: None })
}

/// A launch's parameters (a cold start or a relaunch); none: not Films & series nor a play, so the other views take it.
pub fn of_launch(places: Places, params: &Value) -> Option<Route> {
    let from = back_to(params);
    let play = &params["play"];
    if play.is_object() {
        let id = play["id"].as_str().filter(|id| jellyfin_id_ok(id))?;
        let ticks = play["ticks"].as_u64()?;
        if !places.play_native {
            return Some(Route::Web(forwarded(json!({"play": {"id": id, "ticks": ticks}}), from.as_deref())));
        }
        return Some(Route::Player { id: id.to_string(), from_s: Some(ticks as f64 / TICKS_PER_S), title: String::new(), title_id: None, from });
    }
    let tonight = match params["view"].as_str() {
        Some("films") => false,
        Some("tonight") => true,
        _ => return None,
    };
    if !places.films_native {
        return Some(Route::Web(forwarded(json!({"view": if tonight { "tonight" } else { "films" }}), from.as_deref())));
    }
    Some(Route::Films { tonight, from })
}

impl App {
    /// a launch for Films & series or a play: true when it was taken here. Any launch forgets the way back of the one before.
    pub fn films_launched(&mut self, params: &Value) -> bool {
        self.films_from = None;
        let Some(route) = of_launch(Places::now(), params) else { return false };
        note!("launch {}: {:?}", params, route);
        self.apply_view(None);
        self.go(route);
        true
    }

    /// OK on the home's Films & series tile
    pub fn open_films_tile(&mut self) {
        match of_tile(Places::now()) {
            Route::Web(_) => super::open(),
            route => self.go(route),
        }
    }

    /// OK on a Resume tile
    pub fn resume_route(&mut self, title: &Resumed) {
        self.go(of_resume(Places::now(), title));
    }

    /// Play or Resume in native Films: the native player over the screen (its pictures let go), else the web Lumen
    pub fn play_card(&mut self, card: &Card) {
        let Some(route) = of_card(Places::now(), card) else {
            return crate::toast(t("This title is not in the library").to_string(), true);
        };
        if let Some(f) = self.films.as_mut() {
            f.let_go(&mut self.draw.gfx);
        }
        self.go(route);
    }

    pub fn go(&mut self, route: Route) {
        match route {
            Route::Films { tonight, from } => {
                self.films_from = from;
                if tonight {
                    self.open_tonight();
                } else {
                    self.open_films();
                }
            }
            Route::Player { id, from_s, title, title_id, from } => {
                if from.is_some() {
                    self.films_from = from;
                }
                note!("play {} here", id);
                self.open_player(PlayRequest::Ask { id, from_s, title, title_id });
            }
            Route::Web(params) => {
                note!("films: the web Lumen with {}", params);
                bus::call(LAUNCH, json!({"id": WEB_LUMEN, "params": params}), 6000, |reply| {
                    if let Err(why) = reply {
                        note!("films: the web Lumen: {why}");
                        crate::toast(t("Lumen did not open").to_string(), true);
                    }
                });
            }
        }
        self.redraw = true;
    }

    /// native Films or the player closed with nothing of ours under it: back to the app that launched it, if one did
    pub fn films_back(&mut self) {
        if self.films.is_some() || self.player.is_some() {
            return;
        }
        let Some(id) = self.films_from.take() else { return };
        note!("films: back to {}", id);
        bus::call(LAUNCH, json!({"id": id}), 6000, move |reply| {
            if let Err(why) = reply {
                note!("films: back to {id}: {why}");
            }
        });
    }
}

/// the host shot's `natively`: both settings on Lumen Native in the shot's own store
pub fn set_native_for_shot() {
    let p = settings_films::Prefs { films_native: true, play_native: true, ..settings_films::prefs() };
    crate::store::write(settings_films::PREFS_FILE, p.text().as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::films::library::fixture;

    const ID: &str = "0123456789abcdef0123456789abcdef";
    const WEB: Places = Places { films_native: false, play_native: false };
    const NATIVE: Places = Places { films_native: true, play_native: true };

    fn resumed(ticks: u64) -> Resumed {
        Resumed { id: ID.into(), title: "F".into(), subtitle: String::new(), progress: 0.5, ticks, image: None, backdrop: None }
    }

    #[test]
    fn set_to_web_the_tile_and_the_resume_row_open_the_web_lumen_as_before() {
        assert_eq!(of_tile(WEB), Route::Web(json!({"view": "films", "from": APP_ID})));
        assert_eq!(of_resume(WEB, &resumed(18_000_000_000)), Route::Web(json!({"play": {"id": ID, "ticks": 18_000_000_000u64}})));
    }

    #[test]
    fn set_to_native_the_tile_opens_native_films_and_resume_the_native_player_where_it_was_left() {
        assert_eq!(of_tile(NATIVE), Route::Films { tonight: false, from: None });
        assert_eq!(of_resume(NATIVE, &resumed(18_000_000_000)), Route::Player { id: ID.into(), from_s: Some(1800.0), title: "F".into(), title_id: None, from: None });
    }

    #[test]
    fn the_two_settings_are_apart() {
        let films_only = Places { films_native: true, play_native: false };
        assert_eq!(of_tile(films_only), Route::Films { tonight: false, from: None });
        assert!(matches!(of_resume(films_only, &resumed(0)), Route::Web(_)));
        let play_only = Places { films_native: false, play_native: true };
        assert!(matches!(of_tile(play_only), Route::Web(_)));
        assert!(matches!(of_resume(play_only, &resumed(0)), Route::Player { .. }));
    }

    #[test]
    fn each_launch_opens_its_native_screen_with_the_way_back() {
        let from = Some("youtube.leanback.v4".to_string());
        assert_eq!(of_launch(NATIVE, &json!({"view": "films", "from": "youtube.leanback.v4"})), Some(Route::Films { tonight: false, from: from.clone() }));
        assert_eq!(of_launch(NATIVE, &json!({"view": "tonight"})), Some(Route::Films { tonight: true, from: None }));
        assert_eq!(
            of_launch(NATIVE, &json!({"play": {"id": ID, "ticks": 600_000_000}, "from": "youtube.leanback.v4"})),
            Some(Route::Player { id: ID.into(), from_s: Some(60.0), title: String::new(), title_id: None, from })
        );
        // this app, its side apps or a strange from: Back stays on this home
        for odd in [APP_ID, "com.samrenfrew.lumen.native.saver", "a b", ""] {
            assert_eq!(of_launch(NATIVE, &json!({"view": "films", "from": odd})), Some(Route::Films { tonight: false, from: None }));
        }
    }

    #[test]
    fn set_to_web_each_launch_goes_on_to_the_web_lumen_with_its_way_back() {
        assert_eq!(of_launch(WEB, &json!({"view": "films"})), Some(Route::Web(json!({"view": "films", "from": APP_ID}))));
        assert_eq!(of_launch(WEB, &json!({"view": "tonight", "from": "netflix"})), Some(Route::Web(json!({"view": "tonight", "from": "netflix"}))));
        assert_eq!(of_launch(WEB, &json!({"play": {"id": ID, "ticks": 5}})), Some(Route::Web(json!({"play": {"id": ID, "ticks": 5}, "from": APP_ID}))));
    }

    #[test]
    fn other_launches_and_a_bad_play_are_not_films() {
        for params in [json!({}), json!({"view": "guide"}), json!({"view": "films-native"}), json!({"view": "ambient", "from": "x"}), Value::Null] {
            assert_eq!(of_launch(NATIVE, &params), None, "{params}");
            assert_eq!(of_launch(WEB, &params), None, "{params}");
        }
        for play in [json!({"id": "nope", "ticks": 0}), json!({"id": ID.to_uppercase(), "ticks": 0}), json!({"id": ID, "ticks": -1}), json!({"id": ID})] {
            assert_eq!(of_launch(NATIVE, &json!({ "play": play })), None, "{play}");
        }
    }

    #[test]
    fn play_in_native_films_goes_to_the_native_player_or_the_web_lumen() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/films");
        let lib = fixture(dir);
        let card = lib.iter().flat_map(|r| r.cards.iter()).find(|c| super::super::screen::play_params(c).is_some()).expect("a playable card");
        let params = super::super::screen::play_params(card).unwrap();
        assert_eq!(of_card(WEB, card), Some(Route::Web(params.clone())));
        match of_card(NATIVE, card) {
            Some(Route::Player { id, from_s: None, title, from: None, .. }) => assert_eq!((id.as_str(), title.as_str()), (params["play"]["id"].as_str().unwrap(), card.title.as_str())),
            other => panic!("{other:?}"),
        }
    }
}
