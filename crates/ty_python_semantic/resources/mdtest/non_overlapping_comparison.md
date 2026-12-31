# Comparisons between non-overlapping types

Python allows any two objects to be compared using `==`, `!=`, `is` and `is not`. If the types of
the two operands have nothing in common, however, the outcome of the comparison is usually fixed,
which often indicates a mistake. The same goes for an `in` or `not in` test that looks for an object
that the container cannot hold. The opt-in `non-overlapping-comparison` rule reports these
comparisons wherever they appear, not only in conditions.

```toml
[environment]
python-version = "3.13"

[rules]
non-overlapping-comparison = "error"
# Tested together with this rule in "Conditions" below. Off by default, like this rule.
redundant-condition-strict = "ignore"
```

## Equality

```py
def check(number: int, name: str, data: bytes) -> None:
    print(number == name)  # snapshot: non-overlapping-comparison
    # error: [non-overlapping-comparison] "Comparison between non-overlapping types `str` and `bytes`"
    print(name != data)
    print(number == 3)
    print(name != "foo")
```

```snapshot
error[non-overlapping-comparison]: Comparison between non-overlapping types
 --> src/mdtest_snippet.py:2:11
  |
2 |     print(number == name)  # snapshot: non-overlapping-comparison
  |           ------^^^^----
  |           |         |
  |           |         Has type `str`
  |           Has type `int`
```

The rule considers two classes to overlap only if one of them inherits from the other:

```py
class Parent: ...
class Child(Parent): ...
class Unrelated: ...

def classes(parent: Parent, child: Child, unrelated: Unrelated, anything: object) -> None:
    print(parent == unrelated)  # snapshot: non-overlapping-comparison
    print(unrelated != child)  # error: [non-overlapping-comparison]
    print(parent == 1)  # error: [non-overlapping-comparison]
    print(parent == child)
    print(child == parent)
    print(parent == anything)
```

```snapshot
error[non-overlapping-comparison]: Comparison between non-overlapping types
  --> src/mdtest_snippet.py:12:11
   |
12 |     print(parent == unrelated)  # snapshot: non-overlapping-comparison
   |           ------^^^^---------
   |           |         |
   |           |         Has type `Unrelated`
   |           Has type `Parent`
info: `Parent` and `Unrelated` are unrelated classes, and neither has a custom `__eq__` method
```

A class could inherit from both `Parent` and `Unrelated`, and an instance of that class would belong
to both types. Neither ty nor other type checkers report comparisons with an object that is known to
be such an instance. The rule deliberately ignores the possibility that such a class exists
otherwise, because it would never be able to report any comparison between two non-final classes:

```py
class Both(Parent, Unrelated): ...

def multiple_inheritance(parent: Parent, unrelated: Unrelated, both: Both) -> None:
    print(both == parent)
    print(both == unrelated)
    print(parent == unrelated)  # error: [non-overlapping-comparison]

    if isinstance(parent, Unrelated):
        print(parent == unrelated)
        print(parent == 1)  # error: [non-overlapping-comparison]
```

## Where comparisons are checked

The rule checks every comparison, whether or not its result is tested for truthiness:

```py
def contexts(number: int, name: str, names: list[str]) -> bool:
    if number == name:  # error: [non-overlapping-comparison]
        pass
    while number != name:  # error: [non-overlapping-comparison]
        break
    assert number != name  # error: [non-overlapping-comparison]
    result = number == name  # error: [non-overlapping-comparison]
    flag = 1 if number == name else 2  # error: [non-overlapping-comparison]
    [n for n in names if n == number]  # error: [non-overlapping-comparison]
    lambda: number == name  # error: [non-overlapping-comparison]
    return number == name  # error: [non-overlapping-comparison]
```

Each comparison in a chain is checked on its own:

```py
def chained(number: int, name: str) -> None:
    print(number == number == name)  # error: [non-overlapping-comparison] "`int` and `str`"
    # error: [non-overlapping-comparison] "`int` and `str`"
    # error: [non-overlapping-comparison] "`str` and `int`"
    print(number == name == number)
    print(0 < number == number)
```

Ordering comparisons are not checked, since `unsupported-operator` already covers them:

```py
def ordering(number: int, name: str) -> None:
    number < name  # error: [unsupported-operator]
```

Neither are comparisons in unreachable code:

```py
import sys

def unreachable(number: int, name: str) -> None:
    if sys.version_info < (3, 0):
        print(number == name)
```

## Custom `__eq__` methods

An object with a custom `__eq__` method can be equal to anything, so the rule does not report an
equality comparison if either operand has one:

```py
class Plain: ...

class CustomEq:
    def __eq__(self, other: object) -> bool:
        return True

class InheritsCustomEq(CustomEq): ...

def equality(plain: Plain, custom: CustomEq, inherits: InheritsCustomEq) -> None:
    print(plain == custom)
    print(custom == plain)
    print(custom == 1)
    print("foo" != inherits)
    print(inherits == plain)
```

The method does not need to be a function definition:

```py
from collections.abc import Callable
from typing import Any

def compare(self: object, other: object) -> bool:
    return True

def untyped_decorator(function):
    return function

class AliasedEq:
    __eq__ = compare

class DecoratedEq:
    @untyped_decorator  # error: [dynamic-function-decorator-return]
    def __eq__(self, other: object) -> bool:
        return True

class DeclaredEq:
    __eq__: Callable[[object], bool]

def indirect(plain: Plain, aliased: AliasedEq, decorated: DecoratedEq, declared: DeclaredEq) -> None:
    print(aliased == plain)
    print(plain == decorated)
    print(declared == plain)
```

`!=` calls `__ne__`, which falls back to the inverse of `__eq__`. `==` never calls `__ne__`:

```py
class CustomNe:
    def __ne__(self, other: object) -> bool:
        return False

def inequality(plain: Plain, custom_eq: CustomEq, custom_ne: CustomNe) -> None:
    print(plain != custom_eq)
    print(plain != custom_ne)
    print(plain == custom_ne)  # error: [non-overlapping-comparison]
```

The `__eq__` method that `@dataclass` generates only considers two objects to be equal if they are
instances of the same class, so it does not count as a custom method:

