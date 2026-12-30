# Untyped calls

The `untyped-call` rule reports calls to functions that have no annotations. It is similar to mypy's
`--disallow-untyped-calls` option.

```toml
[environment]
python-version = "3.13"

[rules]
untyped-call = "error"
```

## Functions without annotations

ty can't check the types of the arguments in a call to an unannotated function. By default, it also
doesn't know what the function returns.

```py
def add(x, y):
    return x + y

add(1, 2)  # snapshot: untyped-call
```

```snapshot
error[untyped-call]: Call to untyped function `add`
 --> src/mdtest_snippet.py:4:1
  |
1 | def add(x, y):
  |     --------- `add` has no type annotations
2 |     return x + y
3 |
4 | add(1, 2)  # snapshot: untyped-call
  | ^^^^^^^^^
```

The kind of function and the number of parameters make no difference:

```py
def variadic(*args, **kwargs): ...
def no_parameters(): ...
def generator():
    yield 1

async def coroutine():
    await coroutine()  # error: [untyped-call] "Call to untyped function `coroutine`"

variadic()  # error: [untyped-call] "Call to untyped function `variadic`"
no_parameters()  # error: [untyped-call] "Call to untyped function `no_parameters`"
generator()  # error: [untyped-call] "Call to untyped function `generator`"
```

## Partially annotated functions

As in mypy, a single annotation is enough to avoid the diagnostic.

```py
def parameter(x, y: int): ...
def args(*args: int): ...
def kwargs(**kwargs: int): ...
def return_type(x) -> None: ...

parameter(1, 2)  # ok
args(1)  # ok
kwargs(x=1)  # ok
return_type(1)  # ok
```

## Calls inside unannotated functions

ty checks the bodies of unannotated functions, so it also reports the calls there. mypy only does
that with `--check-untyped-defs`.

```py
def outer(x):
    def inner(y): ...

    inner(x)  # error: [untyped-call]
```

## Nested calls

Each call has its own diagnostic.

```py
def f(x): ...

# error: 1 [untyped-call]
# error: 3 [untyped-call]
f(f(1))
```

## Third-party packages

The rule also applies to functions from other packages, and to stubs with missing annotations.

```toml
[environment]
python = "/.venv"

[rules]
untyped-call = "error"
```

`/.venv/<path-to-site-packages>/untyped_package.py`:

```py
def connect(host, port): ...
```

`/.venv/<path-to-site-packages>/incomplete_stub.pyi`:

```pyi
def connect(host, port): ...
def close() -> None: ...
```

`main.py`:

```py
import incomplete_stub
import untyped_package

incomplete_stub.connect("localhost", 80)  # error: [untyped-call]
incomplete_stub.close()  # ok
untyped_package.connect("localhost", 80)  # snapshot: untyped-call
```

```snapshot
error[untyped-call]: Call to untyped function `connect`
 --> src/main.py:6:1
  |
6 | untyped_package.connect("localhost", 80)  # snapshot: untyped-call
  | ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
  |
 ::: .venv/<path-to-site-packages>/untyped_package.py:1:5
  |
1 | def connect(host, port): ...
  |     ------------------- `connect` has no type annotations
```

## Methods

```py
class Base:
    def method(self, x): ...
    @classmethod
    def class_method(cls, x): ...
    @staticmethod
    def static_method(x): ...

class Child(Base):
    def method(self, x):
        super().method(x)  # error: [untyped-call] "Call to untyped method `Base.method`"

child = Child()
child.method(1)  # error: [untyped-call] "Call to untyped method `Child.method`"
child.class_method(1)  # error: [untyped-call] "Call to untyped method `Base.class_method`"
child.static_method(1)  # error: [untyped-call] "Call to untyped method `Base.static_method`"
Base.method(child, 1)  # error: [untyped-call] "Call to untyped method `Base.method`"
```

An annotation for `self` counts like any other annotation:

```py
class AnnotatedSelf:
    def method(self: "AnnotatedSelf", x): ...

AnnotatedSelf().method(1)  # ok
```

