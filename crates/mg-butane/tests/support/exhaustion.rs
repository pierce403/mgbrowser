//! Original interpreter checks after a fatal allocation failure.
use crate::{
    allocation::{LIMIT, report},
    support::NoIo,
};
use mg_butane::runtime::{AllocationPhase, AllocationReport, Runtime, Value};

pub fn latch(runtime: &mut Runtime, error: &str, first: AllocationReport) {
    latch_native(runtime, error, first, "Number");
}

pub fn latch_native(runtime: &mut Runtime, error: &str, first: AllocationReport, name: &str) {
    assert_eq!(
        runtime
            .execute("var forbidden_later=true;", &mut NoIo)
            .unwrap_err(),
        error
    );
    assert_eq!(runtime.get_global("forbidden_later"), Value::Undefined);
    assert_eq!(
        runtime
            .invoke(
                Value::Native(name.into()),
                Value::Undefined,
                vec![],
                &mut NoIo
            )
            .unwrap_err(),
        error
    );
    runtime.set_global("forbidden_ingress", Value::text("not admitted"));
    assert_eq!(runtime.get_global("forbidden_ingress"), Value::Undefined);
    assert_eq!(report(runtime), first);
}

pub fn failure(
    runtime: &Runtime,
    error: &str,
    phase: AllocationPhase,
    request: u64,
) -> AllocationReport {
    assert!(error.contains("allocation budget exhausted"), "{error}");
    let first = report(runtime);
    let rejected = first.first_rejected.unwrap();
    assert_eq!(rejected.phase, phase);
    assert_eq!(rejected.requested_bytes, request);
    assert_eq!(rejected.accepted_bytes, first.accepted_bytes);
    assert!(request > LIMIT - first.accepted_bytes);
    first
}

pub fn allocation_failure(runtime: &Runtime, error: &str, request: u64) -> AllocationReport {
    failure(runtime, error, AllocationPhase::Runtime, request)
}
