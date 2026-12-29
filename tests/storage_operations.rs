//! Check the worker's view and the host's replay at the storage operation cap.
use mg_sparkle::{
    js_browser::{Request, boa::BoaPageRealm},
    page_session::{
        MAX_STORAGE_OPS_PER_TX, MAX_STORAGE_QUOTA_BYTES, RealmState, observer::ObserverInit,
        platform::PlatformInit,
    },
};

fn check(script: &str, expected: &[(&str, &str)]) {
    check_with(Vec::new(), script, expected);
}

fn check_with(initial: Vec<(String, String)>, script: &str, expected: &[(&str, &str)]) {
    let html = format!(
        r#"<!doctype html><script>
        function run(s) {{
            s.setItem("probe", "old");
            {script}
        }}
        run(localStorage);
        run(sessionStorage);
    </script>"#
    );
    let (_realm, reply) = BoaPageRealm::start_with_platform(
        Request {
            html,
            url: "https://local.example/".into(),
            external_scripts: None,
        },
        ObserverInit::Disabled,
        PlatformInit {
            local_storage: initial.clone(),
            session_storage: initial.clone(),
            ..Default::default()
        },
        [0x42; 32],
    );
    assert_eq!(reply.state, RealmState::Ready);
    assert!(reply.errors.is_empty(), "{:?}", reply.errors);
    for ops in [reply.local_storage_ops, reply.session_storage_ops] {
        assert_eq!(ops.len(), MAX_STORAGE_OPS_PER_TX);
        let mut entries = initial.clone();
        mg_chassis::net::apply_storage_ops(&mut entries, &ops);
        assert_eq!(
            entries
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect::<Vec<_>>(),
            expected
        );
    }
}

#[test]
fn removed_key_cannot_replace_a_write_from_before_its_removal() {
    check(
        r#"
        s.removeItem("probe");
        for (let i=0; i<254; i++) s.setItem("count", String(i));
        let error;
        try { s.setItem("probe", "new"); } catch (e) { error=e.name; }
        if (error !== "QuotaExceededError" || s.getItem("probe") !== null ||
            s.length !== 1 || s.key(0) !== "count") throw Error("unexpected reinsertion");
    "#,
        &[("count", "253")],
    );
}

#[test]
fn last_slot_can_reinsert_a_key_and_later_updates_use_that_slot() {
    check(
        r#"
        s.removeItem("probe");
        for (let i=0; i<253; i++) s.setItem("count", String(i));
        s.setItem("probe", "again");
        s.setItem("probe", "new");
        if (s.getItem("probe") !== "new" || s.key(1) !== "probe") throw Error("lost update");
    "#,
        &[("count", "252"), ("probe", "new")],
    );
}

#[test]
fn a_live_key_still_coalesces_across_unrelated_updates() {
    check(
        r#"
        for (let i=0; i<255; i++) s.setItem("count", String(i));
        s.setItem("probe", "new");
        if (s.getItem("probe") !== "new" || s.key(0) !== "probe") throw Error("lost update");
    "#,
        &[("probe", "new"), ("count", "254")],
    );
}
fn near_quota() -> Vec<(String, String)> {
    let key = "large";
    vec![(
        key.into(),
        "x".repeat(MAX_STORAGE_QUOTA_BYTES - key.len() - 32),
    )]
}

#[test]
fn later_removal_cannot_make_room_for_an_earlier_write() {
    // The existing origin leaves 32 bytes. The five-byte key leaves 27.
    check_with(
        near_quota(),
        r#"
        s.removeItem("large");
        for (let i=0;i<254;i++) s.setItem("count", String(i));
        let error;
        try { s.setItem("probe","a".repeat(28)); } catch(e) { error=e.name; }
        if (error !== "QuotaExceededError" || s.getItem("probe") !== "old")
            throw Error("write would exceed the quota before removing large");
        s.setItem("probe","a".repeat(27));
    "#,
        &[("probe", &"a".repeat(27)), ("count", "253")],
    );
}

#[test]
fn intermediate_totals_follow_multiple_growing_and_shrinking_writes() {
    // The peak is at the second operation. Each replacement changes the
    // space available to the other key before "large" shrinks.
    check_with(
        near_quota(),
        r#"
        s.setItem("pad","y");
        s.setItem("large","z");
        for(let i=0;i<253;i++) s.setItem("count", String(i));
        function reject(key,value) {
            try {s.setItem(key,value);} catch(e) {if(e.name==="QuotaExceededError") return;}
            throw Error("missing intermediate quota check");
        }
        s.setItem("probe","b".repeat(23));
        reject("pad","yy");
        s.setItem("probe","abc");
        s.setItem("pad","c".repeat(21));
        reject("probe","abcd");
        if(s.getItem("probe")!=="abc" || s.getItem("pad")!=="c".repeat(21))
            throw Error("rejected update changed storage");
    "#,
        &[
            ("large", "z"),
            ("probe", "abc"),
            ("pad", &"c".repeat(21)),
            ("count", "252"),
        ],
    );
}

#[test]
fn replacement_counts_utf8_bytes_at_the_inclusive_limit() {
    // "probe" + "old" use eight bytes and the next key uses four.
    // At the original peak the second value can take exactly 20 bytes.
    check_with(
        near_quota(),
        r#"
        s.setItem("🌱","é");
        s.removeItem("large");
        for(let i=0;i<253;i++) s.setItem("count",String(i));
        let error;
        try { s.setItem("🌱","猫".repeat(7)); } catch(e) { error=e.name; }
        if (error !== "QuotaExceededError" || s.getItem("🌱") !== "é")
            throw Error("failed to enforce byte quota");
        s.setItem("🌱","🌳".repeat(5));
        if (s.getItem("🌱") !== "🌳".repeat(5)) throw Error("rejected exact fit");
    "#,
        &[("probe", "old"), ("🌱", &"🌳".repeat(5)), ("count", "252")],
    );
}
