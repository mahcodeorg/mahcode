//! What answers on mahcode's port.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

pub const PORT: u16 = 4040;
pub const URL: &str = "http://127.0.0.1:4040";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Probe {
    /// A mahcode server answers `/api/health`.
    Healthy,
    /// Something else answers.
    Foreign,
    /// Connected, but no answer yet (a server that is still starting).
    Silent,
    /// Nothing listens.
    Free,
}

pub fn classify(response: &[u8]) -> Probe {
    let text = String::from_utf8_lossy(response);
    if text.is_empty() {
        Probe::Silent
    } else if text.starts_with("HTTP/1.1 200")
        && text.contains("\"status\":\"ok\"")
        && text.contains("\"version\"")
    {
        Probe::Healthy
    } else {
        Probe::Foreign
    }
}

pub fn probe(port: u16) -> Probe {
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let Ok(mut stream) = TcpStream::connect_timeout(&address, Duration::from_secs(1)) else {
        return Probe::Free;
    };
    let timeout = Some(Duration::from_secs(2));
    let request = format!("GET /api/health HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    if stream.set_read_timeout(timeout).is_err()
        || stream.set_write_timeout(timeout).is_err()
        || stream.write_all(request.as_bytes()).is_err()
    {
        return Probe::Silent;
    }
    let mut response = Vec::new();
    let mut chunk = [0u8; 1024];
    while response.len() < 8192 {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(read) => response.extend_from_slice(&chunk[..read]),
        }
    }
    classify(&response)
}

#[cfg(test)]
#[path = "health_tests.rs"]
mod tests;
