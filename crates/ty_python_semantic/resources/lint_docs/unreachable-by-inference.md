## What it does

Detects code that can never run according to the types that ty infers. For example:

- a branch for a type that earlier branches already handled
- a `case` that can't match any of the remaining values
- code after an `if` or `match` statement that handles every possible value and always exits
- code after a call that never returns

If the same condition makes several blocks unreachable, ty only reports the first of them.

## Why is this bad?

Unreachable code often indicates a mistake, such as a condition that tests the wrong value or an
annotation that doesn't include every possible type.

ty also doesn't check unreachable code. Without this rule, other mistakes in that code can go
unnoticed.

## Rule status

This rule is disabled by default. Unreachable code isn't always a mistake: a library can handle
arguments that its annotations don't allow, for example.

## Example

```py
def parse(value: int | str) -> int:
    if isinstance(value, int):
        return value
    elif isinstance(value, str):
        return int(value)
    else:
        print("Unsupported value")  # error: [unreachable-by-inference]
        return 0
```

If `value` can have another type, add it to the annotation. Otherwise, remove the branch. You can
also keep it as a safeguard that raises an exception:

```py
def parse_or_raise(value: int | str) -> int:
    if isinstance(value, int):
        return value
    elif isinstance(value, str):
        return int(value)
    else:
        raise TypeError("Unsupported value")
```

## Exemptions

This rule does not report code that appears to be unreachable on purpose:

- Blocks that end in a defensive check, such as a `raise` statement or a call to `assert_never`.
    `redundant-condition-strict` recognizes the same checks.
- Code that depends on the Python version, the platform, or `typing.TYPE_CHECKING`.
- Code that is disabled with a literal, such as `if False` or `if debug and False`.
- A `yield` statement that turns a function into a generator function, if it is the only statement
    in its block and the only `yield` in the function.

It also does not report code if the condition that makes it unreachable depends on a value that can
easily be different at runtime. A module can have a constant that turns a feature on or off, a call
can change an attribute, and a default value can contradict the annotation of its parameter:

```py
VERBOSE = False


class Reader:
    done: bool = False

    def read(self) -> None:
        self.done = True

    def close(self, timeout: int = None) -> None:  # error: [invalid-parameter-default]
        if timeout is None:
            print("No timeout")  # no diagnostic
        self.done = False
        self.read()
        if self.done and VERBOSE:
            print("Closed")  # no diagnostic
```

## Interaction with other rules

`redundant-condition` and `redundant-condition-strict` report conditions that are always true or
always false, and `non-overlapping-comparison` reports comparisons that are. If one of these rules
reports the condition that makes some code unreachable, this rule does not report the code as well.

This rule does not report code that is unreachable whatever the types are, such as code after a
`return`, `raise`, `break`, or `continue` statement.
