# Multi-target assignment

## Basic

```py
x = y = 1
reveal_type(x)  # revealed: Literal[1]
reveal_type(y)  # revealed: Literal[1]
```

## Assignment expressions in shared values

A value assigned to multiple targets can contain an assignment expression whose value is a lambda.
The shared assignment expression should bind its name once and give every target the same callable
type.

```py
first = second = (named := lambda: 0)

reveal_type(first)  # revealed: () -> Literal[0]
reveal_type(second)  # revealed: () -> Literal[0]
reveal_type(named)  # revealed: () -> Literal[0]
```

## Assignment expressions with unpacking targets

An unpacking target and a simple target share both the value and any assignment expressions inside
it.

```py
(first, second) = pair = ((named := 0), lambda: 1)

reveal_type(first)  # revealed: Literal[0]
reveal_type(second)  # revealed: () -> Literal[1]
reveal_type(pair)  # revealed: tuple[Literal[0], () -> Literal[1]]
reveal_type(named)  # revealed: Literal[0]
```

## Assignment expressions with subscript targets

Subscript targets infer the shared value separately from name targets, but its nested binding still
belongs to the same assignment.

```py
callbacks = [lambda: 0]
first = callbacks[0] = (named := lambda: 0)

reveal_type(first)  # revealed: () -> Literal[0]
reveal_type(named)  # revealed: () -> Literal[0]
```

## Contextual inference in shared lambdas

Each assignment target provides its own context to a shared lambda, even when the targets have
different parameter types.

```py
from collections.abc import Callable

first: Callable[[int], int]
second: Callable[[str], int]
first = second = lambda value: 0

reveal_type(first)  # revealed: (value: int) -> Literal[0]
reveal_type(second)  # revealed: (value: str) -> Literal[0]
```

## Contextual inference in assignment expressions

A declared type on the assignment-expression target still supplies context to its lambda.

```py
from collections.abc import Callable

named: Callable[[int], int]
first = second = (named := lambda value: value.bit_length())

reveal_type(first)  # revealed: (value: int) -> int
reveal_type(second)  # revealed: (value: int) -> int
reveal_type(named)  # revealed: (value: int) -> int
```

## Assignment expressions in lambda defaults

A lambda default executes in the enclosing assignment, so an assignment expression in that default
creates a binding owned by the shared assignment statement.

```py
first = second = lambda value=(named := 1): value

reveal_type(named)  # revealed: Literal[1]
```

## Diagnostics in shared values

Every target infers the shared value again with its own type context, but a mistake in that value is
still a single mistake.

```py
class C:
    x: int
    y: int

def f(x: int) -> int:
    return x

def g(c: C, items: list[int]):
    # TODO: should be a single error
    # error: [invalid-argument-type]
    # error: [invalid-argument-type]
    # error: [invalid-argument-type]
    first = second = third = f("names")
    # TODO: should be a single error
    # error: [invalid-argument-type]
    # error: [invalid-argument-type]
    c.x = items[0] = f("attribute and subscript")
    # TODO: should be a single error
    # error: [invalid-argument-type]
    # error: [invalid-argument-type]
    (head, *rest) = c.y = f("unpacking")  # error: [not-iterable]
```

Diagnostics that depend on the target are reported for each target, even if only the declaration
they refer to is different.

```py
integers: list[int]
strings: list[str]
# error: [invalid-assignment] "Object of type `list[bytes]` is not assignable to `list[int]`"
# error: [invalid-assignment] "Object of type `list[bytes]` is not assignable to `list[str]`"
integers = strings = [b""]

a: int
b: int
# error: [invalid-assignment]
# error: [invalid-assignment]
a = b = "not an integer"
```
