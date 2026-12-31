# Code that is unreachable because of inferred types

The opt-in `unreachable-by-inference` rule reports code that can never run according to the types
that ty infers. Such code often indicates a mistake, and ty doesn't report any other diagnostics in
it.

```toml
[environment]
python-version = "3.14"
python-platform = "linux"

[rules]
unreachable-by-inference = "error"
```

## Branches

If earlier branches handle all the possible types of a value, the remaining ones are unreachable:

```py
def describe(value: int | str) -> None:
    if isinstance(value, int):
        print("an integer")
    elif isinstance(value, str):
        print("a string")
    else:
        print("something else")  # snapshot: unreachable-by-inference
```

```snapshot
error[unreachable-by-inference]: Code is unreachable
 --> src/mdtest_snippet.py:7:9
  |
4 |     elif isinstance(value, str):
  |          ---------------------- Condition is always true
5 |         print("a string")
6 |     else:
7 |         print("something else")  # snapshot: unreachable-by-inference
  |         ^^^^^^^^^^^^^^^^^^^^^^^ This statement is unreachable
```

The same applies to a branch with a condition that is always false:

```py
def shout(text: str) -> str:
    if text is None:
        return ""  # error: [unreachable-by-inference] "This statement is unreachable"
    return text.upper()
```

The code after an `if` statement is unreachable if the branches that can run all exit:

```py
from enum import Enum

class Color(Enum):
    RED = 1
    GREEN = 2

def color_name(color: Color) -> str:
    if color is Color.RED:
        return "red"
    elif color is Color.GREEN:
        return "green"
    return "unknown"  # error: [unreachable-by-inference]
```

## `match` statements

A `case` is unreachable if the previous ones match every remaining value:

```py
def describe(value: int | str) -> None:
    match value:
        case int():
            print("an integer")
        case str():
            print("a string")
        case _:
            print("something else")  # snapshot: unreachable-by-inference
```

```snapshot
error[unreachable-by-inference]: Code is unreachable
 --> src/mdtest_snippet.py:8:13
  |
5 |         case str():
  |              ----- This pattern matches every remaining value
6 |             print("a string")
7 |         case _:
8 |             print("something else")  # snapshot: unreachable-by-inference
  |             ^^^^^^^^^^^^^^^^^^^^^^^ This statement is unreachable
```

A `case` is also unreachable if its pattern can't match any value of the subject's type:

```py
from typing import Literal

def run(command: Literal["start", "stop"]) -> None:
    match command:
        case "restart":
            print("restarting")  # snapshot: unreachable-by-inference
        case "start" | "stop":
            print("running")
```

```snapshot
error[unreachable-by-inference]: Code is unreachable
  --> src/mdtest_snippet.py:14:13
   |
13 |         case "restart":
   |              --------- This pattern never matches
14 |             print("restarting")  # snapshot: unreachable-by-inference
   |             ^^^^^^^^^^^^^^^^^^^ This statement is unreachable
```

A `case` with a guard doesn't have to handle every value that its pattern matches:

```py
def describe_sign(value: int | str) -> None:
    match value:
        case int() if value > 0:
            print("a positive integer")
        case int():
            print("another integer")  # ok
        case str():
            print("a string")
        case _:
            print("something else")  # error: [unreachable-by-inference]
```

If the `match` statement is exhaustive and every `case` exits, the code after it is unreachable:

```py
def is_running(command: Literal["start", "stop"]) -> bool:
    match command:
        case "start":
            return True
        case "stop":
            return False
    print("unknown command")  # error: [unreachable-by-inference]
```

## Other control flow

A type can also show that execution doesn't continue after a call:

```py
import sys

def main() -> None:
    sys.exit("Not implemented")
    print("Done")  # snapshot: unreachable-by-inference
```

