use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn binds_ephemeral_loopback_port_flushes_listen_line_and_serves_health() {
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

    let stdout = child.0.stdout.take().expect("piped stdout");
    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    let bytes = reader.read_line(&mut line).expect("read listen line");
    assert!(bytes > 0, "expected flushed listen line before process exit");

    let addr = line
        .trim()
        .strip_prefix("mk-server listening on ")
        .expect("listen line prefix");
    let (host, port_str) = addr.rsplit_once(':').expect("host:port");
    assert_eq!(host, "127.0.0.1");
    let port: u16 = port_str.parse().expect("numeric port");
    assert!(port > 0, "expected kernel-assigned ephemeral port, got {port}");

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut response = String::new();
    loop {
        if let Ok(mut stream) = TcpStream::connect(addr) {
            stream
                .write_all(b"GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
                .expect("send health request");
            stream.read_to_string(&mut response).expect("read health response");
            break;
        }
        assert!(Instant::now() < deadline, "timed out connecting to {addr}");
        std::thread::sleep(Duration::from_millis(20));
    }

    assert!(response.starts_with("HTTP/1.1 200 OK"), "unexpected response: {response}");
    assert!(response.ends_with("mk-server ok"), "unexpected body: {response}");
}
