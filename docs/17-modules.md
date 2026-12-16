# 17. Modules

A directory is a module. In a package named `shop`, the root is `src/` and a
directory such as `src/users/` is `shop.users`. A file can move or be split
inside that directory without changing any import.

## A module with two files

`src/users/model.kl`

```kalinga
public struct User {
    name: str
}
```

`src/users/service.kl`

```kalinga
fn clean(name: str) -> str {
    return name.trim()
}

public fn create(name: str) -> User {
    return User(clean(name))
}
```

`src/main.kl`

```kalinga
import shop.users

fn main() {
    user: users.User = users.create("  Asha  ")
    println(user.name)
}
```

All sibling files can use `clean`, `User` and `create` directly. Only `User` and
`create` are public. An external call to `users.clean` fails at compile time.
A public signature must use public types. Existing visibility rules for members
of classes and structs still apply. Top-level `private` makes the default explicit.

## Importing a module

- `import shop.users` binds `users` in the importing file. Write
  `import shop.users as u` to use `u.User` and `u.create` instead.
- The namespace is local to that file. Imports are never re-exported.
- A subdirectory is a separate module, including when accessed from its parent.
  Import it by its full name, for example `import shop.users.auth`.
- A package named `my-shop` uses `my_shop` as its root. The name `std` is reserved.
- A standalone program uses its directory name as the root. Keep independent
  programs in separate folders. For example, run `kalinga run examples/shapes/main.kl`.
- Import cycles are errors. Move shared declarations into a third module.
- A reachable module includes all its direct `.kl` files. Two declarations in a
  module cannot have the same name. Libraries need no entry file.

## Standard modules

```kalinga
import std.json as j

fn main() {
    println(j.Json.from_int(42))
}
```

See [Standard Library](15-standard-library.md), [Packages](18-packages.md)
and [Web](29-web.md). Import each module you use, including `std.http` for
requests from web pages and `std.math2d` for vectors in games.

## Migrating

Run `kalinga fix src/` on a clean working tree. Review changes, make the
declarations intended for callers public, and run `utkal check`. For imports
that cross directories the tool may ask you to choose module boundaries
manually. Move independent programs to separate directories first.

---

Previous: [16. Error Handling](16-error-handling.md) · Next: [18. Packages](18-packages.md)