```py
from dataclasses import dataclass

@dataclass
class Point:
    x: int

@dataclass
class Size:
    x: int

@dataclass
class Lenient:
    x: int

    def __eq__(self, other: object) -> bool:
        return True

def dataclasses(point: Point, size: Size, lenient: Lenient) -> None:
    print(point == size)  # error: [non-overlapping-comparison]
    print(point == 1)  # error: [non-overlapping-comparison]
    print(point == lenient)
```

Many classes in the standard library have an `__eq__` method that accepts other types:

```py
from datetime import date
from decimal import Decimal
from fractions import Fraction
from unittest.mock import ANY, Mock

def stdlib(decimal: Decimal, fraction: Fraction, day: date, numbers: list[int], mock: Mock) -> None:
    print(decimal == 1)
    print(1.5 == fraction)
    print(day == "2020-01-01")
    print(numbers == ANY)
    print(numbers == mock)
```

This includes `UserList` and `UserString`, which can be equal to a list or a string although they
don't inherit from `list` or `str`:

```py
from collections import UserList, UserString

def wrappers(user_list: UserList[int], numbers: list[int], user_string: UserString, name: str) -> None:
    print(user_list == numbers)
    print(user_string == name)
    print(name in user_string)
```

## Identity

Two variables can only refer to the same object if their types overlap. A custom `__eq__` method has
no influence on that:

```py
class A: ...
class B: ...

class CustomEq:
    def __eq__(self, other: object) -> bool:
        return True

def identity(a: A, b: B, custom: CustomEq, number: int, flag: bool, name: str) -> None:
    # error: [non-overlapping-comparison] "Comparison between non-overlapping types `A` and `B`"
    print(a is b)
    print(a is not b)  # error: [non-overlapping-comparison]
    print(custom is a)  # error: [non-overlapping-comparison]
    print(number is name)  # error: [non-overlapping-comparison]
    print(number is flag)
    print(a is A())
```

## Membership

A membership test compares the element with every object in the container:

```py
def membership(number: int, name: str, names: list[str]) -> None:
    print(number in names)  # snapshot: non-overlapping-comparison
    print(1 not in names)  # error: [non-overlapping-comparison]
    print(name in names)
    print("foo" in names)
```

```snapshot
error[non-overlapping-comparison]: Membership test between non-overlapping types
 --> src/mdtest_snippet.py:2:11
  |
2 |     print(number in names)  # snapshot: non-overlapping-comparison
  |           ------^^^^-----
  |           |         |
  |           |         Has type `list[str]`, with elements of type `str`
  |           Has type `int`
```

```py
from collections import deque
from collections.abc import Collection, ItemsView, Iterable, Mapping, Sequence
from typing import TypedDict

class Movie(TypedDict):
    title: str

def containers(
    number: int,
    name: str,
    ratio: float,
    set_: set[str],
    frozenset_: frozenset[str],
    dict_: dict[str, int],
    mapping: Mapping[str, int],
    items: ItemsView[str, int],
    tuple_: tuple[str, ...],
    pair: tuple[str, bytes],
    queue: deque[str],
    sequence: Sequence[str],
    collection: Collection[str],
    iterable: Iterable[str],
    movie: Movie,
) -> None:
    print(number in set_)  # error: [non-overlapping-comparison]
    print(number in frozenset_)  # error: [non-overlapping-comparison]
    print(number in tuple_)  # error: [non-overlapping-comparison]
    print(number in pair)  # error: [non-overlapping-comparison]
    print(number in queue)  # error: [non-overlapping-comparison]
    print(number in sequence)  # error: [non-overlapping-comparison]
    print(number in collection)  # error: [non-overlapping-comparison]
    print(number in iterable)  # error: [non-overlapping-comparison]
    print(name in range(3))  # error: [non-overlapping-comparison]
    print(ratio in range(3))

    # A mapping contains its keys.
    # error: [non-overlapping-comparison] "Membership test for `int` in `dict[str, int]`, whose elements have the non-overlapping type `str`"
    print(number in dict_)
    print(number in mapping)  # error: [non-overlapping-comparison]
    print(number in movie)  # error: [non-overlapping-comparison]
    print(name in dict_.values())  # error: [non-overlapping-comparison]
    print((number, name) in items)  # error: [non-overlapping-comparison]
    print(name in dict_)
    print(name in movie)
    print(number in dict_.values())
    print((name, number) in items)
```

Looking up a key in a mapping doesn't iterate over it, so the mapping can accept other types than
the ones that its `__iter__` method returns:

```py
from collections.abc import Iterator

class Columns(Mapping[str | int, str]):
    def __getitem__(self, key: str | int) -> str:
        return ""

    def __iter__(self) -> Iterator[str]:
        return iter([])

    def __len__(self) -> int:
        return 0

def custom_mapping(columns: Columns) -> None:
    print(1 in columns)
    print("a" in columns)
    print(b"a" in columns)  # error: [non-overlapping-comparison]
```

For a tuple, list or set display, each element is considered on its own:

```py
def displays(number: int, name: str, data: bytes) -> None:
    print(number in ("a", "b"))  # error: [non-overlapping-comparison]
    print(number in ["a", "b"])  # error: [non-overlapping-comparison]
    print(number in {"a", "b"})  # error: [non-overlapping-comparison]
    print(number in ("a", *(b"b", b"c")))  # error: [non-overlapping-comparison]
    print(number in (name, 1))
    print(number in [name, *range(3)])
    print(number in ())
```

A string contains substrings, and `bytes` contain both integers and other `bytes`. Unsupported
element types are already reported by another rule:

```py
def text(number: int, name: str, data: bytes, array: bytearray) -> None:
    print("foo" in name)
    print(b"foo" in data)
    print(number in data)
    print(b"foo" in array)
    number in name  # error: [unsupported-operator]
```

A custom `__contains__` method can accept any object. A custom `__eq__` method of the element type
matters too:

```py
class CustomContains(list[str]):
    def __contains__(self, item: object) -> bool:
        return True

class CustomEq:
    def __eq__(self, other: object) -> bool:
        return True

class Plain: ...

def custom(number: int, custom: CustomContains, elements: list[CustomEq], plain: Plain) -> None:
    print(number in custom)
    print(plain in elements)
    print(CustomEq() in [1, 2, 3])
```

