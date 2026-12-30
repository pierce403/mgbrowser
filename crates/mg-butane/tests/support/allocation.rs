//! Independent expectations for public allocation reports in the original engine.
use mg_butane::runtime::{AllocationReport, Runtime, Value};

pub const LIMIT: u64 = 4 * 1024 * 1024;

pub fn report(runtime: &Runtime) -> AllocationReport {
    let report = runtime.allocation_report();
    assert!(report.is_valid(), "{report:?}");
    assert_eq!(report.limit_bytes, LIMIT);
    report
}

pub fn checked_report(runtime: &Runtime) -> AllocationReport {
    let report = report(runtime);
    assert!(report.accepted_bytes <= LIMIT);
    report
}

pub fn clean(runtime: &Runtime) {
    let report = report(runtime);
    assert!(report.first_rejected.is_none(), "{report:?}");
    assert!(!runtime.is_fatal());
}

pub fn runtime_only(before: AllocationReport, after: AllocationReport) -> u64 {
    let mut expected = before.phases;
    expected.runtime = after.phases.runtime;
    assert_eq!(expected, after.phases);
    let delta = after.phases.runtime - before.phases.runtime;
    assert_eq!(after.accepted_bytes - before.accepted_bytes, delta);
    delta
}

pub fn clean_runtime_only(before: AllocationReport, after: AllocationReport) -> u64 {
    assert!(before.first_rejected.is_none() && after.first_rejected.is_none());
    runtime_only(before, after)
}

pub fn deltas(before: AllocationReport, after: AllocationReport) -> (u64, u64) {
    assert_eq!(after.phases.bootstrap, before.phases.bootstrap);
    assert_eq!(after.phases.source, before.phases.source);
    assert_eq!(after.phases.ast, before.phases.ast);
    assert_eq!(after.phases.regex_compile, before.phases.regex_compile);
    assert_eq!(after.phases.regex_result, before.phases.regex_result);
    let code = after.phases.function_code - before.phases.function_code;
    let runtime = after.phases.runtime - before.phases.runtime;
    assert_eq!(after.accepted_bytes - before.accepted_bytes, code + runtime);
    (code, runtime)
}

pub fn leave(runtime: &mut Runtime, remaining: u64) {
    runtime.set_global("padding", Value::String(vec![]));
    let available = LIMIT - report(runtime).accepted_bytes;
    assert!(available > remaining + 2);
    runtime.set_global(
        "padding",
        Value::String(vec![b'p' as u16; ((available - remaining) / 2) as usize]),
    );
    assert!((remaining..=remaining + 1).contains(&(LIMIT - report(runtime).accepted_bytes)));
    assert!(report(runtime).first_rejected.is_none());
}

pub fn leave_with_slack(runtime: &mut Runtime, desired: u64) {
    // Leave a KiB for admitting the global property on its first assignment.
    let remaining = LIMIT - checked_report(runtime).accepted_bytes;
    assert!(remaining > desired + 1024);
    let units = ((remaining - desired - 1024) / 2) as usize;
    runtime.set_global("padding", Value::String(vec![b'p' as u16; units]));
    let after = checked_report(runtime);
    assert!(after.first_rejected.is_none());
    assert!((desired..=desired + 1024).contains(&(LIMIT - after.accepted_bytes)));
}
