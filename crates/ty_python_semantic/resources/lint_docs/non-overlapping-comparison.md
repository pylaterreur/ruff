## What it does

Detects `==`, `!=`, `is` and `is not` comparisons between two objects whose types have nothing in
common. It also detects `in` and `not in` tests that look for an object in a container whose
elements have an unrelated type.

## Why is this bad?

Python allows any two objects to be compared with each other, so none of these comparisons fail at
runtime. If the types of the operands are unrelated, however, the result is usually always the same.
This often indicates a mistake, such as a missing conversion or a missing function call.

## Examples

```py
from dataclasses import dataclass


@dataclass
class User:
    name: str
    age: int


def find_user(users: list[User], name: str) -> User | None:
    for user in users:
        # oops! This should have been `user.name == name`
        if user == name:  # error: [non-overlapping-comparison]
            return user
    return None


def has_admin(users: list[User]) -> bool:
    return "admin" in users  # error: [non-overlapping-comparison]


def is_adult(user: User, minimum_age: str) -> bool:
    return user.age != minimum_age  # error: [non-overlapping-comparison]
```

The rule checks comparisons wherever they appear, whether or not they are used as a condition.

## When do two types overlap?

Two types overlap if an object of one type could be equal to an object of the other type or, for
`is` and `is not`, if both operands could refer to the same object. In particular:

- Two classes overlap if one of them inherits from the other.
- An object with a custom `__eq__` method can be equal to any other object. Similarly, the rule
    ignores membership tests if the container has a custom `__contains__` method.
- Objects of some builtin types can be equal to each other. This includes `int`, `float` and
    `complex`, but also `bytes` and `bytearray`, or `set` and `frozenset`.
- Two containers overlap if the types of their elements do.
- `Any` overlaps with every other type, as does any other type that is not fully known.
- Every type overlaps with `None`. Checking for `None` is a common way to guard against unexpected
    values at runtime, even if the type of the variable doesn't include it. However, `int | None`
    and `str | None` don't overlap, although both variables could be `None`.

```py
def overlapping(
    number: int, ratio: float, tags: set[str], frozen: frozenset[str]
) -> None:
    print(number == ratio)
    print(tags == frozen)
    print(number is None)
```

Literals in the source code and operands that are annotated with a `Literal` type are compared by
value, as are the members of an enum. If ty has merely inferred the value of a variable, the rule
only considers the class of that value. This avoids reporting comparisons with a constant that is
meant to be edited:

```py
from typing import Literal

VERBOSITY = 0


def modes(mode: Literal["r", "w"]) -> None:
    print(mode == "a")  # error: [non-overlapping-comparison]
    print(VERBOSITY == 1)
    print(VERBOSITY == "1")  # error: [non-overlapping-comparison]
```

## Known issues

The rule can report comparisons that are not actually redundant.

Two unrelated classes can have a common subclass. The rule only considers inheritance that it knows
about, so it reports the following comparison even though it can return `True`:

```py
class Readable: ...


class Writable: ...


class File(Readable, Writable): ...


def is_same(source: Readable, target: Writable) -> bool:
    return source is target  # error: [non-overlapping-comparison]


file = File()
print(is_same(file, file))
```

Annotating at least one of the operands with `object` or with a common base class avoids the
diagnostic.

Two empty containers can be equal even if their elements have unrelated types:

```py
def compare(names: list[str], numbers: list[int]) -> bool:
    return names == numbers  # error: [non-overlapping-comparison]


print(compare([], []))
```

## Default level

This rule is disabled by default. It is an opinionated rule that is based on assumptions about the
intention of a comparison, and it can have false positives, as described above.

## See also

- `redundant-condition-strict` detects all conditions that are always true or always false. If this
    rule already reports a comparison, `redundant-condition-strict` doesn't report it again.
- This rule is similar to mypy's [`--strict-equality`][strict-equality] option, and to pyright's
    [`reportUnnecessaryComparison`][pyright] and `reportUnnecessaryContains` rules.

[pyright]: https://microsoft.github.io/pyright/#/configuration?id=reportUnnecessaryComparison
[strict-equality]: https://mypy.readthedocs.io/en/stable/command_line.html#cmdoption-mypy-strict-equality
