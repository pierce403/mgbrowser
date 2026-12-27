//! Retained interactions on the original engine, with its own listener options and budget.
use mg_sparkle::js_browser::PageRealm;

include!("common/retained_events.rs");

fn assert_budget_used(init: SessionReply, submitted: SessionReply) {
    assert!(
        submitted.allocations.unwrap().accepted_bytes > init.allocations.unwrap().accepted_bytes
    );
}

#[test]
fn separate_activations_consume_one_cumulative_fuel_budget() {
    let (mut realm, init) = page(
        r#"
var b=document.getElementById('link');
b.onclick=function(){var n=0;while(n<40000){n++;}document.getElementById('state').textContent='completed';return false;};
"#,
    );
    let target = node(&init, "#link");
    let first = click(&mut realm, target);
    assert_eq!(first.state, RealmState::Ready);
    let mut previous = first.allocations.unwrap().accepted_bytes;
    let mut exhausted = false;
    for _ in 0..7 {
        let reply = click(&mut realm, target);
        let accepted = reply.allocations.unwrap().accepted_bytes;
        assert!(
            accepted >= previous,
            "input must not renew allocation accounting"
        );
        previous = accepted;
        if reply.state == RealmState::Fatal {
            assert!(reply.errors.iter().any(|error| error.contains("fuel")));
            assert_eq!(reply.default_action, DefaultAction::None);
            exhausted = true;
            break;
        }
    }
    assert!(exhausted, "later input must not renew evaluator fuel");
}

#[test]
fn capture_identity_and_option_rejection_are_not_silent_success() {
    let (mut realm, init) = page(
        r#"
var link=document.getElementById('link'),s=document.getElementById('state'),caught=false;
function handler(e){s.textContent+='x';}
link.addEventListener('click',handler,true);
link.addEventListener('click',handler,false);
link.removeEventListener('click',handler,true);
try{link.addEventListener('click',handler,{capture:true});}catch(error){caught=true;}
if(!caught)throw 'Option objects must not be silently ignored';
"#,
    );
    let reply = click(&mut realm, node(&init, "#link"));
    assert_eq!(text(&reply, "#state"), "x");
    assert!(reply.errors.is_empty(), "{:?}", reply.errors);
}
