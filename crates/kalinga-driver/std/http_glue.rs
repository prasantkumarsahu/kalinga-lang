// Rust side of `std/http`. A request runs on a thread of its own, which wakes the async
// code waiting for it.
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};
use std::time::Duration;

use ureq::http;

type Reply = Result<(i64, String, BTreeMap<String, String>), String>;

pub fn http_fetch(
    method: String,
    url: String,
    body: String,
    headers: BTreeMap<String, String>,
) -> crate::__Async<Reply> {
    // The reply once it is there, and who waits for it.
    let state: Arc<Mutex<(Option<Reply>, Option<Waker>)>> = Arc::default();
    let mut request = Some((method, url, body, headers));
    crate::__Async::new(std::future::poll_fn(move |cx| {
        {
            let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(reply) = s.0.take() {
                return Poll::Ready(reply);
            }
            s.1 = Some(cx.waker().clone());
        }
        // The request starts when it is first waited for.
        if let Some((method, url, body, headers)) = request.take() {
            let state = state.clone();
            let started = std::thread::Builder::new().spawn(move || {
                let reply = send(&method, &url, body, &headers);
                let waker = {
                    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                    s.0 = Some(reply);
                    s.1.take()
                };
                if let Some(w) = waker {
                    w.wake();
                }
            });
            if let Err(e) = started {
                return Poll::Ready(Err(format!("network error: {}", e)));
            }
        }
        Poll::Pending
    }))
}

fn send(method: &str, url: &str, body: String, headers: &BTreeMap<String, String>) -> Reply {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .allow_non_standard_methods(true)
        .timeout_connect(Some(Duration::from_secs(30)))
        .user_agent("kalinga")
        .build()
        .into();
    let mut request = http::Request::builder().method(method).uri(url);
    for (name, value) in headers {
        request = request.header(name, value);
    }
    let sent = if body.is_empty() {
        // Some servers refuse a `POST` that does not say how long it is.
        if matches!(method, "POST" | "PUT" | "PATCH") {
            request = request.header("content-length", "0");
        }
        request.body(()).map_err(ureq::Error::from).and_then(|r| agent.run(r))
    } else {
        if !headers.keys().any(|k| k.eq_ignore_ascii_case("content-type")) {
            request = request.header("content-type", "text/plain;charset=UTF-8");
        }
        request.body(body).map_err(ureq::Error::from).and_then(|r| agent.run(r))
    };
    let mut response = sent.map_err(|e| format!("network error: {}", e))?;
    let mut got: BTreeMap<String, String> = BTreeMap::new();
    for (name, value) in response.headers() {
        let value = String::from_utf8_lossy(value.as_bytes());
        // A header sent several times is one value, as in a browser.
        got.entry(name.as_str().to_string())
            .and_modify(|v| {
                v.push_str(", ");
                v.push_str(&value);
            })
            .or_insert_with(|| value.to_string());
    }
    let status = i64::from(response.status().as_u16());
    let bytes = response
        .body_mut()
        .with_config()
        .limit(u64::MAX)
        .read_to_vec()
        .map_err(|e| format!("network error: {}", e))?;
    Ok((status, String::from_utf8_lossy(&bytes).into_owned(), got))
}
