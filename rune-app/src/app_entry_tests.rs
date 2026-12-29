use crate::app_entry::should_open_pairing_on_start;
use crate::model::servers::{Server, ServerList};

#[test]
fn android_opens_pairing_when_only_local_server_exists() {
    let list = ServerList::default();
    assert!(should_open_pairing_on_start(true, &list));
    assert!(!should_open_pairing_on_start(false, &list));
}

#[test]
fn android_skips_auto_pairing_once_a_remote_server_is_configured() {
    let mut list = ServerList::default();
    list.servers.push(Server {
        id: "remote-1".to_owned(),
        name: "Workstation".to_owned(),
        base_url: "https://relay.example.com/m/1".to_owned(),
        has_token: true,
        remember_token: true,
        extra: Default::default(),
    });
    assert!(!should_open_pairing_on_start(true, &list));
}
