// Native transport for std.server. Only the calling thread runs Kalinga handlers.
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::Read;
use std::rc::Rc;
use tiny_http::{Header, Request, Response, Server};

type Fields = BTreeMap<String, String>;
type Reply = (i64, String, Fields);
type Handler = Rc<dyn Fn(String, String, Fields, Fields, Fields, String) -> Reply>;
const BODY_LIMIT: usize = 1024 * 1024;

#[derive(Default)]
struct State {
    listener: Option<Rc<Server>>,
    methods: BTreeMap<String, matchit::Router<Handler>>,
}

#[derive(Clone, Default)]
pub struct NativeRoutes(Rc<RefCell<State>>);

pub fn server_new() -> NativeRoutes {
    NativeRoutes::default()
}

pub fn server_add(routes: NativeRoutes, method: String, pattern: String, handler: Handler) -> Result<(), String> {
    let method = method.to_ascii_uppercase();
    if !matches!(method.as_str(), "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS") {
        return Err(format!("unsupported method {method}"));
    }
    if !pattern.starts_with('/') || pattern.contains(['?', '#', '{', '}']) || pattern.chars().any(char::is_whitespace) {
        return Err(format!("invalid route path {pattern}"));
    }
    // Kalinga strings interpolate braces, so use :name for whole path segments.
    let mut names = std::collections::HashSet::new();
    let mut key = String::new();
    for part in pattern.split('/').skip(1) {
        key.push('/');
        if let Some(name) = part.strip_prefix(':') {
            if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') || !names.insert(name) {
                return Err(format!("invalid or duplicate parameter in {pattern}"));
            }
            key.push('{');
            key.push_str(name);
            key.push('}');
        } else {
            key.push_str(part);
        }
    }
    routes
        .0
        .borrow_mut()
        .methods
        .entry(method.clone())
        .or_default()
        .insert(key, handler)
        .map_err(|e| format!("{method} {pattern}: {e}"))
}

pub fn server_bind(routes: NativeRoutes, address: String) -> Result<String, String> {
    bind(routes, address, None)
}

pub fn server_bind_tls(routes: NativeRoutes, address: String, cert: String, key: String) -> Result<String, String> {
    let certificate = std::fs::read(cert).map_err(|e| format!("read TLS certificate: {e}"))?;
    let private_key = std::fs::read(key).map_err(|e| format!("read TLS key: {e}"))?;
    // tiny_http 0.12 assumes one of these key parsers succeeds. Reject malformed
    // or encrypted files before handing them to the listener.
    let invalid = || "expected an unencrypted PEM private key (PKCS#8 or RSA)".to_string();
    let keys = rustls_pemfile::pkcs8_private_keys(&mut private_key.as_slice()).map_err(|_| invalid())?;
    if keys.is_empty()
        && rustls_pemfile::rsa_private_keys(&mut private_key.as_slice()).map_err(|_| invalid())?.is_empty()
    {
        return Err(invalid());
    }
    bind(routes, address, Some(tiny_http::SslConfig { certificate, private_key }))
}

fn bind(routes: NativeRoutes, address: String, tls: Option<tiny_http::SslConfig>) -> Result<String, String> {
    let mut state = routes.0.borrow_mut();
    if state.listener.is_some() {
        return Err("router already bound".into());
    }
    let listener = match tls {
        Some(config) => Server::https(&address, config),
        None => Server::http(&address),
    }
    .map_err(|e| format!("bind {address}: {e}"))?;
    let bound = listener.server_addr().to_string();
    state.listener = Some(Rc::new(listener));
    Ok(bound)
}

fn find(state: &State, method: &str, path: &str) -> Result<(Handler, Fields), String> {
    let lookup = |verb: &str| state.methods.get(verb)?.at(path).ok();
    if let Some(hit) = lookup(method).or_else(|| if method == "HEAD" { lookup("GET") } else { None }) {
        let params = hit.params.iter().map(|(k, v)| (k.to_owned(), v.to_owned())).collect();
        return Ok((hit.value.clone(), params));
    }
    let mut allow: Vec<_> = state.methods.keys().filter(|m| lookup(m).is_some()).map(String::as_str).collect();
    if allow.contains(&"GET") && !allow.contains(&"HEAD") {
        allow.push("HEAD");
    }
    Err(allow.join(", "))
}

fn reject(req: Request, status: u16, message: &str) {
    let _ = req.respond(Response::from_string(message).with_status_code(status));
}

pub fn server_one(routes: NativeRoutes) -> Result<(), String> {
    let listener = routes.0.borrow().listener.clone().ok_or("bind the router before serving")?;
    let req = listener.recv().map_err(|e| format!("accept: {e}"))?;
    handle(req, routes);
    Ok(())
}

fn handle(mut req: Request, routes: NativeRoutes) {
    let method = req.method().as_str().to_owned();
    let (path, query) = req.url().split_once('?').unwrap_or((req.url(), ""));
    if !path.starts_with('/') {
        return reject(req, 400, "Bad Request");
    }
    let (handler, params) = match find(&routes.0.borrow(), &method, path) {
        Ok(hit) => hit,
        Err(allow) if allow.is_empty() => return reject(req, 404, "Not Found"),
        Err(allow) => {
            let header = Header::from_bytes("Allow", allow).expect("known methods");
            let _ = req.respond(Response::from_string("Method Not Allowed").with_status_code(405).with_header(header));
            return;
        }
    };
    let query = form_urlencoded::parse(query.as_bytes()).into_owned().collect();
    let path = path.to_owned();
    let headers =
        req.headers().iter().map(|h| (h.field.as_str().as_str().to_ascii_lowercase(), h.value.to_string())).collect();
    if req.body_length().is_some_and(|n| n > BODY_LIMIT) {
        return reject(req, 413, "Payload Too Large");
    }
    let mut bytes = Vec::new();
    if req.as_reader().take(BODY_LIMIT as u64 + 1).read_to_end(&mut bytes).is_err() {
        return reject(req, 400, "Bad Request");
    }
    if bytes.len() > BODY_LIMIT {
        return reject(req, 413, "Payload Too Large");
    }
    let Ok(body) = String::from_utf8(bytes) else {
        return reject(req, 400, "Expected UTF-8");
    };
    let (status, body, headers) = handler(method, path, params, query, headers, body);
    if !(200..=599).contains(&status) {
        return reject(req, 500, "Invalid response");
    }
    let body = if matches!(status, 204 | 205 | 304) { String::new() } else { body };
    let mut response = Response::from_data(body.into_bytes()).with_status_code(status as u16);
    for (name, value) in headers {
        if name.is_empty()
            || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
            || value.bytes().any(|b| !b.is_ascii_graphic() && b != b' ')
            || matches!(
                name.to_ascii_lowercase().as_str(),
                "content-length" | "transfer-encoding" | "connection" | "upgrade" | "trailer"
            )
        {
            return reject(req, 500, "Invalid response header");
        }
        let Ok(header) = Header::from_bytes(name, value) else {
            return reject(req, 500, "Invalid response header");
        };
        response.add_header(header);
    }
    // A disconnected client must not stop the listener.
    let _ = req.respond(response);
}