```snapshot
error[unreachable-by-inference]: Code is unreachable
 --> src/mdtest_snippet.py:5:5
  |
4 |     sys.exit("Not implemented")
  |     --------------------------- This call never returns
5 |     print("Done")  # snapshot: unreachable-by-inference
  |     ^^^^^^^^^^^^^ This statement is unreachable
```

The code after an assertion that always fails is unreachable too:

```py
def print_number(number: int) -> None:
    assert number is None
    print(number)  # error: [unreachable-by-inference]
```

The type of a context manager determines if execution can continue after an exception in the `with`
statement:

```py
def read(path: str) -> str:
    with open(path) as file:
        return file.read()
    return ""  # snapshot: unreachable-by-inference
```

```snapshot
error[unreachable-by-inference]: Code is unreachable
  --> src/mdtest_snippet.py:12:5
   |
10 |     with open(path) as file:
   |          ---------- This context manager does not suppress exceptions
11 |         return file.read()
12 |     return ""  # snapshot: unreachable-by-inference
   |     ^^^^^^^^^ This statement is unreachable
```

The code after a `while` loop is unreachable if the condition is always true and no `break` exits
the loop:

```py
def process(items: list[int]) -> None:
    while items is not None:
        print(items.pop())
    print("Done")  # snapshot: unreachable-by-inference
```

```snapshot
error[unreachable-by-inference]: Code is unreachable
  --> src/mdtest_snippet.py:16:5
   |
14 |     while items is not None:
   |           ----------------- Condition is always true
15 |         print(items.pop())
16 |     print("Done")  # snapshot: unreachable-by-inference
   |     ^^^^^^^^^^^^^ This statement is unreachable
```

The same applies if the first iteration always exits the function:

```py
def first_item(items: list[int]) -> int:
    while items is not None:
        return items[0]
    return 0  # error: [unreachable-by-inference]
```

ty knows if a `range` is empty:

```py
def first() -> int:
    for number in range(3):
        return number
    return 0  # snapshot: unreachable-by-inference
```

```snapshot
error[unreachable-by-inference]: Code is unreachable
  --> src/mdtest_snippet.py:24:5
   |
22 |     for number in range(3):
   |                   -------- This iterable is never empty
23 |         return number
24 |     return 0  # snapshot: unreachable-by-inference
   |     ^^^^^^^^ This statement is unreachable
```

## Context managers

ty assumes that a context manager doesn't suppress exceptions if its `__exit__` method returns
`bool | None`, as it does for functions that use the `contextmanager` decorator. This method can
still return `True`, so we don't report the code after the `with` statement:

```py
from collections.abc import Generator
from contextlib import contextmanager
from typing import Literal

class Suppress:
    def __enter__(self) -> None: ...
    def __exit__(self, *args: object) -> bool | None:
        return True

@contextmanager
def ignore_errors() -> Generator[None]:
    try:
        yield
    except ValueError:
        pass

class Log:
    def __enter__(self) -> None: ...
    def __exit__(self, *args: object) -> Literal[False]:
        return False

def parse(text: str) -> int:
    with Suppress():
        return int(text)
    return 0  # ok

def parse_or_zero(text: str) -> int:
    with ignore_errors():
        return int(text)
    return 0  # ok

def parse_with_log(text: str) -> int:
    with Log():
        return int(text)
    return 0  # error: [unreachable-by-inference]

def parse_with(manager: Log | Suppress, text: str) -> int:
    with manager:
        return int(text)
    return 0  # ok

class AsyncSuppress:
    async def __aenter__(self) -> None: ...
    async def __aexit__(self, *args: object) -> bool | None:
        return True

class AsyncLog:
    async def __aenter__(self) -> None: ...
    async def __aexit__(self, *args: object) -> None: ...

async def parse_async(text: str) -> int:
    async with AsyncSuppress():
        return int(text)
    return 0  # ok

async def parse_async_with_log(text: str) -> int:
    async with AsyncLog():
        return int(text)
    return 0  # error: [unreachable-by-inference]
```

## One diagnostic for each cause

