## What it does

Detects calls to functions and methods that have no type annotations.

## Why is this bad?

By default, ty infers `Unknown` for the parameters and the return type of a function without
annotations. It therefore accepts arguments of any type, and it can't check what the caller does
with the result:

```python
def total_price(prices, discount):
    return sum(prices) * (1 - discount)


# error: "Call to untyped function `total_price`"
total = total_price("19.99", 0.1)  # TypeError at runtime; not detected by ty
total.upper()  # not detected either
```

Annotating the function lets ty catch both mistakes:

```python
def total_price(prices: list[float], discount: float) -> float:
    return sum(prices) * (1 - discount)


total = total_price("19.99", 0.1)  # error: [invalid-argument-type]
total.upper()  # error: [missing-attribute]
```

Linter rules such as Ruff's [`ANN001`][ann001] and [`ANN201`][ann201] can find missing annotations
in your own code. This rule also reports calls to unannotated functions in third-party packages. For
some packages, you can install separate [stubs][stub-files] that provide the annotations.

## Which calls are reported

A function counts as untyped if neither its return type nor any of its parameters is annotated. A
single annotation is enough to avoid the diagnostic.

ty doesn't report a call if annotations wouldn't tell it anything new. For example, it knows the
type of `self`, and it knows that calling a class returns an instance of that class. It therefore
doesn't report calls to a constructor that has no other parameters:

```python
class Counter:
    def __init__(self):
        self.count = 0

    def add(self, amount):
        self.count += amount


counter = Counter()  # no error
counter.add(1)  # error: [untyped-call]
```

If `analysis.return-type-inference` is `"always"`, ty also doesn't report calls to functions without
parameters if it can infer their return type.

The rule only applies to call expressions. It ignores methods that Python calls implicitly, such as
the ones that implement operators and `with` statements. It also ignores lambdas and objects of type
`Any` or `Unknown`.

This rule is similar to mypy's [`no-untyped-call`][no-untyped-call] error code, which is enabled by
mypy's [`--strict`][mypy-strict] mode and can also be enabled on its own using mypy's
[`--disallow-untyped-calls`][disallow-untyped-calls] option. ty always checks the bodies of
functions without annotations, so it also reports the calls there. mypy only does that in strict
mode or with [`--check-untyped-defs`][check-untyped-defs].

## Default level

This rule is disabled by default because calls to unannotated functions are very common in code that
is only partially typed.

## See also

- `dynamic-function-decorator-return` reports decorators that replace a function with an object of
    type `Any` or `Unknown`. Calls to such an object aren't checked either.

[ann001]: https://docs.astral.sh/ruff/rules/unannotated-parameter/
[ann201]: https://docs.astral.sh/ruff/rules/missing-return-annotation-for-public-function/
[check-untyped-defs]: https://mypy.readthedocs.io/en/stable/command_line.html#cmdoption-mypy-check-untyped-defs
[disallow-untyped-calls]: https://mypy.readthedocs.io/en/stable/command_line.html#cmdoption-mypy-disallow-untyped-calls
[mypy-strict]: https://mypy.readthedocs.io/en/stable/command_line.html#cmdoption-mypy-strict
[no-untyped-call]: https://mypy.readthedocs.io/en/stable/error_code_list2.html#code-no-untyped-call
[stub-files]: https://typing.python.org/en/latest/spec/distributing.html#stub-files
