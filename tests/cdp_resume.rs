//! Linux can interrupt a socket read with a timeout after a process resumes.
//! Pause only the headless test child. Keep the same WebSocket and a partially
//! read HTTP request open through each pause.
#![cfg(target_os = "linux")]

#[path = "support/paused_browser.rs"]
mod paused_browser;
use paused_browser::Instance;
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, TcpStream},
    thread,
    time::Duration,
};
use tungstenite::Message;

#[test]
fn resume_preserves_the_debugger_and_partial_discovery_request() {
    let mut browser = Instance::launch("cdp-resume", None);
    let port: u16 = browser.wait_for(|output, _| {
        let (_, rest) = output.split_once("CDP listening on ws://127.0.0.1:")?;
        rest.split_once('/')?.0.parse().ok()
    });
    let tcp = || {
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream
            .set_write_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream
    };
    let (mut client, _) = tungstenite::client(
        format!("ws://127.0.0.1:{port}/devtools/browser/browser-1"),
        tcp(),
    )
    .unwrap();
    for id in 1..=4 {
        let mut discovery = tcp();
        discovery.write_all(b"GET /json/vers").unwrap();
        thread::sleep(Duration::from_millis(60));
        browser.while_stopped(|| {});
        let message = serde_json::json!({"id":id,"method":"Browser.getVersion"});
        client
            .send(Message::Text(message.to_string().into()))
            .unwrap();
        let output = client.read().unwrap();
        let reply: serde_json::Value = serde_json::from_str(output.to_text().unwrap()).unwrap();
        assert_eq!(reply["id"], id);
        assert_eq!(reply["result"]["protocolVersion"], "1.3");
        write!(
            discovery,
            "ion HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        let mut response = String::new();
        discovery.read_to_string(&mut response).unwrap();
        assert!(
            response.starts_with("HTTP/1.1 200") && response.contains("webSocketDebuggerUrl"),
            "{response}"
        );
    }
}
