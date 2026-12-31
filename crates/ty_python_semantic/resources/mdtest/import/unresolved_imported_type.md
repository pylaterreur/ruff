# Types from unresolved imports

ty infers `Unknown` for a name bound by an import that it cannot resolve. An annotation that uses
the name then accepts any value, and a class that inherits from it accepts any attribute access. The
`unresolved-imported-type` rule reports these annotations and classes.

ty also reports the import itself, but many projects suppress that diagnostic, for example because a
dependency is optional. The tests in this file therefore allow unresolved imports.

```toml
[environment]
python-version = "3.13"

[rules]
unresolved-imported-type = "error"

[analysis]
allowed-unresolved-imports = ["missing.**"]
```

## Annotations

```py
from missing import Thing

def parameter(value: Thing): ...  # snapshot: unresolved-imported-type
```

```snapshot
error[unresolved-imported-type]: Type `Thing` is unknown because module `missing` cannot be resolved
 --> src/mdtest_snippet.py:3:22
  |
1 | from missing import Thing
  |                     ----- Unresolved import
2 |
3 | def parameter(value: Thing): ...  # snapshot: unresolved-imported-type
  |                      ^^^^^
```

The rule applies to all annotations:

```py
def return_type() -> Thing: ...  # error: [unresolved-imported-type]

variable: Thing  # error: [unresolved-imported-type]

class C:
    attribute: Thing  # error: [unresolved-imported-type]

    def __init__(self, value: object):
        self.instance_attribute: Thing = value  # error: [unresolved-imported-type]
```

We report the part of the annotation that is unknown:

```py
from collections.abc import Callable

nested: dict[str, list[Thing]]  # error: 24 [unresolved-imported-type]
optional: Thing | None  # error: 11 [unresolved-imported-type]
generic: Thing[int]  # error: 10 [unresolved-imported-type]
class_object: type[Thing[int]]  # error: 20 [unresolved-imported-type]

# error: 21 [unresolved-imported-type]
# error: 29 [unresolved-imported-type]
callback: Callable[[Thing], Thing]
```

## Quoted and deferred annotations

```py
from __future__ import annotations

def deferred(value: Thing): ...  # error: [unresolved-imported-type]
def quoted(value: "list[Thing]"): ...  # error: [unresolved-imported-type]

from missing import Thing
```

`stub.pyi`:

```pyi
class C(Thing):  # error: [unresolved-imported-type]
    attribute: Thing  # error: [unresolved-imported-type]

from missing import Thing
```

## Other type expressions

```py
from typing import NamedTuple, NewType, TypedDict, TypeVar, cast

from missing import Thing

def f(value: object):
    cast(Thing, value)  # error: [unresolved-imported-type]
    cast(Thing | None, value)  # error: [unresolved-imported-type]
    cast("list[Thing]", value)  # error: [unresolved-imported-type]

T = TypeVar("T", bound=Thing)  # error: [unresolved-imported-type]

def g[U: Thing](value: U): ...  # error: [unresolved-imported-type]

Id = NewType("Id", Thing)  # error: [unresolved-imported-type]
Pair = NamedTuple("Pair", [("first", int), ("second", Thing)])  # error: [unresolved-imported-type]
Options = TypedDict("Options", {"thing": Thing})  # error: [unresolved-imported-type]
```

## Attributes of an unresolved module

```py
import missing
import missing.sub as sub

x: missing.Thing  # error: "Type `missing.Thing` is unknown because module `missing` cannot be resolved"
y: sub.inner.Thing  # error: "Type `sub.inner.Thing` is unknown because module `missing.sub` cannot be resolved"
```

## Base classes

```py
from missing import Thing, make_base

class A(Thing): ...  # snapshot: unresolved-imported-type
```

```snapshot
error[unresolved-imported-type]: Base class `Thing` is unknown because module `missing` cannot be resolved
 --> src/mdtest_snippet.py:3:9
  |
1 | from missing import Thing, make_base
  |                     ----- Unresolved import
2 |
3 | class A(Thing): ...  # snapshot: unresolved-imported-type
  |         ^^^^^
```

If a base is a call or a subscript, we report the name that is unknown:

