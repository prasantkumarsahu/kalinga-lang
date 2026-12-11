# 21. Async

Threads (chapter 20) run work on other cores. **Async** functions are for the other kind of
waiting: timers, cut-scenes and scripted sequences, many slow jobs that spend most of their
time waiting. An `async fn` can pause with `await` and let other async jobs run in the
meantime, all on one thread, so they can use objects freely.

Kalinga has its async runtime built in: no libraries to choose or set up.

## async fn and await

```kalinga
async fn countdown(name: str, n: int) -> str {
    for i in 0..n {
        println(name, n - i)
        await Time.wait(0.01)
    }
    return name + " done"
}

async fn main() {
    result = await countdown("launch", 3)
    println(result)
}
```

Output:

```text
launch 3
launch 2
launch 1
launch done
```

- Calling an `async fn` gives an `Async<T>`: a job that has not run yet. `await job` runs
  it until it finishes and gives its `T`.
- `await` can only be used inside an `async fn`. `main` can be `async fn main()`.
- `Time.wait(seconds)` is the async pause. (`Time.sleep` stops the whole thread, including
  every other async job.)

## Running jobs at the same time

`Async.all` waits for several jobs at once. While one is waiting, the others run, so three
waits of 0.6 s, 0.2 s and 0.4 s take about 0.6 s in total, not 1.2 s:

```kalinga
class Log {
    var lines: [str]

    fn add(s: str) {
        self.lines.push(s)
    }
}

async fn delayed(log: Log, name: str, seconds: float) -> str {
    await Time.wait(seconds)
    log.add(name)
    return name
}

async fn main() {
    log = Log()
    jobs = [delayed(log, "slow", 0.6), delayed(log, "fast", 0.2), delayed(log, "medium", 0.4)]
    t0 = Time.now()
    names = await Async.all(jobs)
    println(names)
    println(log.lines)
    println("concurrent:", Time.now() - t0 < 1.0)
}
```

Output:

```text
[slow, fast, medium]
[fast, medium, slow]
concurrent: true
```

The results come back in the order of the jobs; the log shows the order they finished in.
Note that all three jobs used the same `Log` object: async jobs share one thread, so
objects are fine here (unlike threads).

## Background jobs

`Async.spawn(job)` starts a job right away and lets it run in the background; `await` it
later to get the result:

```kalinga
async fn load_level(n: int) -> str {
    await Time.wait(0.05)
    return "level {n}"
}

async fn main() {
    loading = Async.spawn(load_level(2))
    println("showing the menu while level 2 loads")
    await Time.wait(0.1)
    println("loaded:", await loading)
}
```

Output:

```text
showing the menu while level 2 loads
loaded: level 2
```

## Waiting for a thread

Heavy computation still belongs on a thread. `await task` waits for a `Thread.spawn` task
without blocking the other async jobs:

```kalinga
fn heavy(n: int) -> int {
    var acc = 0
    for i in 0..n {
        acc = (acc + i) % 1000003
    }
    return acc
}

async fn tick(n: int) -> int {
    for i in 0..n {
        await Time.wait(0.001)
    }
    return n
}

async fn main() {
    task = Thread.spawn(fn() => heavy(3000000))
    ticker = Async.spawn(tick(5))
    v = await task
    println("thread result ok:", v == heavy(3000000), "ticks:", await ticker)
}
```

Output:

```text
thread result ok: true ticks: 5
```

## Async from normal code

`Async.run(job)` runs a job to the end from a function that is not `async`:

```kalinga
async fn answer() -> int {
    await Time.wait(0.01)
    return 42
}

fn main() {
    println("got", Async.run(answer()))
}
```

Output:

```text
got 42
```

## Async methods

A method can be `async` too. It reads and changes the object's fields as usual:

```kalinga
class Player {
    var x: int = 0

    async fn walk(steps: int) {
        for i in 0..steps {
            await Time.wait(0.01)
            self.x += 1
        }
    }

    async fn walk_twice() -> int {
        await self.walk(2)
        await self.walk(3)
        return self.x
    }

    static async fn load() -> Player {
        await Time.wait(0.01)
        return Player()
    }
}

async fn main() {
    p = await Player.load()
    job = Async.spawn(p.walk(10))
    await Time.wait(0.001)
    println("walking, still usable:", p.x < 10)
    await job
    println(await p.walk_twice())
}
```

Output:

```text
walking, still usable: true
15
```

The object is not locked while the method waits, so other jobs can use it and change it:
a field read before an `await` may be different after it.

Interfaces and abstract classes can ask for `async` methods, and an interface can give one
a body. An `async` method can be overridden only by another `async` one, with the same
result:

```kalinga
interface Source {
    async fn load(id: int) -> str

    async fn load_all(n: int) -> [str] {
        var out: [str] = []
        for i in 0..n {
            out.push(await self.load(i))
        }
        return out
    }
}

class Disk : Source {
    override async fn load(id: int) -> str {
        await Time.wait(0.01)
        return "file {id}"
    }
}

async fn main() {
    s: Source = Disk()
    println(await s.load_all(2))
}
```

Output:

```text
[file 0, file 1]
```

- On a **struct**, an `async` method works on a copy of the struct, taken when it is called.
  It cannot change `self`, so it cannot be a `mut fn`.
- `init` cannot call the object's `async` methods: the object is not finished yet. Write a
  `static async fn` that creates it, like `Player.load` above.
- A method that uses `Async.run(self.walk(1))` fails when it runs, as the object is busy
  with that method ([Re-entrant objects](23-safety-and-errors.md#re-entrant-objects)). Make
  it `async` and use `await`.

## Mistakes the compiler catches

Calling an `async fn` without `await` does nothing, so it is an error:

```kalinga error
async fn job() -> int {
    return 1
}

async fn main() {
    job()
}
```

```text
main.kl:6:5: error: calling an `async fn` only prepares it: put `await` in front, or start it with `Async.spawn(...)`
```

```kalinga error
async fn job() -> int {
    return 1
}

fn main() {
    x = await job()
}
```

```text
main.kl:6:9: error: `await` can only be used inside an `async fn` (not inside a lambda)
```

## Library summary

| Call | Gives | Meaning |
|---|---|---|
| `await job` | `T` | runs an `Async<T>` (or waits for a `Task<T>`) |
| `Time.wait(s)` | `Async<void>` | pause without blocking other jobs |
| `Async.spawn(job)` | `Async<T>` | start in the background |
| `Async.all([jobs])` | `Async<[T]>` | wait for all; results in order |
| `Async.run(job)` | `T` | run from non-async code |

## Async or threads?

| Work | Use |
|---|---|
| Waiting: timers, sequences, many slow jobs | async |
| Computing: path finding, generation, number crunching | threads (`Thread.spawn`, `par_map`) |
| Both | spawn the computation on a thread and `await` the task |

In a game made with `std/game` (chapter 22), `update` and `draw` are plain functions
called every frame; use threads for heavy work there.

---

Previous: [20. Threads](20-threads.md) · Next: [22. Making a Game](22-making-a-game.md)
