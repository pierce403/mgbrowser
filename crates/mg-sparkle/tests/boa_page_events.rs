#![cfg(feature = "modern")]
//! Retained interactions on Boa, including its own listener options and opcode checks.
use mg_sparkle::js_browser::boa::BoaPageRealm as PageRealm;

include!("common/retained_events.rs");

fn assert_budget_used(init: SessionReply, submitted: SessionReply) {
    assert!(submitted.boa.unwrap().opcodes_remaining < init.boa.unwrap().opcodes_remaining);
}

#[test]
fn separate_activations_consume_one_cumulative_opcode_budget() {
    let (mut realm, init) = page(
        r#"
var b=document.getElementById('link');
b.onclick=function(){var n=0;while(n<40000){n++;}document.getElementById('state').textContent='completed';return false;};
"#,
    );
    let target = node(&init, "#link");
    let first = click(&mut realm, target);
    assert_eq!(first.state, RealmState::Ready);
    let mut previous = first.boa.unwrap().opcodes_remaining;
    let mut exhausted = false;
    for _ in 0..7 {
        let reply = click(&mut realm, target);
        let accepted = reply.boa.unwrap().opcodes_remaining;
        assert!(
            accepted <= previous,
            "input must not renew opcode accounting"
        );
        previous = accepted;
        if reply.state == RealmState::Fatal {
            assert!(reply.errors.iter().any(|error| error.contains("budget")));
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
link.addEventListener('click',handler,{capture:true});
link.addEventListener('click',handler,false);
link.removeEventListener('click',handler,{capture:true});
try{link.addEventListener('click',handler,{signal:{}});}catch(error){caught=true;}
if(!caught)throw 'Invalid signal option must not be silently ignored';
"#,
    );
    let reply = click(&mut realm, node(&init, "#link"));
    assert_eq!(text(&reply, "#state"), "x");
    assert!(reply.errors.is_empty(), "{:?}", reply.errors);
}