A single condition can make several blocks unreachable. We only report the first one:

```py
def describe(value: int | str) -> str:
    if isinstance(value, int):
        return "an integer"
    elif isinstance(value, str):
        return "a string"
    elif isinstance(value, bytes):
        print("bytes")  # error: [unreachable-by-inference]
    else:
        print("something else")  # ok
    return "unknown"  # ok
```

We also don't report anything inside an unreachable block, including in nested functions:

```py
def describe_text(text: str, verbose: bool) -> None:
    if text is None:
        if verbose:  # error: [unreachable-by-inference]
            print("no text")

        def log(number: int) -> None:
            if number is None:
                print("no number")  # ok
```

Blocks that are unreachable for different reasons each have their own diagnostic:

```py
def describe_both(number: int, text: str) -> None:
    if number is None:
        print("no number")  # error: [unreachable-by-inference]
    if text is None:
        print("no text")  # error: [unreachable-by-inference]
```

## Trivial statements

We don't report docstrings, `pass` statements, and other statements that do nothing. If an
unreachable block starts with one, the diagnostic is on the next statement:

```py
def describe(value: int | str) -> None:
    if isinstance(value, int):
        print("an integer")
    elif isinstance(value, str):
        print("a string")
    else:
        pass  # ok

    if value is None:
        """There is no value."""
        ...
        print("nothing")  # error: [unreachable-by-inference]
```

## Classes and modules

The rule applies to code in any scope:

```py
import sys

if sys.maxsize is None:
    LIMIT = 100  # error: [unreachable-by-inference]

class Settings:
    if sys.maxsize is None:
        limit = 100  # error: [unreachable-by-inference]
```

## Deliberate safeguards

A function can check its arguments at runtime even if their annotations say that the check is not
necessary. We don't report a block if it ends in a statement that raises an exception, or returns
`NotImplemented`:

```py
import sys
from typing import assert_never

def parse(value: int | str) -> int:
    if isinstance(value, int):
        return value
    elif isinstance(value, str):
        return int(value)
    else:
        message = f"Unsupported value: {value}"
        raise TypeError(message)

def parse_or_assert(value: int | str) -> int:
    if isinstance(value, int):
        return value
    elif isinstance(value, str):
        return int(value)
    else:
        assert_never(value)

def check(value: int) -> None:
    if value is None:
        print("no value")
        assert False
    if value is None:
        print("no value")
        sys.exit(1)

class Distance:
    def __init__(self, meters: int) -> None:
        self.meters = meters

    def __add__(self, other: "Distance") -> "Distance":
        if not isinstance(other, Distance):
            return NotImplemented
        return Distance(self.meters + other.meters)
```

The same applies to code after an exhaustive `if` or `match` statement:

```py
def parse_or_raise(value: int | str) -> int:
    match value:
        case int():
            return value
        case str():
            return int(value)
    raise TypeError("Unsupported value")
```

Other blocks that end in a call or a `return` statement are not safeguards. All names have the type
`Never` in unreachable code, so we look at their definitions to find out if a call can return:

```py
from typing import Callable, NoReturn

class Handler:
    def warn(self, message: str) -> None: ...
    def fail(self, message: str) -> NoReturn:
        raise ValueError(message)

    def handle(self, value: int, callback: Callable[[], object]) -> object:
        if value is None:
            self.warn("no value")  # error: [unreachable-by-inference]
        if value is None:
            callback()  # error: [unreachable-by-inference]
        if value is None:
            result = callback()  # error: [unreachable-by-inference]
            return result
        if value is None:
            self.warn("no value")
            self.fail("no value")  # ok
        return callback()

async def fail() -> NoReturn:
    raise ValueError("no value")

async def handle(value: int) -> None:
    if value is None:
        print("no value")
        await fail()  # ok
```

An unreachable `yield` can turn a function into a generator function. We don't report it unless the
function has another `yield`:

