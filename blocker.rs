use adblock::{Engine, lists::{FilterSet, ParseOptions}, request::Request};
use std::{fs, path::PathBuf};

const LISTS: [(&str, &str); 2] = [
    ("easylist.txt", "https://easylist.to/easylist/easylist.txt"),
    ("easyprivacy.txt", "https://easylist.to/easylist/easyprivacy.txt"),
];
// قواعد احتياطية إن تعذر التنزيل
const FALLBACK: &str = "||doubleclick.net^\n||googlesyndication.com^\n||google-analytics.com^";

pub fn load(dir: PathBuf) -> Engine {
    let _ = fs::create_dir_all(&dir);
    let mut set = FilterSet::new(false);
    set.add_filter_list(FALLBACK, ParseOptions::default());
    for (name, url) in LISTS {
        let path = dir.join(name);
        let text = fs::read_to_string(&path).ok().or_else(|| {
            let body = ureq::get(url).call().ok()?.body_mut().read_to_string().ok()?;
            let _ = fs::write(&path, &body);
            Some(body)
        });
        if let Some(t) = text {
            set.add_filter_list(&t, ParseOptions::default());
        }
    }
    Engine::from_filter_set(set, true)
}

pub fn should_block(engine: &Engine, url: &str, source: &str, kind: &str) -> bool {
    Request::new(url, source, kind).is_ok_and(|r| {
        let result = engine.check_network_request(&r);
        result.matched && result.exception.is_none()
    })
}
