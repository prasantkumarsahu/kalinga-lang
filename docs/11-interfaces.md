# 11. Interfaces

An **interface** is a list of method signatures with no code. A class that lists the
interface promises to provide all of those methods. Code can then work with "anything
that implements `Drawable`" without knowing the actual classes.

Use inheritance for "is a" relationships (`Dog` is an `Animal`). Use interfaces for "can
do" relationships (a `Document`, a `Chart` and a `Dog` can all be `Printable`).

## Declaring and implementing an interface

```kalinga
interface Describable {
    fn describe() -> str
}

class Book : Describable {
    title: str

    init(title: str) {
        self.title = title
    }

    override fn describe() -> str {
        return "Book: " + self.title
    }
}

class Planet : Describable {
    name: str
    moons: int

    init(name: str, moons: int) {
        self.name = name
        self.moons = moons
    }

    override fn describe() -> str {
        return self.name + " with " + str(self.moons) + " moons"
    }
}

fn main() {
    things: [Describable] = [Book("Dune"), Planet("Mars", 2)]
    for t in things {
        println(t.describe())
    }
}
```

```text
Book: Dune
Mars with 2 moons
```

- Interface methods are written like method headers: `fn name(params) -> type`, no body.
- Implementing methods are marked `override fn`, exactly like methods that replace a base
  class method. In `class Book : Describable` you cannot tell from the `:` line whether
  `Describable` is a class or an interface, so every method that comes from something after
  `:` is marked the same way. Forgetting it is an error:

```text
error: method `describe` implements `Describable.describe`; mark it `override fn`
```

- The class must provide **every** method with the **same** signature:

```text
error: `Book` does not implement `Describable.describe() -> str`
```

## Interfaces as types

An interface name can be used as a type for variables, parameters, return values, array
elements and optionals. Only the interface's methods can be called through it:

```kalinga
interface Scorer {
    fn score(word: str) -> int
}

class LengthScorer : Scorer {
    override fn score(word: str) -> int {
        return len(word)
    }
}

class VowelScorer : Scorer {
    override fn score(word: str) -> int {
        var n = 0
        for ch in word {
            if "aeiou".contains(ch) {
                n += 1
            }
        }
        return n
    }
}

fn best(words: [str], s: Scorer) -> str {
    var top = words[0]
    for w in words {
        if s.score(w) > s.score(top) {
            top = w
        }
    }
    return top
}

fn main() {
    words = ["sky", "banana", "queue"]
    println(best(words, LengthScorer()))
    println(best(words, VowelScorer()))
}
```

```text
banana
queue
```

Interfaces cannot be created directly (`Scorer()` is an error) and have no fields.

## Base class and interfaces together

After `:`, list at most one base class plus any number of interfaces, separated by
commas. Writing the base class first is the convention:

```kalinga
interface Printable {
    fn to_text() -> str
}

interface Priced {
    fn price() -> float
}

class Item {
    name: str
    init(name: str) {
        self.name = name
    }
}

class Laptop : Item, Printable, Priced {
    override fn to_text() -> str {
        return "Laptop(" + self.name + ")"
    }

    override fn price() -> float {
        return 999.0
    }
}

fn total(items: [Priced]) -> float {
    var sum = 0.0
    for i in items {
        sum += i.price()
    }
    return sum
}

fn main() {
    l = Laptop("Zen")
    p: Printable = l
    println(p.to_text(), total([l, Laptop("Pro")]))
}
```

```text
Laptop(Zen) 1998.0
```

## Interfaces and inheritance

- A method required by an interface may be inherited from the base class.
- Subclasses automatically implement every interface their base class implements, and may
  override those methods.

```kalinga
interface Speaker {
    fn speak() -> str
}

class Robot {
    fn speak() -> str {
        return "beep"
    }
}

class Droid : Robot, Speaker {
    // speak() is inherited from Robot, which satisfies Speaker
}

class Chatbot : Droid {
    override fn speak() -> str {
        return "hello there"
    }
}

fn main() {
    voices: [Speaker] = [Droid(), Chatbot()]
    for v in voices {
        println(v.speak())
    }
}
```