If the container is a union, the test is only reported if no element of the union could contain the
object:

```py
def unions(
    number: int,
    numbers_or_names: list[int] | list[str],
    data_or_names: list[bytes] | dict[str, int],
) -> None:
    print(number in numbers_or_names)
    # error: [non-overlapping-comparison] "Membership test for `int` in `list[bytes] | dict[str, int]`, whose elements have the non-overlapping type `bytes | str`"
    print(number in data_or_names)
```

## `None`

Comparing an object with `None` is a common way to guard against unexpected values at runtime. The
rule never reports it, regardless of the type of the object:

```py
class A: ...
class B: ...

def none(a: A, number: int, names: list[str]) -> None:
    print(a is None)
    print(a is not None)
    print(number == None)
    print(None != a)
    print(None in names)
    print(number in (None, "foo"))
```

`None` is still considered as part of a union:

```py
def optional(a: A | None, b: B, maybe_b: B | None, names: list[str]) -> None:
    print(a == A())
    print(a is None)
    # error: [non-overlapping-comparison] "Comparison between non-overlapping types `A | None` and `B`"
    print(a == b)
```

If both operands could be `None`, but have nothing else in common, the comparison is very likely
still meant to compare the other values:

```py
def both_optional(number: int | None, name: str | None, names: list[str | None]) -> None:
    print(number == name)  # snapshot: non-overlapping-comparison
    print(number is not name)  # error: [non-overlapping-comparison]
    # error: [non-overlapping-comparison] "Membership test for `int | None` in `list[str | None]`, whose elements have the type `str | None`: only `None` can match"
    print(number in names)
```

```snapshot
error[non-overlapping-comparison]: Comparison between types that only have `None` in common
  --> src/mdtest_snippet.py:17:11
   |
17 |     print(number == name)  # snapshot: non-overlapping-comparison
   |           ------^^^^----
   |           |         |
   |           |         Has type `str | None`
   |           Has type `int | None`
```

The two types can also be aliases:

```py
type MaybeNumber = int | None
type MaybeName = str | None

def optional_aliases(number: MaybeNumber, name: MaybeName) -> None:
    # error: [non-overlapping-comparison] "Comparison between types `MaybeNumber` and `MaybeName`, which only have `None` in common"
    print(number == name)
```

## `NotImplemented`

By convention, a method like `__eq__` is annotated as if it never returned `NotImplemented`, so
comparing its result with `NotImplemented` is not a mistake:

```py
def not_implemented(number: int, other: object) -> bool:
    result = number.__eq__(other)
    if result is NotImplemented:
        return False
    return result
```

## Gradual types

A comparison is not reported if either of the types is not fully known:

```py
from typing import Any

from does_not_exist import Unresolved  # error: [import-not-found]

class A: ...
class B: ...
class InheritsAny(Any): ...
class InheritsUnresolved(Unresolved): ...
class Integers(list[int]): ...
class InheritsIntegersAndUnresolved(Integers, Unresolved): ...

def gradual(
    a: A,
    class_a: type[A],
    any_: Any,
    any_or_b: Any | B,
    anys: list[Any],
    untyped_list: list,  # error: [missing-type-argument]
    inherits_any: InheritsAny,
    inherits_unresolved: InheritsUnresolved,
    integers_and_unresolved: InheritsIntegersAndUnresolved,
    unannotated,
) -> None:
    print(a == any_)
    print(a is any_)
    print(a == any_or_b)
    print(a in anys)
    print(a in untyped_list)
    print([a] == anys)
    print(a == inherits_any)
    print(a is inherits_any)
    print(a == inherits_unresolved)
    print(a is inherits_unresolved)
    print(class_a is InheritsUnresolved)
    # `Unresolved` could inherit from `list` and override `__contains__`.
    print("foo" in integers_and_unresolved)
    print(a == unannotated)
    print(a in unannotated)
```

The same goes for an intersection with such a type. For example, the type of a sentinel is often
declared as `Any`, so that it can be used as the default value of any parameter. Comparing it with a
parameter narrows the type of the sentinel too:

```py
MISSING: Any = object()

def sentinel(a: A = MISSING, b: B = MISSING) -> None:
    if a is MISSING:
        reveal_type(MISSING)  # revealed: Any & A
        print(b is MISSING)
```

## Unions and intersections

Unions overlap if any of their elements do:

```py
class A: ...
class B: ...
class C: ...

def unions(a_or_b: A | B, b_or_c: B | C, a: A, c: C, number_or_name: int | str) -> None:
    print(a_or_b == b_or_c)
    print(a_or_b == a)
    print(a_or_b == c)  # error: [non-overlapping-comparison]
    print(a_or_b == number_or_name)  # error: [non-overlapping-comparison]
    print(number_or_name == 3)
    print(number_or_name == b"foo")  # error: [non-overlapping-comparison]
```

```py
def intersections(number_or_name: int | str, value: object, a: A) -> None:
    if not isinstance(number_or_name, int):
        print(number_or_name == 3)  # error: [non-overlapping-comparison]
        print(number_or_name == "foo")
    if not isinstance(value, A):
        print(value == a)
        print(value == 3)
    if hasattr(a, "name"):
        print(a == A())
        print(a == B())  # error: [non-overlapping-comparison]
```

## Numbers

`int`, `float` and `complex` objects can be equal to each other, and `bool` is a subclass of `int`:

```py
import numbers
from typing import SupportsIndex

def numeric(
    integer: int,
    float_: float,
    complex_: complex,
    flag: bool,
    number: numbers.Number,
    index: SupportsIndex,
    name: str,
) -> None:
    print(integer == float_)
    print(integer == complex_)
    print(float_ != complex_)
    print(flag == integer)
    print(flag == float_)
    print(flag == 1)
    print(1 == 1.0)
    print(number == 1)
    print(number == float_)
    print(index == 1.0)
    print(float_ == name)  # error: [non-overlapping-comparison]
    print(flag == name)  # error: [non-overlapping-comparison]
    print(number == name)  # error: [non-overlapping-comparison]
    print(index == name)  # error: [non-overlapping-comparison]

    if isinstance(float_, float):
        print(float_ == integer)
        print(float_ is integer)  # error: [non-overlapping-comparison]
```

