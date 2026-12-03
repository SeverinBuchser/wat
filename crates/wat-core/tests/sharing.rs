//! Seam A: Sharing's lifetime in-process: its link, its token on disk across restarts, and how
//! it follows the network. The network is a fake address, and its listener a real one on
//! `127.0.0.1`; what it serves is seam C, in `remote.rs`.

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use wat_core::Inbox;
use wat_core::sharing::{Sharing, qr_svg};
use wat_testkit::TestDirs;

const LOOPBACK: Option<Ipv4Addr> = Some(Ipv4Addr::LOCALHOST);

/// A fake network whose address the test sets.
#[derive(Clone, Default)]
struct Network(Arc<Mutex<Option<Ipv4Addr>>>);

impl Network {
    fn up() -> Self {
        let network = Network::default();
        network.set(LOOPBACK);
        network
    }

    fn set(&self, address: Option<Ipv4Addr>) {
        *self.0.lock().unwrap() = address;
    }
}

fn sharing(file: PathBuf, network: &Network) -> Sharing {
    let network = network.clone();
    Sharing::new(file, Arc::new(Inbox::new()), "<!doctype html>".into())
        .port(0)
        .address(move || *network.0.lock().unwrap())
}

/// The token in `link`, after `#t=`.
fn token(link: &str) -> &str {
    link.split_once("#t=").expect("the link carries a token").1
}

#[test]
fn sharing_is_off_until_the_user_starts_it() {
    let dirs = TestDirs::new();

    let sharing = sharing(dirs.path().join("sharing.json"), &Network::up());

    assert!(!sharing.is_on());
    assert_eq!(sharing.link(), None);
}

#[test]
fn starting_gives_a_link_to_the_lan_address_with_a_128_bit_token() {
    let dirs = TestDirs::new();
    let sharing = sharing(dirs.path().join("sharing.json"), &Network::up());

    sharing.start().unwrap();

    let link = sharing.link().expect("a link once Sharing is on");
    assert!(link.starts_with("http://127.0.0.1:"), "{link} isn't on the LAN address");
    assert!(link.contains("/#t="), "{link} doesn't carry its token in the fragment");
    let token = token(&link);
    assert_eq!(token.len(), 32, "{token} isn't 128 bits of hex");
    assert!(token.chars().all(|c| c.is_ascii_hexdigit()), "{token} isn't hex");
}

#[test]
fn sharing_survives_a_restart_with_the_same_token() {
    let dirs = TestDirs::new();
    let network = Network::up();
    let before = sharing(dirs.path().join("sharing.json"), &network);
    before.start().unwrap();
    let link = before.link().unwrap();
    drop(before);

    let after = sharing(dirs.path().join("sharing.json"), &network);
    after.refresh();

    assert!(after.is_on());
    assert_eq!(token(&after.link().expect("listening again after the restart")), token(&link));
}

#[test]
fn stopping_turns_sharing_off_for_good() {
    let dirs = TestDirs::new();
    let network = Network::up();
    let before = sharing(dirs.path().join("sharing.json"), &network);
    before.start().unwrap();

    before.stop();

    assert!(!before.is_on());
    assert_eq!(before.link(), None);
    let after = sharing(dirs.path().join("sharing.json"), &network);
    assert!(!after.is_on(), "Sharing came back on after a restart");
}

#[test]
fn starting_after_a_stop_makes_a_new_token() {
    let dirs = TestDirs::new();
    let sharing = sharing(dirs.path().join("sharing.json"), &Network::up());
    sharing.start().unwrap();
    let old = sharing.link().unwrap();
    sharing.stop();

    sharing.start().unwrap();

    assert_ne!(token(&sharing.link().unwrap()), token(&old));
}

#[test]
fn without_a_network_sharing_stays_on_but_has_no_link() {
    let dirs = TestDirs::new();
    let network = Network::up();
    let sharing = sharing(dirs.path().join("sharing.json"), &network);
    sharing.start().unwrap();

    network.set(None);
    let changed = sharing.refresh();

    assert!(changed, "losing the network didn't change the link");
    assert!(sharing.is_on());
    assert!(!sharing.has_network());
    assert_eq!(sharing.link(), None);
}

#[test]
fn sharing_follows_the_machine_back_onto_a_network_with_the_same_token() {
    let dirs = TestDirs::new();
    let network = Network::up();
    let sharing = sharing(dirs.path().join("sharing.json"), &network);
    sharing.start().unwrap();
    let before = sharing.link().unwrap();
    network.set(None);
    sharing.refresh();

    network.set(LOOPBACK);
    let changed = sharing.refresh();

    assert!(changed, "finding the network again didn't change the link");
    assert_eq!(token(&sharing.link().expect("a link back on the network")), token(&before));
}

#[test]
fn refreshing_on_the_same_network_changes_nothing() {
    let dirs = TestDirs::new();
    let sharing = sharing(dirs.path().join("sharing.json"), &Network::up());
    sharing.start().unwrap();
    let before = sharing.link();

    let changed = sharing.refresh();

    assert!(!changed);
    assert_eq!(sharing.link(), before);
}

#[test]
fn the_qr_code_is_an_svg_image() {
    let svg = qr_svg("http://192.168.1.2:4778/#t=00112233445566778899aabbccddeeff");

    assert!(svg.contains("<svg"), "not an SVG: {svg}");
}
