//! Shared by integration fixtures that must never call back into the host.
use mg_butane::runtime::{Host, Value};

pub(crate) struct NoIo;

impl Host for NoIo {
    fn get(&mut self, _: &str, _: &str) -> Result<Value, String> {
        panic!("unexpected host read")
    }

    fn set(&mut self, _: &str, _: &str, _: Value) -> Result<(), String> {
        panic!("unexpected host write")
    }

    fn call(&mut self, _: &str, _: Value, _: Vec<Value>) -> Result<Value, String> {
        panic!("unexpected host call")
    }
}