```py
from typing import Iterator

def no_items() -> Iterator[int]:
    sys.exit("There are no items")
    yield 1

def one_item() -> Iterator[int]:
    yield 1
    sys.exit("There are no more items")
    yield 2  # error: [unreachable-by-inference]
```

## Environment checks

Code that is unreachable in the configured environment can be reachable in another one:

```py
import sys
from typing import TYPE_CHECKING

WINDOWS = sys.platform == "win32"

if sys.version_info < (3, 12):
    print("an older version")
if sys.platform == "darwin":
    print("macOS")
if WINDOWS:
    print("Windows")
if not TYPE_CHECKING:
    print("not type checking")

def path_separator() -> str:
    if sys.platform != "win32":
        return "/"
    return "\\"

def describe(value: int | str) -> None:
    match value:
        case int() if sys.version_info >= (3, 14):
            print("a recent version")
        case str():
            print("a string")
        case int():
            print("an older version")
```

A variable that is defined in an `if TYPE_CHECKING` block can have another value at runtime:

```py
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    import ssl
else:
    try:
        import ssl
    except ImportError:
        ssl = None

if ssl is None:
    print("no TLS support")

def connect() -> None:
    if ssl is None:
        print("no TLS support")

class Client:
    if TYPE_CHECKING:
        import json

        timeout: int
    else:
        json = None
        timeout = None

    def connect(self) -> None:
        if self.json is None:
            print("no JSON support")
        if self.timeout is None:
            print("no timeout")
```

A parameter with the same name is a different variable:

```py
def port(ssl: bool) -> int:
    if ssl is None:
        print("unspecified")  # error: [unreachable-by-inference]
    return 443 if ssl else 80
```

## Literal conditions

We assume that code is disabled on purpose if a condition is a literal or contains one that
determines its outcome:

```py
def debug(verbose: bool) -> None:
    if False:
        print("disabled")
    if verbose and False:
        print("disabled")
    while True:
        print("forever")
    print("after the loop")
```

## Constants

A module can define a constant to turn a feature on or off, so we don't report code that is
unreachable because of the value of a constant:

```py
from typing import Final

VERBOSE = False
RETRIES: Final = 0
PLUGINS = ()
LOGGER = None
SIZE = (80, None)

if VERBOSE:
    print("verbose")

def main() -> None:
    if VERBOSE or RETRIES > 1:
        print("verbose")
    for retry in range(RETRIES):
        print("retrying")
    if len(PLUGINS) > 0:
        print("loading plugins")
    if LOGGER is not None:
        print("logging")
    if SIZE[1] is not None:
        print("limited height")
```

A constant can also determine which cases of a `match` statement are reachable:

```py
QUIET: Final = True

def describe(value: int | str) -> None:
    match value:
        case int() if QUIET:
            pass
        case str():
            print("a string")
        case int():
            print("an integer")
```

## Constants in other modules

`settings.py`:

```py
from typing import Final

VERBOSE: Final = False
```

`main.py`:

```py
import settings
from settings import VERBOSE

def main() -> None:
    if settings.VERBOSE:
        print("verbose")
    if VERBOSE:
        print("verbose")
```

## Local variables

We also don't report code that is unreachable because of the value assigned to a local variable. We
do report code that is unreachable because previous conditions exclude all other values:

```py
def search(names: list[str]) -> None:
    verbose = False
    if verbose:
        print("searching")  # ok

    level = 1 if names else 2
    if level > 2:
        print("searching")  # ok

    found = False
    for name in names:
        if name == "ty":
            found = True
    if found:
        return
    if found:
        print("found")  # error: [unreachable-by-inference]

def wait() -> None:
    finished = True
    while not finished:
        print("waiting")  # ok
        finished = input() == "finished"
```

An assignment expression has the value of its right-hand side. No other value is possible here:

```py
def log(message: str) -> None: ...
def start() -> None:
    if (result := log("starting")) is not None:
        print(result)  # error: [unreachable-by-inference]
```