Values of different subclasses of the same builtin class can be equal to each other:

```py
class Meters(int): ...
class Seconds(int): ...
class Name(str): ...

def subclasses(meters: Meters, seconds: Seconds, name: Name) -> None:
    print(meters == seconds)
    print(meters == 1.5)
    print(name == "foo")
    print(meters is seconds)  # error: [non-overlapping-comparison]
    print(name == meters)  # error: [non-overlapping-comparison]
```

## Bytes

`bytes`, `bytearray` and `memoryview` objects can be equal to each other. The latter two can also be
equal to any other object that supports the buffer protocol:

```py
from array import array
from ctypes import Array, c_char
from mmap import mmap

class Header(bytes): ...
class Body(bytes): ...

def buffers(data: bytes, array_: bytearray, view: memoryview, integers: array[int], map_: mmap, chars: Array[c_char]) -> None:
    print(data == array_)
    print(array_ == view)
    print(view == data)
    print(view == integers)
    print(array_ == map_)
    print(view == chars)
    print(data == map_)  # error: [non-overlapping-comparison]
    print(data == chars)  # error: [non-overlapping-comparison]
    print(map_ == chars)  # error: [non-overlapping-comparison]
    print(array_ is data)  # error: [non-overlapping-comparison]
    print(array_ == "foo")  # error: [non-overlapping-comparison]
    print(data == [102, 111, 111])  # error: [non-overlapping-comparison]

def subclasses(header: Header, body: Body, array_: bytearray) -> None:
    print(header == body)
    print(header == array_)
    print(header is body)  # error: [non-overlapping-comparison]
```

A `bytearray` can be equal to an object that implements a protocol, even if it doesn't implement the
protocol itself:

```py
from typing import Protocol

class BytesLike(Protocol):
    def __buffer__(self, flags: int, /) -> memoryview: ...
    def capitalize(self) -> bytes: ...

def bytes_likes(bytes_like: BytesLike, array_: bytearray) -> None:
    print(bytes_like == array_)
    print(bytes_like is array_)  # error: [non-overlapping-comparison]
```

## Containers

Two containers overlap if their elements do. This means that the rule reports a comparison between
`list[int]` and `list[str]`, even though two empty lists are equal:

```py
from collections import ChainMap, Counter, OrderedDict, defaultdict, deque
from collections.abc import Iterator, Mapping, Sequence, Set as AbstractSet

def lists(
    integers: list[int], floats: list[float], names: list[str], both: list[int | str], integer_sequence: Sequence[int]
) -> None:
    print(integers == names)  # error: [non-overlapping-comparison]
    print(integers is names)  # error: [non-overlapping-comparison]
    print(integers == floats)
    print(integers == both)
    print(integers == [1, 2, 3])
    print(integers == [])
    print(integers == ["foo"])  # error: [non-overlapping-comparison]
    print(integer_sequence == integers)
    print(integer_sequence == (1, 2, 3))
    print(integer_sequence == names)  # error: [non-overlapping-comparison]
    print(integer_sequence == "foo")  # error: [non-overlapping-comparison]

def nested_lists(integers: list[list[list[int]]], names: list[list[list[str]]]) -> None:
    print(integers == names)  # error: [non-overlapping-comparison]
```

`list`, `tuple`, `set`, `deque` and `range` objects are never equal to each other, and neither are
the results of functions such as `map()` or `zip()`:

```py
def generator() -> Iterator[int]:
    yield 1

def different_kinds(integers: list[int], tuple_: tuple[int, ...], set_: set[int], queue: deque[int]) -> None:
    print(integers == tuple_)  # error: [non-overlapping-comparison]
    print(integers == set_)  # error: [non-overlapping-comparison]
    print(integers == queue)  # error: [non-overlapping-comparison]
    print(range(3) == [0, 1, 2])  # error: [non-overlapping-comparison]
    print(map(int, "123") == [1, 2, 3])  # error: [non-overlapping-comparison]
    print(generator() == [1])  # error: [non-overlapping-comparison]
    print((x for x in integers) == integers)  # error: [non-overlapping-comparison]
```

Two `deque` objects are compared like two lists:

```py
def deques(integers: deque[int], floats: deque[float], names: deque[str], integer_sequence: Sequence[int]) -> None:
    print(integers == names)  # error: [non-overlapping-comparison]
    print(integers != names)  # error: [non-overlapping-comparison]
    print(integers == floats)
    print(integers == integer_sequence)
```

Tuples are compared element by element:

```py
def tuples(
    one: tuple[int],
    two: tuple[int, int],
    many: tuple[int, ...],
    names: tuple[str, ...],
    one_name: tuple[int, str],
    at_least_one: tuple[int, *tuple[str, ...]],
) -> None:
    print(one == two)  # error: [non-overlapping-comparison]
    print(one is two)  # error: [non-overlapping-comparison]
    print(two == one_name)  # error: [non-overlapping-comparison]
    print(many == names)  # error: [non-overlapping-comparison]
    print(names == two)  # error: [non-overlapping-comparison]
    print(at_least_one == two)  # error: [non-overlapping-comparison]
    print(at_least_one == names)  # error: [non-overlapping-comparison]
    print(at_least_one == ())  # error: [non-overlapping-comparison]
    print(two == ())  # error: [non-overlapping-comparison]
    print(many == two)
    print(many == ())
    print(two == (1, 2))
    print(at_least_one == one)
    print(at_least_one == one_name)
```

A set can be equal to a `frozenset`, and to a view of the keys or items of a dictionary:

```py
def sets(
    integers: set[int],
    frozen: frozenset[int],
    names: frozenset[str],
    abstract: AbstractSet[int],
    dictionary: dict[str, int],
) -> None:
    print(integers == frozen)
    print(abstract == frozen)
    print(names == dictionary.keys())
    print(integers == names)  # error: [non-overlapping-comparison]
    print(integers == dictionary.keys())  # error: [non-overlapping-comparison]
    print(dictionary.keys() == ["foo"])  # error: [non-overlapping-comparison]
    print(dictionary.values() == [1])  # error: [non-overlapping-comparison]
    print(dictionary.items() == {("foo", 1)})
    print(dictionary.items() == {(1, "foo")})  # error: [non-overlapping-comparison]
```

