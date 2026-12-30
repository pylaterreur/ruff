# The `strict` rule group

The `strict` group enables additional soundness checks that are disabled by default. They report
code that ty otherwise trusts without verifying it.

```toml
[rules]
all = "ignore"
strict = "error"
```

## Values of type `Any`

`Any` is assignable to every other type, so ty otherwise accepts `data` as an `int` even though it
could be any object.

```py
from collections.abc import Iterator
from typing import Any

def returns(data: Any) -> int:
    return data  # error: [unsound-return]

def yields(data: Any) -> Iterator[int]:
    yield data  # error: [unsound-yield]

def assigns(data: Any) -> None:
    number: int = data  # error: [unsound-assignment]
```

## Missing type arguments

The missing type argument of `list` is `Unknown`, which hides errors in the same way as `Any`.

```py
names: list = []  # error: [missing-type-argument]
```

## Decorators without annotations

ty doesn't know what `decorator` returns, so it can't check calls to `greet`.

```py
def decorator(function):
    return function

@decorator  # error: [dynamic-function-decorator-return]
def greet(name: str) -> str:
    return f"Hello, {name}!"
```

## Casts between disjoint types

ty otherwise trusts this `cast`, but no object is both a `str` and an `int`.

```py
from typing import cast

def parse(value: str) -> int:
    return cast(int, value)  # error: [disjoint-cast]
```

## Dynamic classes with an unknown base

ty can't determine the method resolution order of `Subclass`, because `base` could be any subclass
of `Base`.

```py
class Base: ...

def subclass(base: type[Base]) -> type:
    return type("Subclass", (base,), {})  # error: [unsupported-dynamic-base]
```

## Blanket suppression comments

A `ty: ignore` comment without a rule code hides every error on the line, including unexpected ones.

```py
# error: [blanket-ignore-comment]
number: int = "one"  # ty: ignore
```

## Opt-in rules outside the group

Opt-in rules that are prone to false positives, such as `division-by-zero`, need to be enabled
individually.

```py
1 / 0  # ok
```

## Settings for individual rules

The setting for an individual rule takes precedence over the group.

```toml
[rules]
all = "ignore"
strict = "error"
missing-type-argument = "ignore"
unsound-assignment = "ignore"
```

```py
from typing import Any

def f(data: Any) -> int:
    number: int = data  # ok
    names: list = []  # ok
    return data  # error: [unsound-return]
```
