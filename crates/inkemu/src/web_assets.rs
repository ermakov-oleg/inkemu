//! The page files the daemon serves, embedded at compile time from `web/`.
use std::sync::LazyLock;

macro_rules! page_files {
    ($($path:literal),* $(,)?) => {
        &[$(($path, include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/", $path)))),*]
    };
}

/// `web/`-relative path and bytes; `index.html` is served through [`index`].
const FILES: &[(&str, &[u8])] = page_files![
    "index.html",
    "style.css",
    "js/app.js",
    "js/core.js",
    "js/daemon.js",
    "js/github.js",
    "js/net.js",
    "js/pointer.js",
    "js/sources.js",
    "js/worker.js",
    "vendor/fflate.mjs",
];

/// The `web/`-relative paths of the embedded files.
#[cfg(test)]
pub(crate) fn names() -> impl Iterator<Item = &'static str> {
    FILES.iter().map(|(name, _)| *name)
}

fn raw_index() -> &'static str {
    let (_, bytes) = FILES
        .iter()
        .find(|(name, _)| *name == "index.html")
        .expect("index.html is listed");
    std::str::from_utf8(bytes).expect("index.html is UTF-8")
}

const LANG: &str = r#"<html lang="en">"#;

/// `index.html` marked so the page talks to this daemon instead of loading the Wasm core.
fn index() -> &'static [u8] {
    static MARKED: LazyLock<String> = LazyLock::new(|| {
        raw_index().replacen(LANG, r#"<html lang="en" data-backend="daemon">"#, 1)
    });
    MARKED.as_bytes()
}

/// The content type and bytes of a page file at a URL path (no query), or None.
pub(crate) fn page_file(path: &str) -> Option<(&'static str, &'static [u8])> {
    let rel = match path {
        "/" | "/index.html" => return Some((content_type("index.html"), index())),
        p => p.strip_prefix('/')?,
    };
    FILES
        .iter()
        .find(|(name, _)| *name == rel)
        .map(|(name, bytes)| (content_type(name), *bytes))
}

fn content_type(name: &str) -> &'static str {
    match name.rsplit_once('.').map_or("", |(_, ext)| ext) {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        _ => "text/javascript; charset=utf-8",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn index_has_exactly_one_lang_tag_to_mark() {
        assert_eq!(raw_index().matches(LANG).count(), 1);
        let marked = std::str::from_utf8(index()).unwrap();
        assert!(marked.contains(r#"<html lang="en" data-backend="daemon">"#));
        assert!(!marked.contains(LANG));
    }

    #[test]
    fn every_page_file_in_web_is_embedded() {
        let web = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web");
        let names = |dir: &str| -> Vec<String> {
            std::fs::read_dir(web.join(dir))
                .unwrap()
                .map(|e| e.unwrap())
                .filter(|e| e.file_type().unwrap().is_file())
                .map(|e| e.file_name().into_string().unwrap())
                .collect()
        };
        let mut wanted: Vec<String> = names(".")
            .into_iter()
            .filter(|n| n.ends_with(".html") || n.ends_with(".css"))
            .collect();
        wanted.extend(
            names("js")
                .into_iter()
                .filter(|n| n.ends_with(".js"))
                .map(|n| format!("js/{n}")),
        );
        wanted.extend(
            names("vendor")
                .into_iter()
                .filter(|n| n.ends_with(".mjs"))
                .map(|n| format!("vendor/{n}")),
        );
        let listed: Vec<&str> = FILES.iter().map(|(n, _)| *n).collect();
        for name in &wanted {
            assert!(
                listed.contains(&name.as_str()),
                "web/{name} is not embedded"
            );
        }
        assert!(wanted.len() >= 10, "{wanted:?}");
    }

    #[test]
    fn page_files_and_their_types() {
        assert_eq!(page_file("/").unwrap(), page_file("/index.html").unwrap());
        assert_eq!(page_file("/").unwrap().0, "text/html; charset=utf-8");
        assert_eq!(
            page_file("/style.css").unwrap().0,
            "text/css; charset=utf-8"
        );
        for js in ["/js/app.js", "/vendor/fflate.mjs"] {
            assert_eq!(page_file(js).unwrap().0, "text/javascript; charset=utf-8");
        }
        for missing in [
            "",
            "index.html",
            "/package.json",
            "/js/protocol.md",
            "/vendor/README",
            "/vendor/fflate.LICENSE",
            "/tests/core.test.mjs",
            "/.nojekyll",
            "/js/../index.html",
            "/js/",
        ] {
            assert!(page_file(missing).is_none(), "{missing}");
        }
    }
}