Mappings of different classes can be equal to each other:

```py
def mappings(
    dictionary: dict[str, int],
    ordered: OrderedDict[str, int],
    counter: Counter[str],
    default: defaultdict[str, int],
    chain: ChainMap[str, int],
    mapping: Mapping[str, int],
    other_keys: dict[bytes, int],
    other_values: Mapping[str, bytes],
) -> None:
    print(dictionary == ordered)
    print(ordered == default)
    print(counter == ordered)
    print(default == mapping)
    print(chain == dictionary)
    print(dictionary == {})
    print(dictionary == {"foo": 1})
    print(dictionary == other_keys)  # error: [non-overlapping-comparison]
    print(ordered == other_values)  # error: [non-overlapping-comparison]
    print(counter == other_values)  # error: [non-overlapping-comparison]
    print(counter != other_values)  # error: [non-overlapping-comparison]
    print(default == other_values)  # error: [non-overlapping-comparison]
    print(dictionary == [("foo", 1)])  # error: [non-overlapping-comparison]
    print(ordered == [("foo", 1)])  # error: [non-overlapping-comparison]
```

A `TypedDict` is a dictionary at runtime:

```py
from typing import TypedDict

class Movie(TypedDict):
    title: str

class Book(TypedDict):
    title: str
    pages: int

def typed_dicts(movie: Movie, book: Book, dictionary: dict[str, object], other_keys: dict[int, str]) -> None:
    print(movie == {"title": "Alien"})
    print(movie == dictionary)
    print(movie == book)
    print(movie == other_keys)  # error: [non-overlapping-comparison]
    print(movie == "Alien")  # error: [non-overlapping-comparison]
```

So are named tuples:

```py
from typing import NamedTuple

class Point(NamedTuple):
    x: int
    y: int

class Size(NamedTuple):
    width: int
    height: int

class FullName(NamedTuple):
    first: str
    last: str

def named_tuples(point: Point, size: Size, name: FullName, pair: tuple[int, int]) -> None:
    print(point == size)
    print(point == pair)
    print(point == (1, 2))
    print(point == name)  # error: [non-overlapping-comparison]
    print(point == (1, 2, 3))  # error: [non-overlapping-comparison]
    print(point is size)  # error: [non-overlapping-comparison]
```

The type arguments of other generic classes are compared in the same way:

```py
class Box[T]:
    def __init__(self, value: T) -> None:
        self.value = value

    def replace(self, value: T) -> None:
        self.value = value

class IntBox(Box[int]): ...

class Consumer[T]:
    def consume(self, value: T) -> None: ...

def generics(
    integer: Box[int], float_: Box[float], name: Box[str], int_box: IntBox, consumer: Consumer[int], other: Consumer[str]
) -> None:
    print(integer == float_)
    print(integer == int_box)
    print(integer == name)  # error: [non-overlapping-comparison]
    print(int_box == name)  # error: [non-overlapping-comparison]
    # The same object can consume both integers and strings.
    print(consumer == other)
```

The rule ignores the type arguments for a `TypeVarTuple`. ty treats a legacy `TypeVarTuple` as
invariant, but here, too, the same object can consume both integers and strings:

```py
from typing import Generic, TypeVarTuple

Ts = TypeVarTuple("Ts")

class Signal(Generic[*Ts]):
    def emit(self, *values: *Ts) -> None: ...

def variadic_generics(signal: Signal[int], other: Signal[str]) -> None:
    print(signal == other)
```

## Literals

A literal in the source code is compared by value, as is an operand with an explicit `Literal` type:

```py
from typing import Final, Literal, LiteralString

type Mode = Literal["r", "w"]

def literals(mode: Mode, name: str, string: LiteralString, number: Literal[1, 2], true: Literal[True]) -> None:
    # error: [non-overlapping-comparison] "Comparison between non-overlapping types `Mode` and `Literal["a"]`"
    print(mode == "a")
    print(mode in ("a", "b"))  # error: [non-overlapping-comparison]
    print(number == 3)  # error: [non-overlapping-comparison]
    print(number == -1)  # error: [non-overlapping-comparison]
    print(number is 3)  # error: [non-overlapping-comparison]
    print(number is True)  # error: [non-overlapping-comparison]
    print(1 == 2)  # error: [non-overlapping-comparison]
    print(mode == number)  # error: [non-overlapping-comparison]
    print(mode == "r")
    print(mode in ("a", "r"))
    print(mode == name)
    print(mode == string)
    print(name == "a")
    print(string == "a")
    print(number == 1.0)
    print(number == true)
    print(true == 1)
```

```py
def other_mode(mode: Mode, other: Literal["w", "a"], unrelated: Literal["x"]) -> None:
    print(mode == other)
    print(mode == unrelated)  # error: [non-overlapping-comparison]
    if mode == "r":
        return
    print(mode == "r")  # error: [non-overlapping-comparison]
```

`True` and `False` are not distinguished from each other, since comparing a value with one of them
is usually deliberate:

```py
def booleans(flag: bool, true: Literal[True]) -> None:
    print(true == False)
    print(True is False)
    if flag is True:
        print(flag is False)
```

The result of a type guard is a `bool`:

```py
from typing import TypeIs

def is_int(value: object) -> TypeIs[int]:
    return isinstance(value, int)

def type_guard(value: object) -> None:
    print(is_int(value) == True)
    # error: [non-overlapping-comparison] "Comparison between non-overlapping types `bool` and `Literal["yes"]`"
    print(is_int(value) == "yes")
```

ty often infers a literal type for a variable whose value could easily change, such as a constant
that is meant to be edited. The rule only uses the general type of such a value:

