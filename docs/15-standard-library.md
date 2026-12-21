# 15. Standard Library: Math, Random, Time, Files, JSON, HTTP

Three built-in libraries are always available: `Math`, `Random` and `Time`. They are used
like static methods: `Math.sqrt(2.0)`. Files and folders come with `import std.fs`
([below](#files-and-folders-stdfs)), JSON with `import std.json`
([below](#json-stdjson)), HTTP clients and native servers with `import std.http`
([below](#http-stdhttp)), and values that keep each other up to date with
`import std.reactive` ([chapter 28](28-reactive.md)).

## Math

```kalinga
fn main() {
    println(Math.sqrt(16), Math.pow(2, 10), Math.hypot(3, 4))
    println(Math.abs(-7), Math.abs(-2.5), Math.min(3, 9), Math.max(0.5, 1.5))
    println(Math.clamp(150, 0, 100), Math.lerp(0, 10, 0.25))
    println(Math.floor(2.7), Math.ceil(2.1), Math.round(2.5))
    println(Math.round(Math.sin(Math.PI / 2.0) * 100.0))
}
```

```text
4.0 1024.0 5.0
7 2.5 3 1.5
100 2.5
2.0 3.0 3.0
100.0
```

| Function | Returns | Notes |
|---|---|---|
| `sqrt(x)`, `pow(x, y)`, `exp(x)`, `ln(x)`, `log10(x)` | `float` | |
| `sin(x)`, `cos(x)`, `tan(x)`, `asin(x)`, `acos(x)`, `atan(x)` | `float` | radians |
| `atan2(y, x)`, `hypot(x, y)` | `float` | angle and length of a vector |
| `floor(x)`, `ceil(x)`, `round(x)` | `float` | `round` rounds halves away from zero; use `int(...)` for an `int` |
| `lerp(a, b, t)` | `float` | `a + (b - a) * t` |
| `abs(x)`, `sign(x)` | same as `x` | `int` or `float` |
| `min(a, b)`, `max(a, b)`, `clamp(x, lo, hi)` | same as arguments | all `int` or all `float` |
| `Math.PI`, `Math.TAU`, `Math.E`, `Math.INF` | `float` | constants |

Functions that return `float` also accept `int` arguments (`Math.sqrt(16)`), as a
convenience. `min`, `max` and `clamp` need all `int` or all `float` values.

## Random

```kalinga
fn main() {
    Random.seed(42)        // optional: makes the sequence repeatable
    die = Random.int(1, 7) // 1 to 6 (the upper bound is excluded)
    unit = Random.float()  // 0.0 up to (not including) 1.0
    println(die >= 1 && die <= 6, unit >= 0.0 && unit < 1.0)

    var deck = [1, 2, 3, 4, 5]
    Random.shuffle(deck)
    if card = Random.pick(deck) {
        println("picked a card:", card >= 1 && card <= 5)
    }
    println(Random.chance(1.0), Random.chance(0.0))
}
```

```text
true true
picked a card: true
true false
```

| Function | Returns | Notes |
|---|---|---|
| `int(lo, hi)` | `int` | `lo` included, `hi` excluded; `hi` must be greater than `lo` |
| `float()` | `float` | from 0.0 up to (not including) 1.0 |
| `chance(p)` | `bool` | `true` with probability `p` |
| `pick(items)` | `T?` | a random element, or `none` for an empty array |
| `shuffle(items)` | — | shuffles a `var` array in place |
| `seed(n)` | — | the same seed always gives the same numbers |

Without `seed`, the numbers differ on every run. The generator is fast but **not** suitable
for passwords or other security uses.

## Time

```kalinga
fn main() {
    start = Time.now()
    Time.sleep(0.05)
    elapsed = Time.now() - start
    println(elapsed >= 0.05, elapsed < 1.0)
    println(Time.millis() > 0)
}
```

```text
true true
true
```

| Function | Returns | Notes |
|---|---|---|
| `now()` | `float` | seconds since the program started; use differences for frame timing |
| `millis()` | `int` | milliseconds since 1970 (the wall clock) |
| `sleep(seconds)` | — | pauses the program |
| `wait(seconds)` | `Async<void>` | pauses an `async fn` without blocking other async jobs (chapter 21) |

A typical frame loop measures the time since the last frame and moves things by that much:

```kalinga
fn main() {
    var x = 0.0
    speed = 100.0 // units per second
    var last = Time.now()
    for frame in 0..3 {
        Time.sleep(0.01)
        now = Time.now()
        dt = now - last
        last = now
        x += speed * dt
    }
    println(x > 2.0)
}
```

```text
true
```

## Files and folders: std.fs

`import std.fs` gives `File`, `Dir` and `Path`. Paths are relative to the folder the
program runs in, and `/` works on every system. Everything that can fail returns a
`Result` (see [Error Handling](16-error-handling.md)) whose error says what went wrong:

```kalinga
import std.fs

fn save(score: int) -> Result<void, str> {
    fs.Dir.create("saves")?
    fs.File.write(fs.Path.join("saves", "best.txt"), "{score}\n")?
    return Ok()
}

fn load() -> Result<int, str> {
    text = fs.File.read("saves/best.txt")?
    if n = text.trim().parse_int() {
        return Ok(n)
    }
    return Err("the save file is damaged")
}

fn main() {
    save(420).unwrap()
    println(load(), fs.Dir.list("saves").unwrap())
    match fs.File.read("missing.txt") {
        Ok(text) => println(text)
        Err(e) => println(e)
    }
}
```

```text
Ok(420) [best.txt]
cannot read `missing.txt`: not found
```

| Function | Returns | Notes |
|---|---|---|
| `File.read(path)` | `Result<str, str>` | the whole file as text |
| `File.read_lines(path)` | `Result<[str], str>` | the lines, without line endings |
| `File.write(path, text)` | `Result<void, str>` | creates the file or replaces its contents |
| `File.append(path, text)` | `Result<void, str>` | adds to the end, creating the file if needed |
| `File.exists(path)` | `bool` | an existing file (not a folder) |
| `File.delete(path)`, `File.copy(from, to)`, `File.rename(from, to)` | `Result<void, str>` | `rename` also moves folders |
| `Dir.list(path)` | `Result<[str], str>` | names inside, sorted |
| `Dir.create(path)` | `Result<void, str>` | also creates missing parent folders |
| `Dir.exists(path)` | `bool` | an existing folder |
| `Dir.delete(path)` | `Result<void, str>` | the folder must be empty |
| `Path.join(a, b)` | `str` | `"saves" + "/" + "best.txt"` |
| `Path.name(p)`, `Path.parent(p)`, `Path.extension(p)` | `str` | `"best.txt"`, `"saves"`, `"txt"` |

## JSON: std.json

`import std.json` reads and writes JSON. `Json.parse(text)` gives a `Result`, whose error
says where the text is wrong. `get(key)`, `at(index)` and the `as_...` methods look inside
and give `none` when something is missing or of another kind, so they chain with `?.`:

```kalinga
import std.json

fn main() {
    text = "{{\"user\": {{\"name\": \"Asha\", \"age\": 20}}, \"tags\": [\"a\", \"b\"]}}"
    doc = json.Json.parse(text).unwrap()
    if name = doc.get("user")?.get("name")?.as_text() {
        println("hello {name}")
    }
    println(doc.get("user")?.get("email")?.as_text())
    if tags = doc.get("tags")?.as_list() {
        for tag in tags {
            println(tag.as_text())
        }
    }

    reply = json.Json.from_object({
        "ok": json.Json.from_bool(true),
        "scores": json.Json.from_list([json.Json.from_int(3), json.Json.from_float(4.5)]),
    })
    println(reply)

    match json.Json.parse("[1, 2") {
        Ok(_) => println("fine")
        Err(e) => println(e)
    }
}
```

```text
hello Asha
none
a
b
{"ok":true,"scores":[3,4.5]}
line 1, column 6: expected `,` or `]`
```

| Call | Gives |
|---|---|
| `Json.parse(text)` | `Result<Json, str>` |
| `json.get(key)` | an object's field, `Json?` |
| `json.at(index)` | a list's item, `Json?` |
| `as_text()`, `as_int()`, `as_float()`, `as_bool()` | the value as `str?`, `int?`, `float?`, `bool?` |
| `as_list()`, `as_object()` | `[Json]?`, `{str: Json}?` |
| `is_null()` | `bool` |
| `Json.from_text(s)`, `from_int(n)`, `from_float(x)`, `from_bool(b)`, `from_list(items)`, `from_object(fields)`, `Json.null()` | a new `Json` |
| `json.as_str()` (or printing it) | JSON text on one line |
| `json.pretty()` | JSON text over several lines |

- `as_int()` accepts `3` and `3.0`, and `as_float()` any number.
- An object's fields are kept, and written, sorted by name.
- `json.value` is an enum (`Null`, `Bool`, `Int`, `Float`, `Text`, `List`, `Object`), for
  `match`.
- A `Json` is a value, so `get` and `at` copy what they give. To go through a long list,
  use `as_list()` once rather than `at(i)` each time.

## HTTP: std.http

`import std.http` sends HTTP requests, from native programs and from web pages alike.
The calls are `async` ([chapter 21](21-async.md)):

```kalinga
import std.http
import std.json

async fn user_name(id: int) -> Result<str, str> {
    r = (await http.Http.get("https://example.com/users/{id}"))?
    if !r.ok() {
        return Err("the server answered {r.status}")
    }
    doc = json.Json.parse(r.text)?
    if name = doc.get("name")?.as_text() {
        return Ok(name)
    }
    return Err("the answer has no name")
}
```

| Call | Does |
|---|---|
| `Http.get(url)` | a `GET` request |
| `Http.post(url, body)` | a `POST` request with text as its body |
| `Http.send(method, url, body, headers)` | any request: `Http.send(Method.Put, url, "{{}}", {"Content-Type": "application/json"})` |

- All three give `Result<Response, str>`. The error is a network failure; a response of any
  status, 404 included, is `Ok`.
- A `Response` has the fields `status`, `text` and `headers` (by lowercase name), and the
  methods `ok()` (status 200 to 299) and `header(name)` (`str?`).
- `Method` is `Get`, `Post`, `Put`, `Patch`, `Delete`, `Head` or `Options`. A `GET` or
  `HEAD` request cannot have a body; for the others, `""` sends none.
- Requests started together run together: `await Async.all([Http.get(a), Http.get(b)])`.
- Code that is not `async` can wait for one with `Async.run(Http.get(url))`.
- A native program uses the [ureq](https://crates.io/crates/ureq) crate (with HTTPS built
  in), so its first build downloads and compiles that. On the web it is the browser's
  `fetch`, with the browser's rules about other sites (CORS).

## Native HTTP and HTTPS servers

Run `kalinga run examples/server/main.kl` from the repository root. In another
terminal, try these requests.

```sh
curl http://127.0.0.1:8080/hello/Asha
curl http://127.0.0.1:8080/health
curl -d hello http://127.0.0.1:8080/echo
```

This route matches one path segment and passes it to a synchronous handler.

```kalinga
import std.http

fn hello(req: http.Request) -> http.Response {
    name = req.params["name"]
    return http.text(200, "Hello, {name}!")
}

fn start() -> Result<void, str> {
    app = http.Router()
    app.get("/hello/:name", hello)?
    return app.listen("127.0.0.1:8080")
}
```

- Register handlers with `get`, `post`, `put`, `patch`, `delete`, `head`, `options`
  or `route("PUT", path, handler)`. Use `?` to propagate invalid patterns,
  conflicting routes and bind errors. A literal segment takes priority over
  a parameter for the same method. Trailing slashes matter.
- `req.method` is the HTTP method. `req.path` and `req.params` retain URL escapes.
  `req.query` decodes percent escapes and converts plus signs to spaces.
  Repeated query keys keep the last value. Use `req.header("Content-Type")`
  for a case-insensitive lookup or `req.headers` for the lowercase keys.
- `req.body` holds UTF-8 text. Invalid UTF-8 returns 400 and bodies over 1 MiB
  return 413. Use `std.json` to parse and serialize JSON.
- Return `http.text(status, body)`, `http.json(status, encoded_json)`
  or `http.Response(status, body, headers)`. The JSON helper sets
  the media type and expects an already serialized string.
- Unknown paths return 404. Unsupported methods on a known path return 405
  with an `Allow` header. HEAD falls back to GET and omits the response body.
- `listen` blocks and serves one request at a time. Stop the example with Ctrl+C.
  For a bounded loop, use `address = app.bind("127.0.0.1:0")?` to get an
  OS-assigned address, then call `app.serve_one()?` for each request.

### Serve HTTPS

Use the same router and handlers. Replace the final `listen` call with this
line, supplying paths to a PEM certificate chain (leaf first) and the matching
unencrypted PKCS#8 or RSA private key.

```kalinga
return app.listen_tls("127.0.0.1:8443", "cert.pem", "key.pem")
```

For a local test, generate a one-day certificate in a temporary working
directory. Run the compiled example from that directory after changing the
listener. Keep the private key out of source control.

```sh
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=localhost \
  -addext 'subjectAltName=DNS:localhost' -keyout key.pem -out cert.pem
curl --cacert cert.pem https://localhost:8443/hello/Asha
```

`bind_tls(address, certificate, key)` returns the bound address for use with
`serve_one()`. A TLS listener accepts HTTPS only. A failed TLS setup returns
an error without starting a plaintext listener. Each router owns one listener.

This first version handles requests sequentially and has no handler timeouts.
The native server uses `tiny_http` with Rustls, `matchit` and `form_urlencoded`.
Web builds keep the client and shared data types and omit the native router.

---

Previous: [14. Structs and Operators](14-structs-and-operators.md) · Next: [16. Error Handling](16-error-handling.md)