```py
class B(Thing[int]): ...  # error: "Base class `Thing` is unknown because module `missing` cannot be resolved"
class C(make_base()): ...  # error: "Base class `make_base` is unknown because module `missing` cannot be resolved"
class D(list[Thing]): ...  # error: "Type `Thing` is unknown because module `missing` cannot be resolved"
class E[T](Thing): ...  # error: "Base class `Thing` is unknown because module `missing` cannot be resolved"
```

`A` itself is a known class, even though one of its bases is unknown:

```py
class F(A): ...  # ok

def f(value: A): ...  # ok
```

## Type aliases

We report an alias where it is defined, and not every time it is used:

```py
from missing import Thing

Implicit = Thing  # error: [unresolved-imported-type]
Nested = list[Thing]  # error: [unresolved-imported-type]
type Lazy = Thing | None  # error: [unresolved-imported-type]

def f(x: Implicit, y: Nested, z: Lazy): ...  # ok
```

ty only checks the value of an assignment such as `Alias = Thing` as a type if the same file uses
the alias as a type. We therefore also report the uses of such an alias in other files:

`aliases.py`:

```py
from missing import Thing

Alias = Thing
OptionalThing = Thing | None
type Lazy = Thing | None  # error: [unresolved-imported-type]
```

`main.py`:

```py
from aliases import Alias, Lazy, OptionalThing

def f(x: Alias): ...  # error: "Type `Alias` is unknown because module `missing` cannot be resolved"
def g(x: OptionalThing): ...  # error: "Type `OptionalThing` is partially unknown"
def h(x: Lazy): ...  # ok
```

## Re-exports

The unresolved import can be in another module:

`compat.py`:

```py
from missing import Thing, make_base

Base = make_base()
```

`main.py`:

```py
from compat import Thing

def f(value: Thing): ...  # snapshot: unresolved-imported-type
```

```snapshot
error[unresolved-imported-type]: Type `Thing` is unknown because module `missing` cannot be resolved
 --> src/main.py:3:14
  |
3 | def f(value: Thing): ...  # snapshot: unresolved-imported-type
  |              ^^^^^
  |
 ::: src/compat.py:1:21
  |
1 | from missing import Thing, make_base
  |                     ----- Unresolved import
```

`other.py`:

```py
import compat

def f(value: compat.Thing): ...  # error: [unresolved-imported-type]

class Model(compat.Base): ...  # error: "Base class `compat.Base` is unknown because module `missing` cannot be resolved"
```

`star.py`:

```py
from compat import *

def f(value: Thing): ...  # error: [unresolved-imported-type]
```

## Several unresolved imports

If there are several unresolved imports behind a name, we report the first of them:

`compat.py`:

```py
import sys

from missing.a import Thing as First
from missing.b import Thing as Second

Union = Second | First
Choice = Second if sys.argv else First
Loaded = None

def load() -> None:
    global Loaded
    Loaded = First

    def reload() -> None:
        global Loaded
        Loaded = Second
```

`main.py`:

```py
from compat import Choice, Loaded, Union

def f(value: Union): ...  # error: "Type `Union` is unknown because module `missing.a` cannot be resolved"
def g(value: Choice): ...  # error: "Type `Choice` is unknown because module `missing.a` cannot be resolved"
def h(value: Loaded): ...  # error: "Type `Loaded` is partially unknown because module `missing.a` cannot be resolved"
```

## Import cycles

If two modules import a name from each other, there can be several unresolved imports behind it. We
report the same one no matter which of the modules is checked first.

This test checks `a.py` before `b.py`:

`a.py`:

```py
try:
    from b import Thing
except ImportError:
    from missing.a import Thing

def f(value: Thing): ...  # error: "Type `Thing` is unknown because module `missing.a` cannot be resolved"
```

`b.py`:

```py
try:
    from a import Thing
except ImportError:
    from missing.b import Thing

def f(value: Thing): ...  # error: "Type `Thing` is unknown because module `missing.a` cannot be resolved"
```

It checks `d.py` before `c.py`:

`d.py`:

```py
try:
    from c import Thing
except ImportError:
    from missing.d import Thing

def f(value: Thing): ...  # error: "Type `Thing` is unknown because module `missing.c` cannot be resolved"
```

`c.py`:

```py
try:
    from d import Thing
except ImportError:
    from missing.c import Thing

def f(value: Thing): ...  # error: "Type `Thing` is unknown because module `missing.c` cannot be resolved"
```