```py
VERBOSITY = 0
MODE: Final = "production"

def constants() -> None:
    print(VERBOSITY == 1)
    print(MODE == "debug")
    # error: [non-overlapping-comparison] "Comparison between non-overlapping types `int` and `Literal["1"]`"
    print(VERBOSITY == "1")

def local(flag: bool) -> None:
    number = 1
    print(number == 2)
    mode = "r" if flag else "w"
    print(mode == "a")
    print((number, mode) == (2, "a"))
    for suffix in (".py", ".pyi"):
        print(suffix == ".txt")
    # error: [non-overlapping-comparison] "Comparison between non-overlapping types `str` and `Literal[b"r"]`"
    print(mode == b"r")
```

This also makes the rule independent of the Python version and platform that ty assumes:

```py
import os
import sys

def environment() -> None:
    print(sys.platform == "win32")
    print(os.name == "nt")
    print(sys.version_info[0] == 2)
    print(sys.version_info[:2] == (3, 8))
    print(sys.version_info[0] == "3")  # error: [non-overlapping-comparison]
```

The same goes for a variable whose value depends on one of them, even if it has an explicit
`Literal` type:

```py
def host() -> None:
    system: Literal["windows", "other"] = "windows" if sys.platform == "win32" else "other"
    reveal_type(system)  # revealed: Literal["other"]
    print(system == "windows")
```

## Enums

```py
from enum import Enum, Flag, IntEnum, StrEnum
from typing import Literal

class Color(Enum):
    RED = 1
    GREEN = 2
    BLUE = 3

class Shape(Enum):
    SQUARE = 1

class Permission(Flag):
    READ = 1
    WRITE = 2

def enums(color: Color, shape: Shape, permission: Permission, name: str) -> None:
    print(color == Color.RED)
    print(color is Color.RED)
    print(color in (Color.RED, Color.GREEN))
    print(permission == Permission.READ | Permission.WRITE)
    print(name in Color)
    print(color == shape)  # error: [non-overlapping-comparison]
    print(color is Shape.SQUARE)  # error: [non-overlapping-comparison]
    print(color in [Shape.SQUARE])  # error: [non-overlapping-comparison]
    print(permission == 1)  # error: [non-overlapping-comparison]
```

A common mistake is to compare a member of an enum with its value or name:

```py
def values(color: Color) -> None:
    # error: [non-overlapping-comparison] "Comparison between non-overlapping types `Color` and `Literal[1]`"
    print(color == 1)
    print(color == "RED")  # error: [non-overlapping-comparison]
    print(color in ("RED", "GREEN"))  # error: [non-overlapping-comparison]
    print(color.value == 1)
    print(color.name == "RED")
    print(color.value == "RED")  # error: [non-overlapping-comparison]
```

Members of an enum that also inherits from `int` or `str` are equal to their values:

```py
class Number(IntEnum):
    ONE = 1
    TWO = 2

class OtherNumber(IntEnum):
    ONE = 1

class Direction(StrEnum):
    UP = "up"
    DOWN = "down"

class LegacyDirection(str, Enum):
    UP = "up"
    DOWN = "down"

def mixins(number: Number, other: OtherNumber, direction: Direction, legacy: LegacyDirection, name: str) -> None:
    print(number == 1)
    print(number == 1.0)
    print(number == other)
    print(direction == "up")
    print(direction == name)
    print(direction == legacy)
    print(legacy in ("up", "down"))
    print(number is other)  # error: [non-overlapping-comparison]
    print(number == "ONE")  # error: [non-overlapping-comparison]
    print(direction == number)  # error: [non-overlapping-comparison]
    print(direction == "left")  # error: [non-overlapping-comparison]
```

A member that is accessed on its class is compared by value, as is a narrowed variable:

```py
def members(color: Color, red_or_green: Literal[Color.RED, Color.GREEN]) -> None:
    print(Color.RED == Color.GREEN)  # error: [non-overlapping-comparison]
    print(red_or_green == Color.BLUE)  # error: [non-overlapping-comparison]
    print(red_or_green == Color.GREEN)

    default = Color.RED
    print(default == Color.GREEN)

    if color is Color.RED:
        return
    print(color is Color.RED)  # error: [non-overlapping-comparison]
    print(color is Color.GREEN)
```

A custom `__ne__` method determines the result of `!=`, but it has no influence on `==`:

```py
class Level(Enum):
    LOW = 1
    HIGH = 2

    def __ne__(self, other: object) -> bool:
        return False

def custom_inequality() -> None:
    print(Level.LOW != Level.HIGH)
    print(Level.LOW == Level.HIGH)  # error: [non-overlapping-comparison]
```

An earlier comparison with an object of an unknown type doesn't change what is known about the
member:

```py
def unknown_object(shape: Shape, unannotated) -> None:
    if unannotated is Color.RED:
        reveal_type(Color.RED)  # revealed: Literal[Color.RED] & Unknown
        print(shape is Color.RED)  # error: [non-overlapping-comparison]
```

## Narrowed attributes and subscripts

ty preserves the narrowed type of an attribute or a subscript until it is assigned again, but a
method call could have changed its value in the meantime. The rule therefore only reports a
comparison with an attribute or a subscript if the comparison is also suspicious without narrowing:

```py
from enum import Enum
from typing import Literal

class State(Enum):
    PENDING = 1
    RUNNING = 2
    DONE = 3

class Job:
    state: State = State.PENDING
    mode: Literal["fast", "slow"]
    result: int | str | None

    def advance(self) -> None: ...

def attributes(job: Job) -> None:
    assert job.state == State.PENDING
    job.advance()
    print(job.state == "done")  # error: [non-overlapping-comparison]
    assert job.state == State.DONE

def excluded(job: Job) -> None:
    assert job.state != State.DONE
    assert job.mode != "fast"
    job.advance()
    print(job.mode == "medium")  # error: [non-overlapping-comparison]
    assert job.state == State.DONE

def instances(job: Job) -> None:
    assert isinstance(job.result, int)
    job.advance()
    print(job.result == "done")
    # error: [non-overlapping-comparison] "Comparison between non-overlapping types `int | str | None` and `Literal[b"done"]`"
    print(job.result == b"done")

def subscripts(jobs: dict[str, int | str], advance) -> None:
    jobs["a"] = 1
    advance()
    print(jobs["a"] == "done")
    print(jobs["a"] == b"done")  # error: [non-overlapping-comparison]
```

Narrowing can also reveal that two types do overlap:

