## What it does

Checks for imports of third-party modules that have no type stubs and are not part of a package with
a [`py.typed` marker file][py.typed].

## Why is this bad?

ty infers types from the source code of these modules. Anything that isn't annotated there may be
inferred as `Unknown`, so ty can miss errors in code that uses it.

A package without a `py.typed` file also makes no claim that its annotations are complete or
correct.

Type stubs may be available separately. For example, the `types-PyYAML` package contains stubs for
the `yaml` module.

## Rule status

This rule is disabled by default because many packages have no type information, and the types that
ty infers from their source code can still be useful.

## Known limitations

ty does not report packages that are installed in editable mode, because their source code is
usually part of the same project or workspace. Modules found through `environment.extra-paths` are
not reported either.

Imports of [namespace packages](https://docs.python.org/3/reference/import.html#namespace-packages)
themselves, such as `import ns`, are not reported: each of their submodules can come from a
different package. Imports of the submodules, such as `import ns.child`, are checked.

ty also skips imports replaced with `Any` by `analysis.replace-imports-with-any`.

## Examples

```python {data-mdtest="ignore"}
# PyYAML has no `py.typed` file, and `types-PyYAML` is not installed
import yaml  # error: [untyped-import]
```

[py.typed]: https://typing.python.org/en/latest/spec/distributing.html#packaging-type-information
