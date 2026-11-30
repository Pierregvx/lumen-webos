// The Films & series tile: it opens the web Lumen (com.samrenfrew.lumen) straight on Films & series, or Lumen Native's own Films & series when
// Settings > Films & series > Open Films & series in says so (route.rs, lot I1). It has the web Lumen's own tile id (lumen:media, app/src/config/builtinApps.ts), so the two home screens share its place in
// lumen-config.json's appIds. It shows only while the web Lumen is installed. Back from Films & series comes back here ({"from": ...}).
pub mod discover;
pub mod images;
pub mod lab;
pub mod library;
pub mod pages;
pub mod panels;
pub mod poster;
pub mod route;
pub mod rows;
pub mod screen;
pub mod search;
pub mod sheet;
pub mod tonight;

use crate::i18n::{later, t};
use crate::apps::{App, Icon};
use crate::{bus, note, post, ticks, APP_ID, LAUNCH};
use serde_json::{json, Value};

pub const TILE: &str = "lumen:media";
pub const WEB_LUMEN: &str = "com.samrenfrew.lumen";
const TITLE: &str = later("Films & series");
const COLOR: [f32; 3] = [0.294, 0.227, 0.561];
const FILM: &str = "M4 9.5h16V19H4zM4 9.5l-.6-3.4 15.8-2.8.6 3.4zM7.8 5.6l2.6 3M12.7 4.7l2.6 3";

/** The installed apps, with the Films & series tile after them when the web Lumen is one of them. */
pub fn with_tile(mut apps: Vec<App>) -> Vec<App> {
    if apps.iter().any(|a| a.id == WEB_LUMEN) && !apps.iter().any(|a| a.id == TILE) {
        apps.push(App { id: TILE.into(), title: t(TITLE).into(), icon: Icon::Glyph(FILM), color: Some(COLOR) });
    }
    apps
}

/** The applicationManager/launch payload: the web Lumen on Films & series, told to come back to this app when it is left. */
pub fn launch_payload() -> Value {
    json!({"id": WEB_LUMEN, "params": {"view": "films", "from": APP_ID}})
}

/** The web Lumen on its Settings > Films & series (Jellyfin, Seerr, the picks server, Play in…), which stay in the web Lumen. */
pub fn settings_payload() -> Value {
    json!({"id": WEB_LUMEN, "params": {"view": "settings", "page": "media", "from": APP_ID}})
}

/** Settings > Films & series…: opens that page of the web Lumen, so a lost Jellyfin sign-in can be put back from here. */
pub fn open_settings() {
    note!("open the films & series settings in {}", WEB_LUMEN);
    bus::call(LAUNCH, settings_payload(), 6000, |reply| {
        if let Err(why) = reply {
            note!("films & series settings: {}", why);
            crate::toast(t("The web Lumen did not open").into(), true);
        }
    });
}


/// the web Lumen on Films & series (the tile, set to web)
pub fn open() {
    note!("open films & series in {}", WEB_LUMEN);
    bus::call(LAUNCH, launch_payload(), 6000, |reply| {
        if let Err(why) = reply {
            note!("films & series: {}", why);
            post(|app| app.home.toast(t("Films & series did not open"), true, ticks()));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::listed;
    use serde_json::json;

    #[test]
    fn the_launch_opens_the_web_lumen_on_films_and_series_and_names_this_app_for_the_way_back() {
        let payload = launch_payload();
        assert_eq!(payload, json!({"id": "com.samrenfrew.lumen", "params": {"view": "films", "from": "com.samrenfrew.lumen.native"}}));
        assert_ne!(payload["id"], json!(APP_ID));
        let from = payload["params"]["from"].as_str().unwrap();
        // the web Lumen keeps a from only if it looks like an app id (app/src/lib/launchParams.ts, APP_ID)
        assert!(!from.is_empty() && from.len() <= 128 && from.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)));
    }

    #[test]
    fn the_settings_row_opens_the_web_lumens_films_and_series_page() {
        assert_eq!(settings_payload(), json!({"id": "com.samrenfrew.lumen", "params": {"view": "settings", "page": "media", "from": "com.samrenfrew.lumen.native"}}));
    }

    #[test]
    fn the_tile_shows_only_while_the_web_lumen_is_installed() {
        let with = listed(&json!({"launchPoints": [{"id": "a", "title": "A"}, {"id": WEB_LUMEN, "title": "Lumen"}]}), &[]);
        let ids: Vec<&str> = with.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(&ids[..3], ["a", WEB_LUMEN, TILE]);
        let tile = with.iter().find(|a| a.id == TILE).unwrap();
        assert_eq!((tile.title.as_str(), tile.color), (TITLE, Some(COLOR)));
        assert!(matches!(tile.icon, Icon::Glyph(_)));
        let without = listed(&json!({"launchPoints": [{"id": "a", "title": "A"}]}), &[]);
        assert!(!without.iter().any(|a| a.id == TILE));
    }
}