```text
beep
hello there
```

## Interfaces extending interfaces

An interface can build on others with `:`. A class implementing it must provide all the
methods, and its values can be used as any of the interfaces:

```kalinga
interface Named {
    fn name() -> str
}

interface Pet : Named {
    fn sound() -> str
}

class Dog : Pet {
    override fn name() -> str {
        return "Rex"
    }

    override fn sound() -> str {
        return "woof"
    }
}

fn greet(n: Named) {
    println("hello", n.name())
}

fn main() {
    p: Pet = Dog()
    println(p.name(), p.sound())
    greet(p) // a Pet is also a Named
}
```

```text
Rex woof
hello Rex
```

## Generic interfaces

An interface can take type parameters, like a generic class. A class implements it for
particular types, and a value of the interface type names them too:

```kalinga
interface Store<T> {
    fn get() -> T
    fn put(x: T)
}

interface Cache<T> : Store<T> {
    fn clear()
}

class Counter : Store<int> {
    var n: int = 0

    override fn get() -> int {
        return self.n
    }

    override fn put(x: int) {
        self.n = x
    }
}

class Notes : Cache<str> {
    var text: str = ""

    override fn get() -> str {
        return self.text
    }

    override fn put(x: str) {
        self.text = self.text + x + ";"
    }

    override fn clear() {
        self.text = ""
    }
}

fn fill<T>(s: Store<T>, items: [T]) {
    for x in items {
        s.put(x)
    }
}

fn main() {
    c = Counter()
    fill(c, [1, 2, 3])
    println(c.get())
    notes = Notes()
    fill(notes, ["milk", "eggs"])
    s: Store<str> = notes
    println(s.get())
}
```

```text
3
milk;eggs;
```

- `Counter : Store<int>` means `T` is `int` in every `Store` method `Counter` writes, so
  its `get` returns `int`.
- `Cache<T> : Store<T>` passes its own `T` on; a `Notes` is a `Cache<str>` and so also a
  `Store<str>`.
- A `Store<int>` and a `Store<str>` are different types.
- A generic class can implement one for its own `T` (`class Shelf<T> : Store<T>`), and an
  interface's methods can have their own type parameters (`fn map<R>(f: fn(T) -> R) -> [R]`):
  see [Generics](13-generics.md#inheritance-and-interfaces).
- Bounds can name a generic interface: `fn bump<S: Store<int>>(s: S)`.

## Default methods

An interface method can have a body. Every class that implements the interface gets it, and
can replace it with `override fn`:

```kalinga
interface Named {
    fn name() -> str

    fn greet() -> str {
        return "Hello, {self.name()}"
    }

    fn shout() -> str {
        return self.greet().upper()
    }
}

class Dog : Named {
    override fn name() -> str {
        return "Rex"
    }
}

class Cat : Named {
    override fn name() -> str {
        return "Tom"
    }

    override fn greet() -> str {
        return "Meow from {self.name()}"
    }
}

fn main() {
    println(Dog().greet())
    println(Cat().shout())
    all: [Named] = [Dog(), Cat()]
    for n in all {
        println(n.greet())
    }
}
```

```text
Hello, Rex
MEOW FROM TOM
Hello, Rex
Meow from Tom
```

- Inside a default method, `self` is the interface value: it can call the interface's
  methods (and those of interfaces it extends), which run the class's versions — `Cat`'s
  `shout` uses `Cat`'s own `greet`. It cannot read fields or pass `self` on.
- A class only writes the methods without a default (and those it wants to change).
- When two interfaces of one class give the same method a default, the class must choose
  by writing `override fn` for it.

## Limits in this version

- Interfaces contain only methods: no fields.
- Two interfaces listed by one class should not declare methods with the same name.

---

Previous: [10. Inheritance](10-inheritance.md) · Next: [12. Lambdas and Function Values](12-lambdas.md)