A call can change a variable that is also bound in another scope:

```py
connected = False

def connect() -> None:
    global connected
    connected = True

def reconnect() -> None:
    if connected:
        return
    connect()
    if connected:
        print("connected")  # ok

def run() -> None:
    started = False

    def start() -> None:
        nonlocal started
        started = True

    assert not started
    start()
    if started:
        print("started")  # ok
```

## Attributes and subscripts

ty assumes that a call doesn't change the attributes of an object. We don't report code if this
assumption makes it unreachable:

```py
from enum import Enum

class State(Enum):
    CLOSED = 1
    OPEN = 2

class Connection:
    state: State = State.CLOSED
    error: str | None = None
    retry: bool = False
    history: list[str]

    def open(self) -> None:
        self.state = State.OPEN

    def reopen(self) -> None:
        self.state = State.CLOSED
        self.error = None
        self.retry = False
        self.open()
        if self.state is State.OPEN:
            print("open")  # ok
        if self.error is not None:
            print("failed")  # ok
        if self.retry:
            print("retry")  # ok
        match self.state:
            case State.CLOSED:
                print("closed")
            case State.OPEN:
                print("open")  # ok

    def undo(self) -> None:
        if self.history[0] == "open":
            self.open()
            if self.history[0] == "close":
                print("closed")  # ok
```

The same goes if a previous statement excludes some of the values:

```py
class Download:
    name: str
    error: str | None = None
    parts: dict[str, str | None]
    headers: dict[str, str] | None = None
    size: int | str

    def retry(self) -> None:
        self.error = None
        self.parts["body"] = None

    def run(self) -> None:
        if self.error is None:
            return
        self.retry()
        if self.error is None:
            print("recovered")  # ok

    def run_or_replace(self, other: Download, replace: bool) -> None:
        if self.error is None:
            return
        self.retry()
        if replace:
            self.error = other.error
        elif self.error is None:
            print("recovered")  # ok

    def run_parts(self) -> None:
        if self.parts["body"] is None:
            return
        self.retry()
        if self.parts["body"] is None:
            print("recovered")  # ok

    def describe(self) -> None:
        if self.name is None:
            print("no name")  # error: [unreachable-by-inference]
        if self.error is None or self.headers is None:
            return
        if self.error.strip is None:
            print("no method")  # error: [unreachable-by-inference]
        if self.headers["type"] is None:
            print("no type")  # error: [unreachable-by-inference]

    def check_size(self, is_text: bool) -> None:
        if is_text:
            if not isinstance(self.size, str):
                return
        elif not isinstance(self.size, int):
            return
        if self.size is None:
            print("no size")  # error: [unreachable-by-inference]
```

This doesn't apply if the attribute's possible values are all handled:

```py
def describe(connection: Connection) -> None:
    if connection.state is State.CLOSED:
        print("closed")
    elif connection.state is State.OPEN:
        print("open")
    else:
        print("unknown")  # error: [unreachable-by-inference]
```

The members of an enum and their values never change:

```py
from typing import Literal

def describe_code(code: Literal[1, 2]) -> None:
    if code == State.CLOSED.value:
        print("closed")
    elif code == State.OPEN.value:
        print("open")
    else:
        print("unknown")  # error: [unreachable-by-inference]
```

## Default values

If a function returns its default value argument, the type of that argument determines the type of
the call. We don't assume that the function always returns the default value:

```py
def get_option[T](name: str, default: T) -> T:
    return default

def main() -> None:
    if get_option("verbose", False):
        print("verbose")
    if get_option("output", None) is not None:
        print("writing output")
```

## Incorrect annotations

If a value contradicts the annotation of a variable or an attribute, we don't trust the annotation.

### Default values

In older code, `None` is often the default value of a parameter whose annotation doesn't include it:

