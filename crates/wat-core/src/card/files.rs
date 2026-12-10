//! The Plugin's folder, as `wat install-yap-plugin` hands it to `yap plugin install`: the
//! window's own page, cut in two, and a `plugin.json` naming this `wat` as its Backend.

use std::path::Path;

/// The Plugin's name in yap, and the first word of its line in `yap plugin list`.
const NAME: &str = "wat";

/// The version of yap's Plugin interface the Card's page is written for.
const INTERFACE: u32 = 1;

/// What `yap plugin list` says of a Plugin it can't open.
const CANT_BE_OPENED: &str = "can't be opened";

/// Writes the Plugin into `dir`: `plugin.json` naming `exe` as its Backend, and `page` cut in two,
/// since yap runs only `plugin.js`: its last `<script>` becomes `plugin.js`, and the rest
/// `index.html`. `exe` is named by its full path, since an app started from the Dock gets a
/// short `PATH`.
pub fn write_plugin(dir: &Path, page: &str, exe: &Path) -> std::io::Result<()> {
    let manifest = serde_json::json!({
        "name": NAME,
        "interface": INTERFACE,
        "backend": [exe.to_string_lossy(), "yap-backend"],
    });
    let (index, script) = cut(page);
    std::fs::write(dir.join("plugin.json"), format!("{manifest:#}\n"))?;
    std::fs::write(dir.join("index.html"), index)?;
    std::fs::write(dir.join("plugin.js"), script)
}

/// `page` without its last `<script>` element, and that script's code; the page as it is, and no
/// code, when it has none.
fn cut(page: &str) -> (String, &str) {
    let script = page.rfind("<script>").and_then(|open| {
        let code = open + "<script>".len();
        let close = code + page[code..].find("</script>")?;
        Some((open, code, close))
    });
    let Some((open, code, close)) = script else { return (page.to_owned(), "") };
    let index = format!("{}{}", &page[..open], &page[close + "</script>".len()..]);
    (index, &page[code..close])
}

/// Whether `listed`, the output of `yap plugin list`, holds the wat Plugin, installed and able to
/// open.
pub fn yap_lists_plugin(listed: &str) -> bool {
    listed.lines().any(|line| {
        let mut words = line.splitn(2, char::is_whitespace);
        words.next() == Some(NAME) && !words.next().unwrap_or_default().contains(CANT_BE_OPENED)
    })
}
