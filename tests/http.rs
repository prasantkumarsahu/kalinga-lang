//! `std/http` against a small server on this computer, as a web program (with Node.js) and,
//! since it downloads a crate, as a native one with `cargo test --test http -- --ignored`.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Command;

const PROGRAM: &str = r#"
import std.http
import std.json

async fn show(method: http.Method, path: str, body: str, headers: {str: str}) {
    match await http.Http.send(method, "URL" + path, body, headers) {
        Ok(r) => println(method, path, r.status, r.ok(), r.text, r.header("X-Two"))
        Err(e) => println(method, path, "failed:", e)
    }
}

async fn main() {
    await show(http.Method.Get, "/echo", "", {"X-Me": "hi"})
    await show(http.Method.Get, "/echo", "body", {})
    for m in [http.Method.Post, http.Method.Put, http.Method.Patch, http.Method.Delete] {
        await show(m, "/echo", "", {})
        await show(m, "/echo", "héy", {"Content-Type": "x/y"})
    }
    await show(http.Method.Head, "/echo", "", {})
    await show(http.Method.Get, "/missing", "", {})
    await show(http.Method.Get, "/moved", "", {})
    r = (await http.Http.post("URL/echo", "hello")).unwrap()
    println(json.Json.parse(r.text).unwrap().get("type")?.as_text(), r.headers["content-type"])
    all = await Async.all([http.Http.get("URL/meet"), http.Http.get("URL/meet")])
    for one in all {
        println(one.unwrap().text)
    }
    match await http.Http.get("http://nothing.invalid/") {
        Ok(_) => println("?")
        Err(e) => println(e.starts_with("network error: "))
    }
}
"#;

const EXPECTED: &str = r#"Get /echo 200 true {"method":"GET","body":"","type":"","x":"hi","len":""} a, b
Get /echo failed: a GET request cannot have a body
Post /echo 200 true {"method":"POST","body":"","type":"","x":"","len":"0"} a, b
Post /echo 200 true {"method":"POST","body":"héy","type":"x/y","x":"","len":"4"} a, b
Put /echo 200 true {"method":"PUT","body":"","type":"","x":"","len":"0"} a, b
Put /echo 200 true {"method":"PUT","body":"héy","type":"x/y","x":"","len":"4"} a, b
Patch /echo 200 true {"method":"PATCH","body":"","type":"","x":"","len":"0"} a, b
Patch /echo 200 true {"method":"PATCH","body":"héy","type":"x/y","x":"","len":"4"} a, b
Delete /echo 200 true {"method":"DELETE","body":"","type":"","x":"","len":""} a, b
Delete /echo 200 true {"method":"DELETE","body":"héy","type":"x/y","x":"","len":"4"} a, b
Head /echo 200 true  a, b
Get /missing 404 false nope none
Get /moved 200 true {"method":"GET","body":"","type":"","x":"","len":""} a, b
text/plain;charset=UTF-8 application/json
together
together
true
"#;

/// Answers one request: `/echo` says what it was sent.
fn answer(stream: TcpStream, meet: &std::sync::Barrier) -> std::io::Result<()> {
    let mut input = BufReader::new(stream.try_clone()?);
    let mut first = String::new();
    input.read_line(&mut first)?;
    let mut words = first.split(' ');
    let (method, path) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
    let (mut kind, mut me, mut length) = (String::new(), String::new(), String::new());
    loop {
        let mut line = String::new();
        if input.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        let Some((name, value)) = line.trim().split_once(':') else { continue };
        match name.to_lowercase().as_str() {
            "content-type" => kind = value.trim().to_string(),
            "x-me" => me = value.trim().to_string(),
            "content-length" => length = value.trim().to_string(),
            _ => {}
        }
    }
    let mut body = vec![0; length.parse().unwrap_or(0)];
    input.read_exact(&mut body)?;
    let (status, headers, text) = match path {
        "/echo" => (
            "200 OK",
            "X-Two: a\r\nX-Two: b\r\nContent-Type: application/json\r\n",
            format!(
                r#"{{"method":"{}","body":"{}","type":"{}","x":"{}","len":"{}"}}"#,
                method,
                String::from_utf8_lossy(&body),
                kind,
                me,
                length
            ),
        ),
        "/moved" => ("302 Found", "Location: /echo\r\n", String::new()),
        "/meet" => {
            // Both requests must be under way at once.
            meet.wait();
            ("200 OK", "", "together".to_string())
        }
        _ => ("404 Not Found", "", "nope".to_string()),
    };
    let mut out = stream;
    write!(out, "HTTP/1.1 {}\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n", status, headers, text.len())?;
    if method != "HEAD" {
        out.write_all(text.as_bytes())?;
    }
    out.flush()
}

/// Starts the server and returns its address.
fn serve() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let address = listener.local_addr().expect("an address");
    let meet = std::sync::Arc::new(std::sync::Barrier::new(2));
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let meet = meet.clone();
            std::thread::spawn(move || answer(stream, &meet));
        }
    });
    format!("http://{}", address)
}

fn check(name: &str, flags: &[&str]) {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.kl");
    std::fs::write(&file, PROGRAM.replace("URL", &serve())).expect("write");
    let out = Command::new(env!("CARGO_BIN_EXE_kalinga")).arg("run").args(flags).arg(&file).output().expect("kalinga");
    let stdout = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    assert_eq!(stdout, EXPECTED, "{}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn http_web() {
    if Command::new("node").arg("--version").output().is_err() {
        eprintln!("skipping: Node.js is not installed");
        return;
    }
    check("http_web.kl", &["--web"]);
}

/// Downloads the `ureq` crate the first time.
#[test]
#[ignore]
fn http_native() {
    check("http_native.kl", &[]);
}
