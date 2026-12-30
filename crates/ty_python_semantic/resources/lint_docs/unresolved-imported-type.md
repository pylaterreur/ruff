## What it does

Checks for annotations, base classes and other uses of types that are unknown because ty cannot
resolve an import.

## Why is this bad?

ty infers `Unknown` for a name bound by an import that it cannot resolve. `Unknown` is assignable to
and from every type. If you use the name in an annotation, ty no longer detects mistakes in the code
that depends on this annotation.

`import-not-found` reports the import itself. This diagnostic is often suppressed, for example with
`analysis.allowed-unresolved-imports`, because a dependency is optional or its type stubs are
missing. After that, nothing shows which annotations are affected:

```python
from billing import Invoice  # ty: ignore[import-not-found]


def total(invoice: Invoice) -> int:  # error: [unresolved-imported-type]
    return invoice.price  # ty does not know whether `Invoice` has this attribute
```

To fix the diagnostic, install the missing package or its type stubs, or
[configure ty to find the module](https://docs.astral.sh/ty/reference/typing-faq/#why-cant-ty-resolve-my-imports).
If that is not possible, you can describe the parts of the type that you use with a protocol:

```python
from typing import Protocol


class Invoice(Protocol):
    amount: int


def total(invoice: Invoice) -> int:
    return invoice.price  # error: [missing-attribute]
```

If you want a module's types to be `Any`, add the module to `analysis.replace-imports-with-any`. The
rule does not report types from these modules.

This rule is analogous to mypy's [`no-any-unimported`][no-any-unimported] error code, which is
enabled by mypy's [`--disallow-any-unimported`][disallow-any-unimported] option.

## Examples

A class with an unknown base class accepts any attribute access:

```python
from framework import Model  # ty: ignore[import-not-found]


class User(Model):  # error: [unresolved-imported-type]
    name: str


print(User().email)  # ty does not know whether `Model` defines this attribute
```

The rule also reports a name that has a fallback. ty infers a union of `Unknown` and the fallback
for this name, which still accepts any value:

```python
try:
    from billing import Invoice  # ty: ignore[import-not-found]
except ImportError:

    class Invoice:
        amount: int


def total(invoice: Invoice) -> int:  # error: [unresolved-imported-type]
    return invoice.amount
```

## Rule status

This rule is disabled by default. Code can depend on modules that ty cannot resolve for good
reasons, and fixing the affected annotations can require type stubs for third-party packages.

## Known limitations

The rule follows re-exports and assignments such as `Base = declarative_base()` to find the
unresolved import. It does not report a type that depends on the import in a less direct way, for
example through a function's return value or tuple unpacking.

[disallow-any-unimported]: https://mypy.readthedocs.io/en/stable/command_line.html#cmdoption-mypy-disallow-any-unimported
[no-any-unimported]: https://mypy.readthedocs.io/en/stable/error_code_list2.html#code-no-any-unimported
