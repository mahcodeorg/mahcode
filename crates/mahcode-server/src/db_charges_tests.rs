//! Charge ledger tests (`provider_charges` table, sibling to `db_charges.rs`).

use super::*;

fn open() -> Database {
    Database::open_in_memory().expect("in-memory database")
}

#[test]
fn sum_charges_is_zero_before_any_insert() {
    let db = open();
    let sum = db
        .sum_charges("opencode-go", "opencode-go/glm-5.3-flash", 0)
        .expect("sum");
    assert_eq!(sum, 0);
}

#[test]
fn insert_charge_and_sum_by_model() {
    let db = open();
    db.insert_charge(Some("s1"), "opencode-go", "opencode-go/glm-5.3-flash", 1_195, 1_195)
        .expect("insert");
    db.insert_charge(None, "opencode-go", "opencode-go/glm-5.3-flash", 805, 900)
        .expect("insert");
    db.insert_charge(None, "opencode-go", "opencode-go/other", 999_999, 999_999)
        .expect("insert");
    let sum = db
        .sum_charges("opencode-go", "opencode-go/glm-5.3-flash", 0)
        .expect("sum");
    assert_eq!(sum, 2_000);
}

#[test]
fn sum_charges_filters_by_since() {
    let db = open();
    db.insert_charge(None, "opencode-go", "opencode-go/glm-5.3-flash", 1_000, 1_000)
        .expect("insert");
    // Rows are stamped `now`; a future cutoff excludes everything.
    let future = chrono::Utc::now().timestamp_micros() + 10_000_000;
    let sum = db
        .sum_charges("opencode-go", "opencode-go/glm-5.3-flash", future)
        .expect("sum");
    assert_eq!(sum, 0);
}

#[test]
fn sum_charges_is_scoped_to_provider() {
    let db = open();
    db.insert_charge(None, "opencode-go", "m", 500, 500).expect("insert");
    db.insert_charge(None, "other", "m", 700, 700).expect("insert");
    let sum = db.sum_charges("opencode-go", "m", 0).expect("sum");
    assert_eq!(sum, 500);
}


#[test]
fn schema_exists_in_fresh_database() {
    let db = open();
    let conn = db.conn.lock().expect("conn");
    let exists: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'provider_charges'",
            [],
            |row| row.get(0),
        )
        .expect("table exists");
    assert_eq!(exists, 1);
    let index: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'idx_provider_charges_spend'",
            [],
            |row| row.get(0),
        )
        .expect("index exists");
    assert_eq!(index, 1);
}