## Constructors

```py
class Unannotated:
    def __init__(self, x): ...

class Child(Unannotated): ...

class Annotated:
    def __init__(self, x: int): ...

Unannotated(1)  # error: [untyped-call] "Call to untyped method `Unannotated.__init__`"
Child(1)  # error: [untyped-call] "Call to untyped method `Unannotated.__init__`"
Annotated(1)  # ok

def f(cls: type[Unannotated]) -> None:
    cls(1)  # error: [untyped-call] "Call to untyped method `Unannotated.__init__`"
```

## Constructors without parameters

ty knows the type of `self` or `cls`, and it knows that calling a class returns an instance of that
class. Annotations wouldn't tell it anything new here, so unlike mypy, it doesn't report these
calls.

```py
class Base:
    def __init__(self): ...

class Child(Base):
    def __init__(self):
        super().__init__()  # ok

class New[T]:
    def __new__(cls):
        return super().__new__(cls)

Child()  # ok
New()  # ok
```

## Classes with several constructor methods

Python can pass the arguments of a constructor call to the metaclass's `__call__`, to `__new__`, and
to `__init__`. The last of these methods decides whether the call is typed. The earlier ones often
accept any arguments and just pass them on.

```py
class TypedInit:
    def __new__(cls, *args, **kwargs):
        return super().__new__(cls)

    def __init__(self, x: int): ...

class Meta(type):
    def __call__(cls, *args, **kwargs):
        return super().__call__(*args, **kwargs)

class TypedInitWithMetaclass(metaclass=Meta):
    def __init__(self, x: int): ...

TypedInit(1)  # ok
TypedInitWithMetaclass(1)  # ok
```

```py
from typing import Self

class UntypedInit:
    def __new__(cls, x: int) -> Self:
        return super().__new__(cls)

    def __init__(self, x): ...

class UntypedNew:
    def __new__(cls, x):
        return super().__new__(cls)

UntypedInit(1)  # error: [untyped-call] "Call to untyped method `UntypedInit.__init__`"
UntypedNew(1)  # error: [untyped-call] "Call to untyped method `UntypedNew.__new__`"
```

## Synthesized constructors

```py
from dataclasses import dataclass
from enum import Enum
from typing import NamedTuple

@dataclass
class Data:
    x: int

class Tuple(NamedTuple):
    x: int

class Number(Enum):
    ONE = 1

class Empty: ...

Data(1)  # ok
Tuple(1)  # ok
Number(1)  # ok
Empty()  # ok
```

## Callable instances

```py
class Unannotated:
    def __call__(self, x): ...

class Annotated:
    def __call__(self, x: int): ...

Unannotated()(1)  # error: [untyped-call] "Call to untyped method `Unannotated.__call__`"
Annotated()(1)  # ok
```

## Functions stored in other objects

ty can still find the definition of a function that is stored in an attribute or in a collection.

```py
from collections.abc import Callable

def f(x): ...

class C:
    def __init__(self, callback: Callable[[int], int]) -> None:
        self.inferred = f
        self.declared = callback

    def method(self) -> None:
        self.inferred(1)  # error: [untyped-call] "Call to untyped function `f`"
        self.declared(1)  # ok

handlers = {"f": f}
handlers["f"](1)  # error: [untyped-call] "Call to untyped function `f`"
```

## Overloads

The annotations of the overloads apply to a call, even if the implementation has none.

```py
from typing import overload

@overload
def f(x: int) -> int: ...
@overload
def f(x: str) -> str: ...
def f(x):
    return x

f(1)  # ok
```

## Decorated functions

A call to a decorated function is untyped if the decorator returns the function itself or a callable
with the same signature.

```py
from collections.abc import Callable

def same[F: Callable[..., object]](function: F) -> F:
    return function

def same_signature[**P, R](function: Callable[P, R]) -> Callable[P, R]:
    return function

@same
def f(x): ...
@same_signature
def g(x): ...

f(1)  # error: [untyped-call] "Call to untyped function `f`"
g(1)  # error: [untyped-call] "Call to untyped function `g`"
```

