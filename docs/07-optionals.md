# 7. Optionals

Kalinga has **no null**. A normal `int`, `str` or object variable always holds a real
value. When "there might be nothing" is a real possibility, you say so in the type with
`?` — and the compiler makes sure you handle the empty case.

## Declaring optionals

`T?` means "a `T`, or `none`":

```kalinga
fn main() {
    var nickname: str? = none
    println(nickname)
    nickname = "Kali" // a plain str is wrapped automatically
    println(nickname)
}
```

```text
none
Kali
```

`none` on its own has no type, so a variable holding it needs an annotation:
`x = none` is an error, `x: int? = none` is fine.

## Using the value: if name = value

You cannot use an `int?` where an `int` is needed. Unwrap it with `if name = value`:

```kalinga
fn find_index(items: [str], target: str) -> int? {
    for i in 0..len(items) {
        if items[i] == target {
            return i
        }
    }
    return none
}

fn main() {
    colors = ["red", "green", "blue"]

    if i = find_index(colors, "green") {
        println("green is at", i)
    }

    if i = find_index(colors, "pink") {
        println("pink is at", i)
    } else {
        println("no pink")
    }
}
```

```text
green is at 1
no pink
```

Inside the first block, `i` is a plain `int`. It only exists inside that block. In a
condition, `=` always unwraps an optional; to compare, write `==` (`if i = 5` is an
error).

`if name = value` also works as a value, with an `else` (like [`if`](03-control-flow.md)):

```kalinga
fn main() {
    ages: {str: int} = {"Asha": 30}
    a = if n = ages.get("Asha") { n + 1 } else { 0 }
    r = if n = ages.get("Ravi") { n + 1 } else { 0 }
    println(a, r)
}
```

```text
31 0
```

`while name = value` works the same way and repeats until the value is `none` (see
[Control flow](03-control-flow.md#while-name--value)).

## Chaining: a?.b

`value?.name` reads a field of an optional's value, and `value?.name(...)` calls a
method on it. When `value` is `none`, nothing is read or called, and the result is
`none`. The result is optional: `p?.age` is an `int?`. When the field or method is
already optional, the result stays a single optional (`p?.home` is `Address?`, not
`Address??`), so you can chain one `?.` after another:

```kalinga
class Address {
    city: str
    init(city: str) {
        self.city = city
    }
}

class Person {
    name: str
    home: Address?
    init(name: str, home: Address?) {
        self.name = name
        self.home = home
    }
    fn greet() {
        println("hi, I am {self.name}")
    }
}

fn main() {
    people: [Person?] = [Person("Asha", Address("Puri")), Person("Ravi", none), none]
    for p in people {
        println(p?.name, p?.home?.city, p?.home?.city?.len())
        p?.greet()
    }
}
```

```text
Asha Puri 4
hi, I am Asha
Ravi none none
hi, I am Ravi
none none none
```

A method that returns nothing (like `greet`) is called only when there is a value, and
the chain is then a statement on its own. Use `.` when the value cannot be `none`: `?.`
on a plain `Person` is an error. `.` on an optional is an error that suggests `?.`:

```kalinga error
class Person {
    name: str = "Asha"
}

fn main() {
    p: Person? = Person()
    println(p.name)
}
```

```text
main.kl:7:14: error: `Person?` may be `none`; use `?.name` (or `if x = value { ... }`) to read `name`
```

`value?` without a `.` after it is different: in a function that returns an optional, it
returns `none` from the whole function (see [Passing errors on with
`?`](16-error-handling.md#passing-errors-on-with-)). Before 0.8, `x?.y` meant that,
followed by `.y`; `kalinga fix` rewrites such code to `(x?).y` (see
[Stability](27-stability.md)).

## Comparing with none

`== none` and `!= none` test whether a value is present:

```kalinga
fn main() {
    var cache: int? = none
    if cache == none {
        cache = 42
    }
    println(cache != none, cache)
}
```

```text
true 42
```

## Why this matters

Forgetting the empty case is a compile error, not a crash at 2 AM:

```kalinga error
fn first(xs: [int]) -> int? {
    if len(xs) == 0 {
        return none
    }
    return xs[0]
}

fn main() {
    n = first([1, 2])
    println(n + 1)
}
```

```text
main.kl:10:15: error: cannot apply `+` to `int?` and `int`
```

## Where optionals appear

- Function results that may be missing: `fn find(...) -> int?`
- `array.pop()` returns `T?` because the array may be empty.
- Object fields that may be unset: `next: Node?` (see [Classes](09-classes.md#fields-that-hold-objects)).

Optionals of objects work the same way:

```kalinga
class User {
    name: str
    init(name: str) {
        self.name = name
    }
}

fn lookup(id: int) -> User? {
    if id == 1 {
        return User("Asha")
    }
    return none
}

fn main() {
    for id in 1..3 {
        if u = lookup(id) {
            println(id, "->", u.name)
        } else {
            println(id, "-> not found")
        }
    }
}
```

```text
1 -> Asha
2 -> not found
```

---

Previous: [6. Maps](06-maps.md) · Next: [8. Enums and match](08-enums-and-match.md)
