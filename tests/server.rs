//! Native HTTP integration. Exercise a generated program on an OS-assigned loopback port.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

#[test]
fn server_is_native_only() {
    let check = |web: bool| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_kalinga"));
        cmd.args(["check", "examples/server/main.kl"]);
        if web {
            cmd.arg("--web");
        }
        cmd.output().unwrap()
    };
    let native = check(false);
    assert!(native.status.success(), "{}", String::from_utf8_lossy(&native.stderr));
    let web = check(true);
    assert!(!web.status.success());
    assert!(String::from_utf8_lossy(&web.stderr).contains("Router"));
}

const APP: &str = r#"
import std.http

fn user(req: http.Request) -> http.Response {
    if name = req.header("X-Name") {
        return http.text(200, req.params["id"] + ":" + req.query["q"] + ":" + name)
    }
    return http.text(400, "missing header")
}

fn main() -> Result<void, str> {
    app = http.Router()
    app.get("/users/:id", user)?
    app.get("/users/me", fn(r) => http.json(200, "true"))?
    app.post("/echo", fn(r) => http.text(201, r.body))?
    app.delete("/users/:id", fn(r) => http.text(204, "discard"))?
    app.route("patch", "/echo", fn(r) => http.text(200, r.method))?
    app.get("/bad", fn(r) => http.text(700, "invalid"))?
    if app.get("/users/:other", user).is_ok() || app.get("bad", user).is_ok() || app.get("/:id/:id", user).is_ok() {
        return Err("invalid route accepted")
    }
    if app.serve_one().is_ok() { return Err("served without binding") }
    address = app.bind("127.0.0.1:0")?
    if app.bind("127.0.0.1:0").is_ok() { return Err("bound twice") }
    println(address)
    while true {
        app.serve_one()?
    }
    return Ok()
}
"#;

struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
#[ignore = "downloads the server and client crates"]
fn native_routes() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("native_routes");
    let (_server, addr) = start(&dir, APP);
    let request = |line: &str, body: &[u8], status: u16, expected: &str| {
        let mut stream = TcpStream::connect(&addr).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        write!(
            stream,
            "{line} HTTP/1.1\r\nHost: localhost\r\nX-Name: test\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
        .unwrap();
        stream.write_all(body).unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        let (headers, text) = response.split_once("\r\n\r\n").unwrap();
        assert!(headers.starts_with(&format!("HTTP/1.1 {status} ")), "{response}");
        assert_eq!(text, expected, "{line}");
        headers.to_lowercase()
    };
    request("GET /users/42?q=a+b%21", b"", 200, "42:a b!:test");
    assert!(request("GET /users/me", b"", 200, "true").contains("content-type: application/json"));
    request("HEAD /users/me", b"", 200, "");
    request("DELETE /users/42", b"", 204, "");
    request("POST /echo", "héllo".as_bytes(), 201, "héllo");
    request("PATCH /echo", b"", 200, "PATCH");
    request("GET /missing", b"", 404, "Not Found");
    assert!(request("PUT /echo", b"", 405, "Method Not Allowed").contains("allow: patch, post"));
    request("POST /echo", &[255], 400, "Expected UTF-8");
    request("POST /echo", &vec![0; 1024 * 1024 + 1], 413, "Payload Too Large");
    request("GET /bad", b"", 500, "Invalid response");
    request("GET /users/me", b"", 200, "true");
}

fn start(dir: &std::path::Path, source: &str) -> (Process, String) {
    std::fs::create_dir_all(dir).unwrap();
    let file = dir.join("main.kl");
    std::fs::write(&file, source).unwrap();
    let exe = dir.join(format!("server{}", std::env::consts::EXE_SUFFIX));
    let build =
        Command::new(env!("CARGO_BIN_EXE_kalinga")).arg("build").arg(file).arg("-o").arg(&exe).output().unwrap();
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    let mut server = Process(Command::new(exe).current_dir(dir).stdout(Stdio::piped()).spawn().unwrap());
    let stdout = server.0.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(BufReader::new(stdout).lines().next());
    });
    let addr = rx.recv_timeout(Duration::from_secs(10)).unwrap().expect("listener did not start").unwrap();
    (server, addr)
}

#[test]
#[ignore = "downloads native dependencies and needs openssl and curl"]
fn https_routes() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("https_routes");
    std::fs::create_dir_all(&dir).unwrap();
    let cert = Command::new("openssl")
        .current_dir(&dir)
        .args([
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-days",
            "1",
            "-subj",
            "/CN=localhost",
            "-addext",
            "subjectAltName=DNS:localhost",
            "-keyout",
            "key.pem",
            "-out",
            "cert.pem",
        ])
        .output()
        .expect("openssl");
    assert!(cert.status.success(), "{}", String::from_utf8_lossy(&cert.stderr));
    let source = APP.replace(
        r#"address = app.bind("127.0.0.1:0")?"#,
        r#"
    if app.bind_tls("127.0.0.1:0", "missing.pem", "key.pem").is_ok() { return Err("missing cert accepted") }
    if app.bind_tls("127.0.0.1:0", "cert.pem", "cert.pem").is_ok() { return Err("invalid key accepted") }
    address = app.bind_tls("127.0.0.1:0", "cert.pem", "key.pem")?"#,
    );
    let (_server, addr) = start(&dir, &source);
    std::fs::remove_file(dir.join("key.pem")).unwrap();
    let port = addr.parse::<std::net::SocketAddr>().unwrap().port();
    let call = |url: &str| {
        Command::new("curl")
            .current_dir(&dir)
            .args([
                "--noproxy",
                "*",
                "--http1.1",
                "--max-time",
                "8",
                "--silent",
                "--show-error",
                "--fail",
                "--cacert",
                "cert.pem",
                "--header",
                "Connection: close",
                "--header",
                "X-Name: tls",
                url,
            ])
            .output()
            .expect("curl")
    };
    assert!(!call(&format!("http://{addr}/users/me")).status.success());
    let out = call(&format!("https://localhost:{port}/users/42?q=secure"));
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.stdout, b"42:secure:tls");
}