The rule doesn't apply to other objects that a decorator returns. If ty doesn't know anything about
the object, `dynamic-function-decorator-return` reports the decorator instead.

```py
from contextlib import contextmanager
from functools import cache

def unannotated(function):
    return function

@cache
def f(x): ...
@contextmanager
def g(x):
    yield x

@unannotated  # error: [dynamic-function-decorator-return]
def h(x): ...

f(1)  # ok
g(1)  # ok
h(1)  # ok
```

## `functools.partial`

```py
from functools import partial

def unannotated(x, y): ...
def annotated(x: int, y: int): ...

partial(unannotated, 1)(2)  # error: [untyped-call] "Call to untyped function `unannotated`"
partial(annotated, 1)(2)  # ok
```

## Lambdas

A lambda can't have annotations, so the rule ignores it.

```py
increment = lambda x: x + 1
increment(1)  # ok
```

## Dynamic types

```py
from typing import Any

def f(x: Any, y) -> None:
    x(1)  # ok
    x.method(1)  # ok
    y(1)  # ok
```

## Unions

We report a call to a union if any element of the union is an unannotated function.

```py
class A:
    def method(self, x): ...

class B:
    def method(self, x: int): ...

def f(x: B | A) -> None:
    x.method(1)  # error: [untyped-call] "Call to untyped method `A.method`"
```

## Intersections

An annotated function in an intersection is enough to check the call.

```py
class A:
    def method(self, x): ...

class B:
    def method(self, x: int): ...

class C:
    def method(self, x): ...

def f(x: A) -> None:
    if isinstance(x, B):
        x.method(1)  # ok
    if isinstance(x, C):
        x.method(1)  # error: [untyped-call] "Call to untyped method `A.method`"
```

Here, `x.method` and `y.method` are intersections of a dynamic type and the unannotated method
`A.method`:

```py
from typing import Any

def g(x: Any, y) -> None:
    if isinstance(x, A):
        x.method(1)  # error: [untyped-call] "Call to untyped method `A.method`"
    if isinstance(y, A):
        y.method(1)  # error: [untyped-call] "Call to untyped method `A.method`"
```

## Implicit calls

The rule only applies to call expressions. It ignores methods that Python calls implicitly.

```py
class C:
    def __add__(self, other): ...
    def __getitem__(self, key): ...
    def __iter__(self): ...
    def __enter__(self): ...
    def __exit__(self, *args): ...
    @property
    def attribute(self): ...

c = C()

c + 1  # ok
c[0]  # ok
c.attribute  # ok
for _ in c:  # ok
    pass
with c:  # ok
    pass
```

## Invalid calls

We only report the missing argument here, not that the call is untyped as well.

```py
def f(x): ...

f()  # error: [missing-argument]
```

## Inferred return types

If `return-type-inference` is `"always"`, ty can know the result of a call to an unannotated
function. We still report calls to functions with parameters, because ty can't check the types of
the arguments.

```toml
[environment]
python-version = "3.13"

[analysis]
return-type-inference = "always"

[rules]
untyped-call = "error"
```

```py
def known():
    return 1

def unknown():
    return []

def parameter(x):
    return 1

known()  # ok
unknown()  # error: [untyped-call]
parameter(1)  # error: [untyped-call]
```

A subclass can override a method and return something else. ty therefore only knows the return type
of an unannotated method if the method can't be overridden.

```py
from typing import final

class C:
    def method(self):
        return 1

@final
class FinalClass:
    def method(self):
        return 1

C().method()  # error: [untyped-call]
FinalClass().method()  # ok
```

In this example, the decorator replaces `f` with `wrapper`, which has annotations. It makes no
difference that `f` itself has none.

```py
from collections.abc import Callable

def decorator[**P, R](function: Callable[P, R]):
    def wrapper(*args: P.args, **kwargs: P.kwargs):
        return function(*args, **kwargs)

    return wrapper

@decorator
def f(x): ...

f(1)  # ok
```
