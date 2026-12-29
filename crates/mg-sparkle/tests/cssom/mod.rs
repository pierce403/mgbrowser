//! Drive the same real realm and lifecycle on both CSSOM pages.
//! The parent test provides its own URL, script prelude and document.
use super::{URL, page};
use mg_sparkle::{
    document::{self, Document},
    js_browser::boa::BoaPageRealm,
    page_session::{
        DefaultAction, InputKind, LifecyclePhase, RealmState, SessionInput, SessionReply, TaskPump,
    },
};

pub(super) fn projected(reply: &SessionReply) -> Document {
    document::project_nodes(
        reply
            .snapshot
            .as_ref()
            .expect("real snapshot")
            .nodes
            .clone(),
        URL,
    )
    .expect("validated owned projection")
}

fn work(reply: &SessionReply) -> (usize, usize, usize) {
    let report = reply.boa.as_ref().expect("real modern accounting");
    assert!(reply.accounting_valid(), "{report:?}");
    assert!(report.fatal_reason.is_none(), "{report:?}");
    (
        report.jobs_admitted,
        report.jobs_executed,
        report.pending_jobs,
    )
}

fn clean(reply: &SessionReply) {
    assert_eq!(reply.state, RealmState::Ready, "{:?}", reply.errors);
    assert!(reply.errors.is_empty(), "{:?}", reply.errors);
    assert!(reply.navigation.is_none());
    assert_eq!(reply.default_action, DefaultAction::None);
    assert!(!reply.lifecycle.expect("modern lifecycle").initial_failure);
    work(reply);
}

pub(super) fn loaded(source: &str) -> (BoaPageRealm, SessionReply) {
    let (realm, initial) = BoaPageRealm::start(page(source));
    clean(&initial);
    assert_eq!(initial.scripts_executed, 1);
    assert_eq!(initial.revision, 0);
    assert_eq!(
        initial.lifecycle.unwrap().phase,
        LifecyclePhase::Interactive
    );
    assert_eq!(work(&initial), (2, 0, 2));
    assert_eq!(projected(&initial).title, "passed");
    let mut realm = realm.expect("retained modern realm");
    let mut reply = initial;
    for (phase, expected_work) in [
        (LifecyclePhase::DomContentLoaded, (2, 1, 1)),
        (LifecyclePhase::LoadComplete, (2, 2, 0)),
    ] {
        let wake = reply
            .task_wake
            .as_ref()
            .expect("real mandatory lifecycle task");
        assert_eq!(wake.delay_ms, 0);
        let next = realm.pump_tasks(TaskPump {
            wake_token: wake.token,
        });
        clean(&next);
        assert_eq!(next.revision, reply.revision + 1);
        assert_eq!(next.scripts_executed, 0);
        assert_eq!(next.lifecycle.unwrap().phase, phase);
        assert_eq!(work(&next), expected_work);
        next.boa
            .as_ref()
            .unwrap()
            .validate_after(reply.boa.as_ref().unwrap())
            .unwrap();
        assert_eq!(projected(&next).title, "passed");
        reply = next;
    }
    assert!(reply.task_wake.is_none());
    (realm, reply)
}

pub(super) fn successful(source: &str) -> SessionReply {
    loaded(source).1
}

pub(super) fn click(realm: &mut BoaPageRealm, previous: &SessionReply) -> SessionReply {
    let target = projected(previous)
        .query_selector(0, "#button")
        .unwrap()
        .unwrap();
    let reply = realm.dispatch(SessionInput {
        kind: InputKind::Click { target },
        edits: vec![],
    });
    clean(&reply);
    assert_eq!(reply.revision, previous.revision + 1);
    assert_eq!(reply.scripts_executed, 0);
    assert_eq!(reply.outcome.click_canceled, Some(true));
    assert_eq!(work(&reply), (2, 2, 0));
    assert!(reply.task_wake.is_none());
    reply
        .boa
        .as_ref()
        .unwrap()
        .validate_after(previous.boa.as_ref().unwrap())
        .unwrap();
    reply
}
