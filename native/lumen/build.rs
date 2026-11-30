use std::env;
use std::path::PathBuf;

fn main() {
    let sdl_include = env::var("LUMEN_SDL_INCLUDE").unwrap_or_else(|_| "/usr/include/SDL2".into());
    let webos = env::var_os("CARGO_FEATURE_WEBOS").is_some();
    let out = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let mut sources = vec!["src/abi_check.c", "src/text.c", "src/http.c", "src/local_time.c"];
    let mut c = cc::Build::new();
    c.include(&sdl_include).define("_REENTRANT", None).cargo_metadata(false);
    if webos {
        let sysroot = env::var("LUMEN_SYSROOT").expect("LUMEN_SYSROOT is the webOS SDK's sysroot");
        c.define("LUMEN_WEBOS", None);
        for include in ["usr/include/glib-2.0", "usr/lib/glib-2.0/include", "usr/include", "usr/include/freetype2"] {
            c.include(format!("{sysroot}/{include}"));
        }
        sources.extend(["src/webos_shell.c", "src/getauxval_missing_from_sdk_libc.c", "src/luna.c"]);
        let stood_in = cc::Build::new()
            .get_compiler()
            .to_command()
            .args(["-shared", "-nostdlib", "-Wl,-soname,libharfbuzz.so.0", "src/harfbuzz_missing_from_sdk.c", "-o"])
            .arg(out.join("libharfbuzz.so"))
            .status()
            .expect("the SDK compiler runs");
        assert!(stood_in.success(), "src/harfbuzz_missing_from_sdk.c did not link");
    } else {
        c.include("/usr/include/freetype2");
    }
    c.files(&sources).compile("lumen_c");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static:+whole-archive=lumen_c");
    println!("cargo:rustc-link-lib=harfbuzz");
    println!("cargo:rustc-link-lib=freetype");
    println!("cargo:rustc-link-lib=curl");
    if webos {
        for library in ["wayland-webos-client", "wayland-client", "luna-service2", "glib-2.0"] {
            println!("cargo:rustc-link-lib={library}");
        }
        println!("cargo:rerun-if-changed=src/harfbuzz_missing_from_sdk.c");
    }
    plugins_list(&out);
    for source in sources {
        println!("cargo:rerun-if-changed={source}");
    }
    println!("cargo:rerun-if-env-changed=LUMEN_SDL_INCLUDE");
    println!("cargo:rerun-if-env-changed=LUMEN_SYSROOT");
}

/// Writes plugins_list.rs (src/plugins.rs): with the feature `plugins`, the crate at LUMEN_NATIVE_PLUGINS or at the link `plugins` is built
/// in as a module (its src/lib.rs, which has `pub fn plugin() -> Arc<dyn LumenPlugin>`); without it, no plugin. The plugin is a module,
/// not a Cargo dependency, so Cargo.lock and a clone without the link stay the same: it may use only Lumen's own dependencies
/// (lumen-plugin-api, serde, serde_json).
fn plugins_list(out: &std::path::Path) {
    println!("cargo:rerun-if-env-changed=LUMEN_NATIVE_PLUGINS");
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let list = if env::var_os("CARGO_FEATURE_PLUGINS").is_some() {
        let dir = match env::var("LUMEN_NATIVE_PLUGINS") {
            Ok(dir) if !dir.is_empty() && dir != "1" => PathBuf::from(dir),
            _ => manifest.join("plugins"),
        };
        let lib = dir.join("src/lib.rs");
        assert!(lib.is_file(), "the feature `plugins` builds in the crate at {} (the link native/lumen/plugins, or LUMEN_NATIVE_PLUGINS), and it has no src/lib.rs", dir.display());
        println!("cargo:rerun-if-changed={}", dir.join("src").display());
        format!(
            "#[path = {:?}]\n#[allow(dead_code)]\nmod plugin_0;\n\npub fn installed() -> Vec<std::sync::Arc<dyn lumen_plugin_api::LumenPlugin>> {{\n    vec![plugin_0::plugin()]\n}}\n",
            lib.display().to_string()
        )
    } else {
        "pub fn installed() -> Vec<std::sync::Arc<dyn lumen_plugin_api::LumenPlugin>> {\n    Vec::new()\n}\n".to_string()
    };
    std::fs::write(out.join("plugins_list.rs"), list).expect("plugins_list.rs written");
}
