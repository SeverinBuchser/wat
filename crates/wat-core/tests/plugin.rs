//! Seam A: wat's Plugin for yap, in-process: the folder `wat install-yap-plugin` hands to yap, and
//! reading whether yap lists it.

use std::path::Path;

use wat_core::{write_plugin, yap_lists_plugin};
use wat_testkit::TestDirs;

const PAGE: &str = "<!doctype html>\n<html><body><p>hi</p>\n<script>\nrun();\n</script>\n</body></html>\n";

fn read(dir: &Path, name: &str) -> String {
    std::fs::read_to_string(dir.join(name)).unwrap()
}

#[test]
fn the_plugin_names_this_wat_as_its_backend() {
    let dirs = TestDirs::new();

    write_plugin(dirs.path(), PAGE, Path::new("/opt/wat/bin/wat")).unwrap();

    let manifest: serde_json::Value = serde_json::from_str(&read(dirs.path(), "plugin.json")).unwrap();
    assert_eq!(
        manifest,
        serde_json::json!({ "name": "wat", "interface": 1, "backend": ["/opt/wat/bin/wat", "yap-backend"] })
    );
}

#[test]
fn the_pages_script_becomes_the_plugins_script() {
    let dirs = TestDirs::new();

    write_plugin(dirs.path(), PAGE, Path::new("/wat")).unwrap();

    assert_eq!(read(dirs.path(), "plugin.js").trim(), "run();");
    let index = read(dirs.path(), "index.html");
    assert!(index.contains("<p>hi</p>") && index.contains("</html>"), "{index}");
    assert!(!index.contains("<script>") && !index.contains("run();"), "{index}");
}

#[test]
fn the_window_s_own_page_carries_the_cards_transport() {
    let dirs = TestDirs::new();
    let page = include_str!("../../../ui/index.html");

    write_plugin(dirs.path(), page, Path::new("/wat")).unwrap();

    assert!(read(dirs.path(), "plugin.js").contains("yap.register"));
}

#[test]
fn yap_lists_the_plugin_once_it_is_installed() {
    let listed = "docker  (built in; Backend: yap backend docker)\nwat  (Backend: /opt/wat/bin/wat yap-backend)\n";

    assert!(yap_lists_plugin(listed));
}

#[test]
fn a_plugin_yap_cant_open_or_another_by_a_longer_name_isnt_wat() {
    let listed = "watch\nwat  (can't be opened: the Plugin wat is written for interface 2)\n";

    assert!(!yap_lists_plugin(listed));
}
