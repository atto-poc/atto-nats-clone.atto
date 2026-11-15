//! Native Atto source-shape guard only; no compiler or TCP broker is executed.
const NATIVE: &str = include_str!("../../../src/native_core_server.atto");

#[test]
fn native_reader_does_not_park_on_full_error_outbox() {
    let from = NATIVE.find("pub async fnc reader_loop(").unwrap();
    let to = NATIVE.find("pub async routine main(): void").unwrap();
    let reader = &NATIVE[from..to];
    assert!(
        !reader.contains("await (nb writech outbox"),
        "reader error path must never await a saturated outbox"
    );
    for error in ["-ERR input limit", "-ERR protocol error"] {
        let start = reader.find(error).expect("reader must keep diagnostic");
        let prefix = &reader[..start];
        assert!(
            prefix.ends_with("try writech outbox, Bytes.from_string(\""),
            "each error must use immediate nonparking admission"
        );
    }
    assert!(
        reader.contains("if !(try writech outbox, Bytes.from_string(\"-ERR input limit"),
    );
    assert!(
        reader.contains("if !(try writech outbox, Bytes.from_string(\"-ERR protocol error"),
    );
    assert!(reader.contains("outbox.close();"), "reader must terminate a saturated client");
}

#[test]
fn native_router_remains_nonparking_for_slow_subscribers() {
    let from = NATIVE.find("pub async fnc router_loop(").unwrap();
    let to = NATIVE.find("pub async fnc writer_loop(").unwrap();
    let router = &NATIVE[from..to];
    assert!(router.contains("if !(try writech sink, message("));
    assert!(router.contains("sink.close();"));
    assert!(router.contains("evicted.add(client_id)"));
}
