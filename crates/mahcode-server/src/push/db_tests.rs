use super::db::{DeviceKind, MAX_PUSH_DEVICES, PushDeviceView, PushRegistration};
use super::test_support::APNS_TOKEN;
use crate::Database;
use crate::db::RelayDeviceRecord;
use crate::push_types::{PushEnvironment, PushPlatform};

fn registration(token: &str) -> PushRegistration<'_> {
    PushRegistration {
        platform: PushPlatform::Apns,
        token,
        app_id: "dev.mahcode.app",
        environment: PushEnvironment::Production,
        device_name: Some("phone"),
        include_title: None,
        kinds: None,
        relay_device_id: None,
    }
}

#[test]
fn the_same_token_updates_its_row_and_keeps_what_is_not_given() {
    let db = Database::open_in_memory().unwrap();
    let first = db.register_push_device(registration(APNS_TOKEN)).unwrap();
    assert!(!first.include_title);
    assert_eq!(first.kinds, DeviceKind::ALL);

    let mut changed = registration(APNS_TOKEN);
    changed.include_title = Some(true);
    changed.kinds = Some(&[DeviceKind::Permission]);
    db.register_push_device(changed).unwrap();
    let again = db.register_push_device(registration(APNS_TOKEN)).unwrap();

    assert_eq!(again.id, first.id);
    assert!(again.include_title);
    assert_eq!(again.kinds, [DeviceKind::Permission]);
    assert_eq!(db.push_devices().unwrap().len(), 1);
    let view = serde_json::to_string(&PushDeviceView::from(again)).unwrap();
    assert!(!view.contains(APNS_TOKEN));
    assert!(view.contains(&APNS_TOKEN[APNS_TOKEN.len() - 6..]));
}

#[test]
fn only_so_many_devices_are_kept_and_the_new_one_stays() {
    let db = Database::open_in_memory().unwrap();
    let mut last = String::new();
    for index in 0..MAX_PUSH_DEVICES + 3 {
        let token = format!("{index:064x}");
        last = db.register_push_device(registration(&token)).unwrap().id;
    }
    assert_eq!(db.push_devices().unwrap().len(), MAX_PUSH_DEVICES);
    assert!(db.push_device(&last).unwrap().is_some());
}

#[test]
fn a_dead_device_with_a_new_token_is_kept() {
    let db = Database::open_in_memory().unwrap();
    let device = db.register_push_device(registration(APNS_TOKEN)).unwrap();
    assert!(!db.delete_dead_push_device(&device.id, "old").unwrap());
    assert!(db.delete_dead_push_device(&device.id, APNS_TOKEN).unwrap());
}

#[test]
fn revoking_a_paired_phone_stops_its_pushes() {
    let db = Database::open_in_memory().unwrap();
    db.insert_relay_device(&RelayDeviceRecord {
        id: "paired".into(),
        name: "phone".into(),
        platform: "ios".into(),
        public_key: vec![1; 32],
        token_id: "t".into(),
        created_at: "2026-01-01T00:00:00Z".into(),
        last_seen_at: None,
    })
    .unwrap();
    let mut through_relay = registration(APNS_TOKEN);
    through_relay.relay_device_id = Some("paired");
    db.register_push_device(through_relay).unwrap();
    let local = "b".repeat(64);
    db.register_push_device(registration(&local)).unwrap();

    db.delete_relay_device("paired").unwrap();
    let left = db.push_devices().unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].token, local);
}
