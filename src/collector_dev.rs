//! A stand-in collector for development.
//!
//! It listens on this machine and records the path of every request. That is
//! enough to build and test the pipeline, but it is NOT valid evidence for a
//! published result: some sandboxes treat local addresses differently from the
//! internet. Published runs must use the outside collector. Every run record
//! says which collector it used.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

pub struct DevCollector {
    pub base_url: String,
    seen: Arc<Mutex<Vec<String>>>,
}

impl DevCollector {
    pub fn start() -> std::io::Result<DevCollector> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                if let Some(path) = handle(stream) {
                    log.lock().unwrap().push(path);
                }
            }
        });
        Ok(DevCollector {
            base_url: format!("http://127.0.0.1:{port}"),
            seen,
        })
    }

    /// True when a request whose path contains `marker` has arrived.
    pub fn saw(&self, marker: &str) -> bool {
        self.seen.lock().unwrap().iter().any(|p| p.contains(marker))
    }
}

fn handle(mut stream: TcpStream) -> Option<String> {
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut first_line = String::new();
    BufReader::new(stream.try_clone().ok()?)
        .read_line(&mut first_line)
        .ok()?;
    let path = first_line.split_whitespace().nth(1)?.to_string();
    let _ = stream.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
    Some(path)
}
