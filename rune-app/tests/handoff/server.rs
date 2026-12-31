//! The progress stream over HTTP, against a server of its own.

use std::io::{Cursor, Read, Write};
use std::net::TcpListener;
use std::thread;
use std::time::Duration;

use mahcode_app::model::api::Client;
use mahcode_app::model::handoff::{StreamEvent, read_stream};

fn collect(text: &str) -> Vec<StreamEvent> {
    let mut got = Vec::new();
    read_stream(Cursor::new(text.to_owned()), |e| got.push(e));
    got
}

#[test]
fn a_stream_that_ends_early_or_reads_wrong_is_an_error() {
    let got = collect("{\"type\":\"status\",\"stage\":\"summarizing\"}\n");
    assert!(matches!(
        got.last(),
        Some(StreamEvent::Error { message }) if message == "Handoff stream ended before completing"
    ));
    let got = collect(
        "{\"type\":\"done\",\"session\":{\"id\":\"n1\"}}\n{\"type\":\"delta\",\"delta\":\"x\"}\n",
    );
    assert!(matches!(got.as_slice(), [StreamEvent::Done { .. }]));
    let got = collect("not json\n");
    assert!(matches!(
        got.as_slice(),
        [StreamEvent::Error { message }] if message.starts_with("unexpected handoff response")
    ));
}

/// Answers one request with `status` and `body`; the request's line and body.
fn serve(status: &'static str, body: &'static str) -> (String, thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let mut request = Vec::new();
        let mut chunk = [0; 1024];
        loop {
            let n = stream.read(&mut chunk).unwrap();
            assert!(n > 0, "the request ended early");
            request.extend_from_slice(&chunk[..n]);
            let text = String::from_utf8_lossy(&request).into_owned();
            let Some((head, sent)) = text.split_once("\r\n\r\n") else {
                continue;
            };
            let length = head
                .lines()
                .find_map(|l| {
                    let (name, value) = l.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().unwrap())
                })
                .unwrap_or(0);
            if sent.len() >= length {
                break;
            }
        }
        write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        String::from_utf8(request).unwrap()
    });
    (url, server)
}

#[test]
fn the_run_is_one_post_and_its_lines_are_the_progress() {
    let (url, server) = serve(
        "200 OK",
        "{\"type\":\"queued\",\"waiting\":true}\n{\"type\":\"done\",\"session\":{\"id\":\"n1\"}}\n",
    );
    let client = Client::new(&url);
    let mut got = Vec::new();
    client.handoff_stream("s1", "lantern/ember", true, &mut |e| got.push(e));
    let request = server.join().unwrap();
    assert!(
        request.starts_with("POST /api/sessions/s1/handoff/stream "),
        "{request}"
    );
    assert!(request.contains("\"model\":\"lantern/ember\""));
    assert!(request.contains("\"override_current\":true"));
    assert_eq!(got.len(), 2);
}

#[test]
fn a_refusal_carries_the_daemons_words() {
    let (url, server) = serve(
        "409 Conflict",
        "{\"error\":\"A handoff is already running\"}",
    );
    let client = Client::new(&url);
    let mut got = Vec::new();
    client.handoff_stream("s1", "lantern/ember", false, &mut |e| got.push(e));
    server.join().unwrap();
    assert!(matches!(
        got.as_slice(),
        [StreamEvent::Error { message }] if message.contains("already running")
    ));
}