```py
def connect(host: str, retries: int = None) -> None:  # error: [invalid-parameter-default]
    if retries is None:
        print("no retries")  # ok
    if host is None:
        print("no host")  # error: [unreachable-by-inference]

    def reconnect() -> None:
        if retries is None:
            print("no retries")  # ok
```

### Assignments

```py
timeout: int = None  # error: [invalid-assignment]
if timeout is None:
    print("no timeout")  # ok

class Node:
    name: str = None  # error: [invalid-assignment]
    owner: str
    parent: Node | None = None

    def __init__(self, text: str) -> None:
        self.text = text
        self.owner = text
        self.root: Node = self

    def close(self) -> None:
        self.owner = ""
        self.owner = None  # error: [invalid-assignment]
        self.root = None  # error: [invalid-assignment]

    def describe(self) -> None:
        if self.name is None:
            print("no name")  # ok
        if self.owner is None:
            print("no owner")  # ok
        if self.root is None:
            print("no root")  # ok
        if self.text is None:
            print("no text")  # error: [unreachable-by-inference]

def find_root(node: Node) -> None:
    while node is not None:
        node = node.parent  # error: [invalid-assignment]
    print("done")  # ok

def parse(line: str) -> None:
    key, value = line.split("=")
    if value is None:
        print("no value")  # error: [unreachable-by-inference]
```

The assignment can be in another module:

`defaults.py`:

```py
port: int = None  # error: [invalid-assignment]
host: str = "localhost"
```

`uses_defaults.py`:

```py
import defaults

if defaults.port is None:
    print("no port")  # ok
if defaults.host is None:
    print("no host")  # error: [unreachable-by-inference]
```

### Stub files

A stub file uses `...` instead of the actual value, so there is no contradiction:

`settings.pyi`:

```pyi
name: str = ...
```

`main.py`:

```py
import settings

if settings.name is None:
    print("no name")  # error: [unreachable-by-inference]
```

## Overridden methods

A class can check if a subclass overrides a method. ty doesn't know the methods of all subclasses:

```py
class Plugin:
    def run(self) -> None: ...
    @classmethod
    def is_runnable(cls) -> bool:
        if cls.run is not Plugin.run:
            return True
        return False

    def execute(self) -> None:
        if type(self).run is not Plugin.run:
            self.run()
```

Other comparisons with a method have the same outcome for every subclass:

```py
def has_run(plugin: Plugin) -> bool:
    if plugin.run is None:
        return False  # error: [unreachable-by-inference]
    return True
```

Comparisons of classes don't depend on subclasses either:

```py
from typing import final

@final
class Reader: ...

@final
class Writer: ...

def describe(file: Reader) -> None:
    if type(file) is Writer:
        print("a writer")  # error: [unreachable-by-inference]
```

## Compound conditions

We check which operands determine the outcome of a condition. Here, `text is None` is always false,
so it doesn't matter that the other operand depends on a constant:

```py
from typing import Final

VERBOSE: Final = False

def describe(text: str) -> None:
    if text is None and not VERBOSE:
        print("no text")  # error: [unreachable-by-inference]
    if not (text is not None or VERBOSE):
        print("no text")  # error: [unreachable-by-inference]
    if text is not None and VERBOSE:
        print("verbose")  # ok
```

ty considers the second operand of this condition unreachable, so the type of `name` is `Never`
there:

```py
def describe_name(name: str | None) -> None:
    if VERBOSE and name is None:
        print("no name")  # ok
```

The elements of a comprehension don't matter either:

```py
def describe_all(texts: list[str]) -> None:
    if [text for text in texts if VERBOSE] is None:
        print("no texts")  # error: [unreachable-by-inference]
```

## `redundant-condition` is enabled

If `redundant-condition` reports the condition that makes a block unreachable, we don't report the
block as well:

```py
def is_ready() -> bool:
    return True

def main() -> None:
    if is_ready:  # error: [redundant-condition]
        print("ready")
    else:
        print("not ready")  # ok
```

