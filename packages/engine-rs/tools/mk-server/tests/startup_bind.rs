use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn read_listen_line_with_timeout(child: &mut Child, deadline: Instant) -> String {
    let stdout = child.stdout.take().expect("piped stdout");
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        let res = reader.read_line(&mut line).map(|_| line);
        let _ = tx.send(res);
    });
    let remaining = deadline.saturating_duration_since(Instant::now());
    let line = rx
        .recv_timeout(remaining)
        .expect("timed out waiting for flushed listen line before process exit")
        .expect("read listen line");
    assert!(!line.is_empty(), "expected non-empty listen line before process exit");
    line
}

fn fetch_health(addr: SocketAddr, host_header: &str, deadline: Instant) -> String {
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        assert!(!remaining.is_zero(), "timed out connecting to {addr}");
        if let Ok(mut stream) = TcpStream::connect_timeout(&addr, remaining) {
            let io_timeout = deadline.saturating_duration_since(Instant::now());
            assert!(!io_timeout.is_zero(), "timed out before health request to {addr}");
            stream
                .set_write_timeout(Some(io_timeout))
                .expect("set write timeout");
            stream
                .set_read_timeout(Some(io_timeout))
                .expect("set read timeout");
            let req = format!("GET /health HTTP/1.1\r\nHost: {host_header}\r\nConnection: close\r\n\r\n");
            stream.write_all(req.as_bytes()).expect("send health request");
            let mut response = String::new();
            stream.read_to_string(&mut response).expect("read health response");
            return response;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn binds_ephemeral_loopback_port_flushes_listen_line_and_serves_health() {
    let deadline = Instant::now() + Duration::from_secs(5);
    let bin = env!("CARGO_BIN_EXE_mk-server");
    let mut child = ChildGuard(
        Command::new(bin)
            .env("HOST", "127.0.0.1")
            .env("PORT", "0")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn mk-server"),
    );

    let line = read_listen_line_with_timeout(&mut child.0, deadline);
    let addr_str = line
        .trim()
        .strip_prefix("mk-server listening on ")
        .expect("listen line prefix");
    let addr: SocketAddr = addr_str.parse().expect("valid SocketAddr");
    assert_eq!(addr.ip().to_string(), "127.0.0.1");
    assert!(addr.port() > 0, "expected kernel-assigned ephemeral port, got {}", addr.port());

    let response = fetch_health(addr, "127.0.0.1", deadline);
    assert!(response.starts_with("HTTP/1.1 200 OK"), "unexpected response: {response}");
    assert!(response.ends_with("mk-server ok"), "unexpected body: {response}");
}

#[test]
fn binds_ipv6_loopback_with_bracketed_address_when_available() {
    if TcpListener::bind("[::1]:0").is_err() {
        eprintln!("skipping IPv6 loopback test: [::1]:0 unavailable on this host");
        return;
    }

    let deadline = Instant::now() + Duration::from_secs(5);
    let bin = env!("CARGO_BIN_EXE_mk-server");
    let mut child = ChildGuard(
        Command::new(bin)
            .env("HOST", "::1")
            .env("PORT", "0")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn mk-server"),
    );

    let line = read_listen_line_with_timeout(&mut child.0, deadline);
    let addr_str = line
        .trim()
        .strip_prefix("mk-server listening on ")
        .expect("listen line prefix");
    assert!(addr_str.starts_with("[::1]:"), "expected bracketed IPv6 addr, got {addr_str}");
    let addr: SocketAddr = addr_str.parse().expect("valid IPv6 SocketAddr");
    assert!(addr.port() > 0);

    let response = fetch_health(addr, "[::1]", deadline);
    assert!(response.starts_with("HTTP/1.1 200 OK"), "unexpected response: {response}");
    assert!(response.ends_with("mk-server ok"), "unexpected body: {response}");
}

#[test]
fn omits_lsof_hint_when_port_zero_bind_fails() {
    let bin = env!("CARGO_BIN_EXE_mk-server");
    let output = Command::new(bin)
        .env("HOST", "256.256.256.256")
        .env("PORT", "0")
        .output()
        .expect("run mk-server with invalid host");

    assert!(!output.status.success(), "expected bind failure for invalid host");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Failed to bind to"), "unexpected stderr: {stderr}");
    assert!(!stderr.contains("lsof -ti:"), "PORT=0 failure must omit lsof hint: {stderr}");
}