```py
class Symbol: ...
class Expression: ...
class TypeVariable(Symbol, Expression): ...

class Entry:
    symbol: Symbol | None

def inherits_from_both(entry: Entry, expression: Expression) -> None:
    print(entry.symbol is expression)  # error: [non-overlapping-comparison]
    if isinstance(entry.symbol, TypeVariable):
        print(entry.symbol is expression)
```

## `NewType`s

Two `NewType`s only overlap if one of them is derived from the other. Values of the underlying type
can be compared with a `NewType`:

```py
from typing import NewType

UserId = NewType("UserId", int)
AdminId = NewType("AdminId", UserId)
OrderId = NewType("OrderId", int)
Name = NewType("Name", str)

def new_types(user: UserId, admin: AdminId, order: OrderId, name: Name) -> None:
    print(user == 1)
    print(user == 1.0)
    print(user == admin)
    print(name == "foo")
    print(user == order)  # error: [non-overlapping-comparison]
    print(admin is order)  # error: [non-overlapping-comparison]
    print(user == name)  # error: [non-overlapping-comparison]
    print(name == 1)  # error: [non-overlapping-comparison]
```

## Type variables

A type variable overlaps with everything that overlaps with its upper bound or with one of its
constraints:

```py
class A: ...
class B: ...

def unbounded[T, U](t: T, u: U, a: A) -> None:
    print(t == u)
    print(t == a)

def bounded[T: A, U: A](t: T, u: U, a: A, b: B) -> None:
    print(t == t)
    print(t == u)
    print(t == a)
    print(t == b)  # error: [non-overlapping-comparison]

def constrained[S: (str, bytes)](left: S, right: S, name: str, number: int) -> None:
    print(left == right)
    print(left == name)
    print(left == b"")
    print(left == number)  # error: [non-overlapping-comparison]
```

## Protocols

An instance of a class overlaps with a protocol if the class implements the protocol. An object can
implement two different protocols, so the rule doesn't report comparisons between protocols:

```py
from collections.abc import Hashable, Iterable, Sized
from typing import Protocol

class HasName(Protocol):
    @property
    def name(self) -> str: ...

class HasId(Protocol):
    id: int

class User:
    id: int = 0
    name: str = ""

class Anonymous: ...

def protocols(has_name: HasName, has_id: HasId, user: User, anonymous: Anonymous) -> None:
    print(has_name == user)
    print(user == has_id)
    print(has_name == has_id)
    print(has_name == anonymous)  # error: [non-overlapping-comparison]
    print(has_name == 1)  # error: [non-overlapping-comparison]

def stdlib_protocols(iterable: Iterable[int], sized: Sized, hashable: Hashable, integers: list[int], names: list[str]) -> None:
    print(iterable == sized)
    print(iterable == integers)
    print(sized == integers)
    print(hashable == {1, 2})
    print(iterable == names)  # error: [non-overlapping-comparison]
    print(hashable == integers)  # error: [non-overlapping-comparison]
```

If a protocol declares an `__eq__` method, the rule assumes that it is a custom one:

```py
class ComparableName(HasName, Protocol):
    def __eq__(self, other: object) -> bool: ...

def custom_equality(comparable: ComparableName, anonymous: Anonymous) -> None:
    print(comparable == anonymous)
    print(comparable is anonymous)  # error: [non-overlapping-comparison]
```

The type arguments of a protocol don't matter if the class doesn't inherit from it. `list[int]`
doesn't implement `SupportsAppend[int | str]`, but `list[int | str]` does, and two such lists can be
equal:

```py
class SupportsAppend[T](Protocol):
    def append(self, value: T, /) -> None: ...

def type_arguments(numbers: list[int], numbers_or_names: SupportsAppend[int | str]) -> None:
    print(numbers == numbers_or_names)
```

If an object is known to implement a protocol or to be callable in addition to being an instance of
a class, it can be compared with other objects of either kind:

```py
from collections.abc import Callable
from typing import runtime_checkable

@runtime_checkable
class Closable(Protocol):
    def close(self) -> None: ...

def narrowed(anonymous: Anonymous, closable: Closable, callback: Callable[[int], str], number: int) -> None:
    if isinstance(anonymous, Closable):
        reveal_type(anonymous)  # revealed: Anonymous & Closable
        print(anonymous == closable)
        print(anonymous == Anonymous())
        print(anonymous == number)  # error: [non-overlapping-comparison]
    if callable(anonymous):
        reveal_type(anonymous)  # revealed: Anonymous & ((...) -> object)
        print(anonymous == callback)
        print(anonymous == Anonymous())
        print(anonymous == number)  # error: [non-overlapping-comparison]
```

A member of an enum can implement a protocol that the enum as a whole doesn't implement:

```py
from enum import Enum
from typing import Literal

class Color(Enum):
    RED = 1
    GREEN = 2

class NamedRed(Protocol):
    @property
    def name(self) -> Literal["RED"]: ...

def enum_members(named_red: NamedRed) -> None:
    print(named_red == Color.RED)
    print(named_red == Color.GREEN)  # error: [non-overlapping-comparison]
```

## Class objects

Two class objects overlap if one of the classes inherits from the other:

```py
class A: ...
class B: ...
class Child(A): ...

class MetaEq(type):
    def __eq__(self, other: object) -> bool:
        return True

class WithMetaEq(metaclass=MetaEq): ...

def class_objects(a: A, value: object, class_a: type[A], class_b: type[B], any_class: type) -> None:
    print(type(a) is A)
    print(type(a) == Child)
    print(type(value) is A)
    print(class_a == any_class)
    print(class_a in (Child, B))
    print(int is bool)
    print(type(a) is B)  # error: [non-overlapping-comparison]
    print(class_a == class_b)  # error: [non-overlapping-comparison]
    print(class_a in (B, int))  # error: [non-overlapping-comparison]
    print(A == B)  # error: [non-overlapping-comparison]
    print(WithMetaEq == A)
    print(WithMetaEq is A)  # error: [non-overlapping-comparison]
```

The rule doesn't check whether a class implements a protocol, since implementations often deviate
from the protocol in some detail:

