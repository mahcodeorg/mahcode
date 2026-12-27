use std::io::{Read, Write};
use std::net::TcpListener;

use super::*;

#[test]
fn only_a_mahcode_health_answer_is_healthy() {
    let ok = b"HTTP/1.1 200 OK\r\n\r\n{\"status\":\"ok\",\"version\":\"1.8.0\"}";
    assert_eq!(classify(ok), Probe::Healthy);
    assert_eq!(classify(b"HTTP/1.1 404 Not Found\r\n\r\n"), Probe::Foreign);
    assert_eq!(classify(b"HTTP/1.1 200 OK\r\n\r\n<html>"), Probe::Foreign);
    assert_eq!(classify(b""), Probe::Silent);
}

#[test]
fn probes_a_real_port() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = stream.read(&mut [0u8; 512]);
        stream.write_all(b"SSH-2.0-something\r\n").unwrap();
    });
    assert_eq!(probe(port), Probe::Foreign);
    server.join().unwrap();
    assert_eq!(probe(port), Probe::Free);
}