An ignore comment for `redundant-condition` doesn't change this:

```py
def ignored() -> None:
    if is_ready:  # ty: ignore[redundant-condition]
        print("ready")
    else:
        print("not ready")  # ok
```

The diagnostic can also be about a part of the condition that determines its outcome:

```py
def either(flag: bool) -> None:
    if flag or is_ready:  # error: [redundant-condition]
        print("ready")
    else:
        print("not ready")  # ok
```

We report the block if the diagnostic is about another part of the condition:

```py
def both(text: str) -> None:
    if is_ready and text is None:  # error: [redundant-condition]
        print("no text")  # error: [unreachable-by-inference]
```

## `redundant-condition` is disabled

If no enabled rule reports the condition, we report the block:

```toml
[rules]
redundant-condition = "ignore"
unreachable-by-inference = "error"
```

```py
def is_ready() -> bool:
    return True

def main() -> None:
    if is_ready:
        print("ready")
    else:
        print("not ready")  # error: [unreachable-by-inference]
```

## `redundant-condition-strict` is enabled

The opt-in `redundant-condition-strict` rule reports most of the conditions that make a block
unreachable. If both rules are enabled, `unreachable-by-inference` only reports the remaining
unreachable blocks:

```toml
[rules]
redundant-condition-strict = "error"
unreachable-by-inference = "error"
```

```py
def describe(value: int | str) -> None:
    if value is None:  # error: [redundant-condition-strict]
        print("nothing")  # ok

    match value:
        case int():
            print("an integer")
        case str():
            print("a string")
        case _:
            print("something else")  # error: [unreachable-by-inference]
```

## `non-overlapping-comparison` is enabled

The opt-in `non-overlapping-comparison` rule can also report the reason why a block is unreachable.
We don't report the block as well:

```toml
[rules]
non-overlapping-comparison = "error"
unreachable-by-inference = "error"
```

```py
def run(command: str, verbose: bool) -> None:
    if command == 1:  # error: [non-overlapping-comparison]
        print("first command")  # ok
    if verbose and not command != 1:  # error: [non-overlapping-comparison]
        print("first command")  # ok
    if command is None:
        print("no command")  # error: [unreachable-by-inference]
```

## Terminal statements

Code after a `return`, `raise`, `break`, or `continue` statement is unreachable whatever the types
are, so this rule doesn't report it:

```py
def describe(value: int) -> str:
    return str(value)
    print("described")

def describe_sign(value: int) -> str:
    if value > 0:
        return "positive"
    else:
        return "not positive"
    print("described")
```

## Ignore comments

The ignore comment belongs on the unreachable statement:

```py
def shout(text: str) -> str:
    if text is None:
        return ""  # ty: ignore[unreachable-by-inference]
    return text.upper()
```

It also applies to other blocks that are unreachable for the same reason:

```py
def describe(value: int | str) -> None:
    if isinstance(value, int):
        print("an integer")
    elif isinstance(value, str):
        print("a string")
    elif isinstance(value, bytes):
        print("bytes")  # ty: ignore[unreachable-by-inference]
    else:
        print("something else")  # ok
```

## Stub files

We don't report unreachable code in stub files:

`module.pyi`:

```pyi
import sys

if sys.maxsize is None:
    limit: int
```

## Notebook cells

A user can run the next notebook cell even if the previous one always raises an exception. We only
report unreachable code if the code that makes it unreachable is in the same cell:

```ipynb
{
  "cells": [
    {
      "cell_type": "code",
      "execution_count": null,
      "metadata": {},
      "outputs": [],
      "source": [
        "import sys\n",
        "\n",
        "sys.exit()"
      ]
    },
    {
      "cell_type": "code",
      "execution_count": null,
      "metadata": {},
      "outputs": [],
      "source": [
        "print(\"next cell\")"
      ]
    }
  ],
  "metadata": {},
  "nbformat": 4,
  "nbformat_minor": 4
}
```
