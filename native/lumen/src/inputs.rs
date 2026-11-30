use crate::bus;
use crate::draw::Decoded;
use serde_json::{json, Value};
use std::sync::Mutex;

const INPUT_STATUS: &str = "luna://com.webos.service.eim/getAllInputStatus";
const APP_LOAD_STATUS: &str = "luna://com.webos.applicationManager/getAppLoadStatus";
const LIVE_TV_APP: &str = "com.webos.app.livetv";
const LIVE_TV_ICON: &str = "tv.png";
const STAND_IN_ICON: &str = "hdmigeneric.png";
/// A home tile for an input with something plugged in is `input:<its app id>`, as in the web app.
pub const TILE_PREFIX: &str = "input:";
/// The web app's `.tile__image--glyph`: the icon at 64% of the tile, brightened 2.4 times.
const TILE_ICON_SHARE: f32 = 0.64;
const TILE_ICON_LIGHTEN: f32 = 2.4;

#[derive(Clone, PartialEq, Debug)]
pub struct Input {
    pub app_id: String,
    pub label: String,
    pub icon: String,
    pub connected: bool,
}

static LAST: Mutex<Option<Vec<Input>>> = Mutex::new(None);

fn plain_icon_name(name: &str) -> bool {
    name.ends_with(".png") && !name.starts_with('.') && name.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

pub fn from_tv(input_status: &Value, has_tuner: bool) -> Vec<Input> {
    let mut devices: Vec<&Value> = input_status["devices"].as_array().map(|d| d.iter().collect()).unwrap_or_default();
    devices.retain(|d| d["appId"].as_str().is_some_and(|s| !s.is_empty()) && d["label"].as_str().is_some_and(|s| !s.is_empty()));
    devices.sort_by_key(|d| d["port"].as_i64().unwrap_or(0));
    let live_tv = has_tuner.then(|| Input { app_id: LIVE_TV_APP.into(), label: crate::i18n::t("Live TV").into(), icon: LIVE_TV_ICON.into(), connected: true });
    live_tv
        .into_iter()
        .chain(devices.into_iter().map(|d| Input {
            app_id: d["appId"].as_str().unwrap_or("").to_string(),
            label: d["label"].as_str().unwrap_or("").to_string(),
            icon: d["icon"].as_str().filter(|name| plain_icon_name(name)).unwrap_or(STAND_IN_ICON).to_string(),
            connected: d["connected"].as_bool() != Some(false),
        }))
        .collect()
}

pub fn chosen(all: &[Input], ids: &[String]) -> Vec<Input> {
    if ids.is_empty() {
        return all.to_vec();
    }
    ids.iter().filter_map(|id| all.iter().find(|input| &input.app_id == id).cloned()).collect()
}

/// The inputs that get a tile at the end of the apps (Settings > Home Screen > Plugged-in inputs, on unless
/// switched off): every input with something plugged in, Live TV included, as the web app shows them, less any
/// that is already on the row as an app.
pub fn plugged_in(all: &[Input], on_the_row: &[String]) -> Vec<Input> {
    all.iter().filter(|input| input.connected && !on_the_row.contains(&input.app_id)).cloned().collect()
}

/// The home tiles for the plugged-in inputs (see `plugged_in`), from the last read of the TV's inputs.
pub fn home_tiles(app_dir: &str, on_the_row: &[String]) -> Vec<crate::home::Shown> {
    let icon_file = |name: &str| {
        let path = format!("{app_dir}/icons/inputs/{name}");
        if std::fs::metadata(&path).is_ok() { path } else { format!("{app_dir}/icons/inputs/{STAND_IN_ICON}") }
    };
    plugged_in(&last_read().unwrap_or_default(), on_the_row)
        .into_iter()
        .map(|input| crate::home::Shown { id: format!("{TILE_PREFIX}{}", input.app_id), icon_file: Some(icon_file(&input.icon)), title: input.label, glyph: None, color: None, inside: None })
        .collect()
}

/// The app to open for a tile's id, when the tile is a plugged-in input's.
pub fn app_of_tile(tile_id: &str) -> Option<&str> {
    tile_id.strip_prefix(TILE_PREFIX).filter(|id| !id.is_empty())
}

/// An input's tile face: the TV's input icon centred on a square the tile's height, at 64% and brightened, so it
/// reads on the plain tile colour like the web app's.
pub fn tile_picture(icon: &Decoded, size: usize) -> Decoded {
    let mut rgba = vec![0u8; size * size * 4];
    let drawn = ((size as f32 * TILE_ICON_SHARE) as usize).max(1);
    let at = (size - drawn.min(size)) / 2;
    let (sw, sh) = (icon.w.max(1) as usize, icon.h.max(1) as usize);
    if icon.rgba.len() < sw * sh * 4 {
        return Decoded { rgba, w: size as i32, h: size as i32 };
    }
    let fit = (drawn as f32 / sw as f32).min(drawn as f32 / sh as f32);
    let (dw, dh) = ((sw as f32 * fit) as usize, (sh as f32 * fit) as usize);
    let (left, top) = (at + (drawn - dw) / 2, at + (drawn - dh) / 2);
    for y in 0..dh {
        for x in 0..dw {
            let fx = ((x as f32 + 0.5) / fit - 0.5).clamp(0.0, (sw - 1) as f32);
            let fy = ((y as f32 + 0.5) / fit - 0.5).clamp(0.0, (sh - 1) as f32);
            let (x0, y0) = (fx as usize, fy as usize);
            let (x1, y1) = ((x0 + 1).min(sw - 1), (y0 + 1).min(sh - 1));
            let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
            let px = |x: usize, y: usize, c: usize| icon.rgba[(y * sw + x) * 4 + c] as f32;
            let mut out = [0u8; 4];
            let alpha = |x: usize, y: usize| px(x, y, 3);
            let weights = [((x0, y0), (1.0 - tx) * (1.0 - ty)), ((x1, y0), tx * (1.0 - ty)), ((x0, y1), (1.0 - tx) * ty), ((x1, y1), tx * ty)];
            let a: f32 = weights.iter().map(|((x, y), w)| alpha(*x, *y) * w).sum();
            if a > 0.0 {
                for (c, slot) in out.iter_mut().take(3).enumerate() {
                    let premultiplied: f32 = weights.iter().map(|((x, y), w)| px(*x, *y, c) * alpha(*x, *y) * w).sum();
                    *slot = (premultiplied / a * TILE_ICON_LIGHTEN).min(255.0) as u8;
                }
            }
            out[3] = a.round().min(255.0) as u8;
            rgba[((top + y) * size + left + x) * 4..][..4].copy_from_slice(&out);
        }
    }
    Decoded { rgba, w: size as i32, h: size as i32 }
}

pub fn last_read() -> Option<Vec<Input>> {
    LAST.lock().ok().and_then(|last| last.clone())
}

pub fn read(then: impl FnOnce(Result<Vec<Input>, String>) + Send + 'static) {
    bus::call(APP_LOAD_STATUS, json!({"appId": LIVE_TV_APP}), 4000, move |tuner| {
        let has_tuner = tuner.is_ok_and(|r| r["exist"].as_bool() == Some(true));
        bus::call(INPUT_STATUS, json!({}), 4000, move |reply| {
            let read = reply.map(|status| from_tv(&status, has_tuner));
            if let (Ok(list), Ok(mut last)) = (&read, LAST.lock()) {
                *last = Some(list.clone());
            }
            then(read);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_tv_comes_first_then_the_inputs_by_port_with_a_stand_in_icon_for_an_odd_one() {
        let status = json!({"returnValue": true, "devices": [
            {"id": "HDMI_3", "label": "HDMI 3", "port": 3, "appId": "com.webos.app.hdmi3", "icon": "HDMI_3.png"},
            {"id": "HDMI_1", "label": "Chromecast", "port": 1, "appId": "com.webos.app.hdmi1", "icon": "HDMI_1.png"},
            {"id": "HDMI_2", "label": "Odd", "port": 2, "appId": "com.webos.app.hdmi2", "icon": "../../x.png"},
            {"id": "AV_1", "label": "", "port": 4, "appId": "com.webos.app.av1"}
        ]});
        let read = from_tv(&status, true);
        let names: Vec<(&str, &str)> = read.iter().map(|i| (i.label.as_str(), i.icon.as_str())).collect();
        assert_eq!(names, [("Live TV", "tv.png"), ("Chromecast", "HDMI_1.png"), ("Odd", "hdmigeneric.png"), ("HDMI 3", "HDMI_3.png")]);
        assert_eq!(from_tv(&status, false)[0].label, "Chromecast");
    }

    #[test]
    fn the_home_row_gets_the_plugged_in_inputs_live_tv_included_but_not_one_already_there_as_an_app() {
        let status: Value = serde_json::from_str(include_str!("../fixtures/getAllInputStatus.json")).unwrap();
        let all = from_tv(&status, true);
        assert_eq!(all.iter().map(|i| i.connected).collect::<Vec<_>>(), [true, true, true, true, false]);
        let ids = |list: Vec<Input>| list.into_iter().map(|i| i.app_id).collect::<Vec<_>>();
        assert_eq!(ids(plugged_in(&all, &[])), ["com.webos.app.livetv", "com.webos.app.hdmi1", "com.webos.app.hdmi2", "com.webos.app.hdmi3"]);
        assert_eq!(ids(plugged_in(&all, &["com.webos.app.livetv".into(), "com.webos.app.hdmi2".into()])), ["com.webos.app.hdmi1", "com.webos.app.hdmi3"]);
        let unsaid = from_tv(&json!({"devices": [{"label": "Old TV", "port": 1, "appId": "com.webos.app.hdmi1"}]}), false);
        assert!(unsaid[0].connected, "an input the TV says nothing about counts as plugged in, as in the web app");
    }

    #[test]
    fn an_input_tile_opens_its_input_and_other_tiles_are_not_inputs() {
        assert_eq!(app_of_tile("input:com.webos.app.hdmi1"), Some("com.webos.app.hdmi1"));
        assert_eq!(app_of_tile("input:"), None);
        assert_eq!(app_of_tile("com.webos.app.hdmi1"), None);
    }

    #[test]
    fn an_input_tiles_icon_sits_in_the_middle_brightened_and_the_edges_stay_clear() {
        let icon = Decoded { rgba: [100u8, 100, 100, 255].repeat(10 * 10), w: 10, h: 10 };
        let face = tile_picture(&icon, 100);
        assert_eq!((face.w, face.h), (100, 100));
        let at = |x: usize, y: usize| &face.rgba[(y * 100 + x) * 4..][..4];
        assert_eq!(at(50, 50), [240, 240, 240, 255]);
        assert_eq!(at(5, 50)[3], 0);
        assert_eq!(at(50, 95)[3], 0);
        assert_eq!(tile_picture(&Decoded { rgba: Vec::new(), w: 4, h: 4 }, 8).rgba, vec![0u8; 8 * 8 * 4]);
    }

    #[test]
    fn the_inputs_chosen_in_settings_show_in_their_order_and_all_show_when_none_are_chosen() {
        let all = from_tv(&json!({"devices": [
            {"label": "One", "port": 1, "appId": "com.webos.app.hdmi1"},
            {"label": "Two", "port": 2, "appId": "com.webos.app.hdmi2"}
        ]}), true);
        let ids = |list: Vec<Input>| list.into_iter().map(|i| i.app_id).collect::<Vec<_>>();
        assert_eq!(ids(chosen(&all, &[])), ["com.webos.app.livetv", "com.webos.app.hdmi1", "com.webos.app.hdmi2"]);
        assert_eq!(ids(chosen(&all, &["com.webos.app.hdmi2".into(), "gone".into(), "com.webos.app.livetv".into()])), ["com.webos.app.hdmi2", "com.webos.app.livetv"]);
    }
}