```py
from typing import Protocol

class HasName(Protocol):
    name: str

class OptionalName:
    name: str | None = None

def protocols(named: HasName) -> None:
    print(type(named) is OptionalName)
```

ty infers the same type for functions that are implemented in C as for all other functions, but
their classes are different at runtime:

```py
import types

print(type(open) is types.BuiltinFunctionType)
print(type(protocols) is types.FunctionType)
```

It is a common mistake to compare a class with its name or with one of its instances:

```py
def class_names(a: A, class_a: type[A], value: object) -> None:
    print(type(a) == "A")  # error: [non-overlapping-comparison]
    print(type(value) == "A")  # error: [non-overlapping-comparison]
    print(a == A)  # error: [non-overlapping-comparison]
    print(class_a.__name__ == "A")
```

## Type forms

The objects that describe types at runtime come in many forms, and the types that ty infers for them
don't always describe which of them can be equal:

```py
from typing import Any, List, Optional, Union, get_origin

def type_forms(tp: type, origin: object) -> None:
    print(tp is Any)
    print(tp == List)
    print(tp == Optional[int])
    print(tp == list[int])
    print(tp in (int, str, Union[int, str], int | str))
    print(get_origin(tp) is Union)
    print(origin is list)
```

## Functions, methods and modules

```py
import os
from collections.abc import Callable

def function(x: int) -> int:
    return x

def other_function(x: str) -> str:
    return x

class CallableClass:
    def __call__(self) -> int:
        return 1

class A:
    def method(self) -> int:
        return 1

def callables(callback: Callable[[], int], instance: CallableClass, a: A, name: str) -> None:
    print(function == other_function)
    print(callback == function)
    print(callback == instance)
    print(callback is A)
    print(callback == a.method)
    print(a.method == a.method)
    print(callback == a)  # error: [non-overlapping-comparison]
    print(callback == 1)  # error: [non-overlapping-comparison]
    print(function == 1)  # error: [non-overlapping-comparison]
    print(os == name)  # error: [non-overlapping-comparison]
```

An object with a custom `__eq__` method can be equal to a function, and a variable of type `object`
can contain a function:

```py
class CustomEq:
    def __eq__(self, other: object) -> bool:
        return True

def other_objects(callback: Callable[[], int], custom: CustomEq, value: object) -> None:
    print(callback == custom)
    print(callback == value)
```

A function can have any attribute, so it can implement any protocol. `functools.wraps` returns a
function as well, although typeshed describes the result as an instance of another class:

```py
from functools import wraps
from types import FunctionType
from typing import Protocol

class Marked(Protocol):
    marker: str

def function_instances(original: FunctionType, marked: Marked) -> None:
    @wraps(original)
    def wrapper() -> None: ...

    print(wrapper is original)
    print(original is marked)
    print(original == 1)  # error: [non-overlapping-comparison]
```

A missing call is a common mistake:

```py
def missing_calls(a: A, name: str) -> None:
    # error: [non-overlapping-comparison] "Comparison between non-overlapping types `bound method A.method() -> int` and `Literal[1]`"
    print(a.method == 1)
    print(name.upper == "FOO")  # error: [non-overlapping-comparison]
    print(function in [1, 2, 3])  # error: [non-overlapping-comparison]
```

## Recursive types

```py
type Json = str | int | list[Json] | dict[str, Json]
type Nested = list[Nested] | bytes

def recursive(json: Json, nested: Nested, data: bytes) -> None:
    print(json == {"foo": [1, 2]})
    print(json == nested)
    print(json == [])
    print(json == data)  # error: [non-overlapping-comparison]
    print(nested == 1)  # error: [non-overlapping-comparison]
```

The type arguments of a recursive alias or class can become larger with every step. Types that are
nested too deeply are assumed to overlap:

```py
type Growing[T] = T | list[Growing[list[T]]]

class Tree[T](list["Tree[list[T]]"]): ...
class OtherTree[T](list["OtherTree[list[T]]"]): ...

def growing(integers: Growing[int], names: Growing[str], tree: Tree[int], other: Tree[str], unrelated: OtherTree[int]) -> None:
    print(integers == names)
    print(tree == other)
    print(tree == unrelated)
    print(tree == integers)
    print(tree == 1)  # error: [non-overlapping-comparison]
```

## Ambiguous names

`a.py`:

```py
class Name: ...
```

`b.py`:

```py
from collections.abc import Iterator

class Name: ...

class Names:
    def __iter__(self) -> Iterator[Name]:
        return iter([Name()])
```

`main.py`:

```py
import a
import b

def ambiguous(left: a.Name, right: b.Name, names: b.Names) -> None:
    print(left == right)  # snapshot: non-overlapping-comparison
    # error: [non-overlapping-comparison] "Membership test for `a.Name` in `Names`, whose elements have the non-overlapping type `b.Name`"
    print(left in names)
```

```snapshot
error[non-overlapping-comparison]: Comparison between non-overlapping types
 --> src/main.py:5:11
  |
5 |     print(left == right)  # snapshot: non-overlapping-comparison
  |           ----^^^^-----
  |           |       |
  |           |       Has type `b.Name`
  |           Has type `a.Name`
info: `a.Name` and `b.Name` are unrelated classes, and neither has a custom `__eq__` method
```

## Conditions

If a comparison is reported by `non-overlapping-comparison`, neither the comparison nor a condition
that contains it is reported by `redundant-condition-strict` as well:

```toml
[rules]
non-overlapping-comparison = "error"
redundant-condition-strict = "error"
```

```py
def conditions(number: int, name: str, flag: bool) -> None:
    if number == name:  # error: [non-overlapping-comparison]
        pass
    if not number == name:  # error: [non-overlapping-comparison]
        pass
    if flag and number == name:  # error: [non-overlapping-comparison]
        pass
    while number in ("a", "b"):  # error: [non-overlapping-comparison]
        break
    assert number != name  # error: [non-overlapping-comparison]
    print(not number == name)  # error: [non-overlapping-comparison]
```

Other conditions with a fixed outcome are still reported:

```py
VERBOSITY = 0

def other_conditions(number: int) -> None:
    if VERBOSITY == 1:  # error: [redundant-condition-strict]
        pass
    if number is None:  # error: [redundant-condition-strict]
        pass
```