The same goes for conditional expressions, and for names that a function binds again:

`first.py`:

```py
import sys

import missing.first
import second

Thing = second.Thing if sys.argv else missing.first.Thing
Loaded = missing.first.Loaded

def load() -> None:
    global Loaded
    Loaded = second.Loaded

def f(value: Thing): ...  # error: "Type `Thing` is unknown because module `missing.first` cannot be resolved"
def g(value: Loaded): ...  # error: "Type `Loaded` is unknown because module `missing.first` cannot be resolved"
```

`second.py`:

```py
import sys

import missing.second
import first

Thing = first.Thing if sys.argv else missing.second.Thing
Loaded = missing.second.Loaded

def load() -> None:
    global Loaded
    Loaded = first.Loaded

def f(value: Thing): ...  # error: "Type `Thing` is unknown because module `missing.first` cannot be resolved"
def g(value: Loaded): ...  # error: "Type `Loaded` is unknown because module `missing.first` cannot be resolved"
```

## Optional dependencies

If a name has a fallback for a missing dependency, its type is the union of `Unknown` and the
fallback. It still accepts any value.

```py
try:
    from missing import Thing
except ImportError:
    class Thing: ...

def f(value: Thing): ...  # snapshot: unresolved-imported-type

f(1)  # ok
```

```snapshot
error[unresolved-imported-type]: Type `Thing` is partially unknown because module `missing` cannot be resolved
 --> src/mdtest_snippet.py:6:14
  |
2 |     from missing import Thing
  |                         ----- Unresolved import
3 | except ImportError:
4 |     class Thing: ...
5 |
6 | def f(value: Thing): ...  # snapshot: unresolved-imported-type
  |              ^^^^^
```

`compat.py`:

```py
try:
    from missing import Thing
except ImportError:
    Thing = None
```

`main.py`:

```py
import compat

def f(value: compat.Thing): ...  # error: "Type `compat.Thing` is partially unknown"
```

A check for the fallback does not make the type known:

`narrowed.py`:

```py
from compat import Thing

if Thing is not None:
    class A(Thing): ...  # error: "Base class `Thing` is unknown"
```

The type is also partially unknown if only the fallback is missing:

`decimals.py`:

```py
try:
    from decimal import Decimal as Number
except ImportError:
    from missing import Number

def f(value: Number): ...  # error: "Type `Number` is partially unknown"
```

A conditional expression can also select the fallback:

`conditional.py`:

```py
import missing

Thing = missing.Thing if missing.version > (1, 0) else None

def f(value: Thing): ...  # error: "Type `Thing` is partially unknown"
```

## Conditional imports

```py
import sys
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from missing import Thing

def f(value: "Thing"): ...  # error: [unresolved-imported-type]

if sys.version_info >= (3, 11):
    class Current: ...

else:
    from missing import Current

def g(value: Current): ...  # ok
```

A function can delay the import at runtime:

```py
def load():
    global Thing
    from missing import Thing

def h(value: "Thing"): ...  # error: [unresolved-imported-type]
```

## Missing module members

A `from` import can also fail because the module does not contain the imported name:

```py
from math import Thing  # error: [missing-module-member]

x: Thing  # error: "Type `Thing` is unknown because module `math` has no member `Thing`"
```

`package/__init__.py`:

```py
from . import native  # error: [missing-module-member]

x: native.Thing  # error: "Type `native.Thing` is unknown because module `package` has no member `native`"
```

## Types that are unknown for other reasons

```py
x: Undefined  # error: [unresolved-reference]
```

`library.py`:

```py
def __getattr__(name): ...

Base = __getattr__("Base")
```

`main.py`:

```py
from library import Base, Dynamic

reveal_type(Base)  # revealed: Unknown
reveal_type(Dynamic)  # revealed: Unknown

class A(Base): ...  # ok

def f(value: Dynamic): ...  # ok
```

## Imports replaced with `Any`

`analysis.replace-imports-with-any` explicitly asks for these types to be `Any`:

```toml
[analysis]
replace-imports-with-any = ["missing.**"]
```

```py
import missing
from missing import Thing

class A(Thing): ...  # ok

def f(value: missing.Thing): ...  # ok
```
