# Untyped third-party imports

Third-party packages declare type information with a
[`py.typed` file](https://typing.python.org/en/latest/spec/distributing.html#packaging-type-information)
or with stubs (`.pyi` files). ty infers types from the source code of packages that have neither.
The `untyped-import` rule reports imports of modules from those packages.

```toml
[environment]
python = "/.venv"

[rules]
untyped-import = "warn"
```

## Packages without type information

### Plain imports

`/.venv/<path-to-site-packages>/untyped/__init__.py`:

```py
```

`main.py`:

```py
# snapshot: untyped-import
import untyped
```

```snapshot
warning[untyped-import]: Module `untyped` has no type stubs or `py.typed` marker
 --> src/main.py:2:8
  |
2 | import untyped
  |        ^^^^^^^
info: ty infers its types from the source code of the installed package
help: Install type stubs for `untyped` if they are available
```

### Submodules

The diagnostic names the submodule rather than its parent packages. The parents are not reported
separately.

`/.venv/<path-to-site-packages>/untyped/__init__.py`:

```py
```

`/.venv/<path-to-site-packages>/untyped/child.py`:

```py
```

`/.venv/<path-to-site-packages>/untyped/nested/__init__.py`:

```py
```

`/.venv/<path-to-site-packages>/untyped/nested/grandchild.py`:

```py
```

`main.py`:

```py
import untyped as alias  # error: [untyped-import] "Module `untyped`"
import untyped.child  # error: [untyped-import] "Module `untyped.child`"
import untyped.nested.grandchild  # error: [untyped-import] "Module `untyped.nested.grandchild`"
```

### `from` imports

A `from` import is reported once, no matter how many names it imports from the package.

`/.venv/<path-to-site-packages>/untyped/__init__.py`:

```py
def first(): ...
def second(): ...
```

`/.venv/<path-to-site-packages>/untyped/child.py`:

```py
value = 1
```

`main.py`:

```py
from untyped import first  # error: [untyped-import] "Module `untyped`"
from untyped import first, second  # error: [untyped-import] "Module `untyped`"
from untyped import child  # error: [untyped-import] "Module `untyped`"
from untyped import child, first  # error: [untyped-import] "Module `untyped`"
from untyped import *  # error: [untyped-import] "Module `untyped`"
from untyped.child import value  # error: [untyped-import] "Module `untyped.child`"
```

### Single-file modules

A `py.typed` file belongs in a package directory. It has no effect next to a single-file module.

`/.venv/<path-to-site-packages>/py.typed`:

```text
```

`/.venv/<path-to-site-packages>/single_file.py`:

```py
value = 1
```

`main.py`:

```py
import single_file  # error: [untyped-import]
from single_file import value  # error: [untyped-import]
```

## Packages with type information

### `py.typed` files

A `py.typed` file covers the package that contains it and all of its subpackages.

`/.venv/<path-to-site-packages>/typed/py.typed`:

```text
```

`/.venv/<path-to-site-packages>/typed/__init__.py`:

```py
value: int = 1
```

`/.venv/<path-to-site-packages>/typed/nested/__init__.py`:

```py
```

`/.venv/<path-to-site-packages>/typed/nested/grandchild.py`:

```py
```

`main.py`:

```py
import typed  # ok
import typed.nested.grandchild  # ok
from typed import nested, value  # ok
```

The file can contain `partial`, although only stub packages need this:

`/.venv/<path-to-site-packages>/incomplete/py.typed`:

```text
partial
```

`/.venv/<path-to-site-packages>/incomplete/__init__.py`:

```py
```

`uses_incomplete.py`:

```py
import incomplete  # ok
```

### Stub packages

Stub packages don't need a `py.typed` file.

`/.venv/<path-to-site-packages>/stubbed/__init__.py`:

```py
def f(): ...
```

`/.venv/<path-to-site-packages>/stubbed-stubs/__init__.pyi`:

```pyi
def f() -> int: ...
```

`main.py`:

```py
import stubbed  # ok
from stubbed import f  # ok
```

### Stub files inside a package

A package can include stubs for only some of its modules, for example those that are compiled. An
import of a submodule depends on whether that submodule has a stub.

`/.venv/<path-to-site-packages>/compiled/__init__.py`:

```py
def f(): ...
```

`/.venv/<path-to-site-packages>/compiled/_native.pyi`:

```pyi
```

`main.py`:

```py
import compiled  # error: [untyped-import] "Module `compiled`"
import compiled._native  # ok
from compiled import _native  # ok
from compiled import _native, f  # error: [untyped-import] "Module `compiled`"
```

## Partial stub packages

### Modules missing from the stubs

ty falls back to the source code of a module that a partial stub package doesn't cover.

`/.venv/<path-to-site-packages>/partial-stubs/py.typed`:

```text
partial
```

`/.venv/<path-to-site-packages>/partial-stubs/__init__.pyi`:

```pyi
```

`/.venv/<path-to-site-packages>/partial-stubs/covered.pyi`:

```pyi
```

`/.venv/<path-to-site-packages>/partial/__init__.py`:

```py
```

`/.venv/<path-to-site-packages>/partial/covered.py`:

```py
```

`/.venv/<path-to-site-packages>/partial/missing.py`:

```py
```

`main.py`:

```py
import partial  # ok
import partial.covered  # ok
import partial.missing  # error: [untyped-import] "Module `partial.missing`"
from partial import covered, missing  # error: [untyped-import] "Module `partial.missing`"
```

### Typed package with partial stubs

The fallback has type information if the package itself contains a `py.typed` file.

`/.venv/<path-to-site-packages>/partial-stubs/py.typed`:

```text
partial
```

`/.venv/<path-to-site-packages>/partial-stubs/__init__.pyi`:

```pyi
```

`/.venv/<path-to-site-packages>/partial/py.typed`:

```text
```

`/.venv/<path-to-site-packages>/partial/__init__.py`:

```py
```

`/.venv/<path-to-site-packages>/partial/missing.py`:

```py
```

`main.py`:

```py
import partial.missing  # ok
```

## Namespace packages

### Implicit namespace packages

Different distributions can add modules to the same namespace package, and each of them has its own
`py.typed` file. The namespace package itself is therefore never reported, and a `from` import of
several modules can produce several diagnostics.

`/.venv/<path-to-site-packages>/namespace/typed/py.typed`:

```text
```

`/.venv/<path-to-site-packages>/namespace/typed/__init__.py`:

```py
```

`/.venv/<path-to-site-packages>/namespace/untyped/__init__.py`:

```py
```

`/.venv/<path-to-site-packages>/namespace/single_file.py`:

```py
```

`main.py`:

```py
import namespace  # ok
import namespace.typed  # ok
import namespace.untyped  # error: [untyped-import] "Module `namespace.untyped`"
from namespace import typed  # ok

from namespace import (
    typed,
    untyped,  # error: [untyped-import] "Module `namespace.untyped`"
    single_file,  # error: [untyped-import] "Module `namespace.single_file`"
)
```

### Legacy namespace packages

The same applies to namespace packages that have an `__init__.py` file.

`/.venv/<path-to-site-packages>/namespace/__init__.py`:

```py
__path__ = __import__("pkgutil").extend_path(__path__, __name__)
```

`/.venv/<path-to-site-packages>/namespace/typed/py.typed`:

```text
```

`/.venv/<path-to-site-packages>/namespace/typed/__init__.py`:

```py
```

`/.venv/<path-to-site-packages>/namespace/untyped/__init__.py`:

```py
```

`main.py`:

```py
import namespace  # ok
import namespace.untyped  # error: [untyped-import] "Module `namespace.untyped`"
from namespace import typed, untyped  # error: [untyped-import] "Module `namespace.untyped`"
```

## Other modules

Only modules in `site-packages` are considered third-party. Standard-library and first-party
modules, extra search paths and editable installs are not reported.

```toml
[environment]
python = "/.venv"
extra-paths = ["/extra"]

[rules]
untyped-import = "warn"
```

`first_party_module.py`:

```py
```

`/extra/extra_module.py`:

```py
```

`/editable/editable_module.py`:

```py
```

`/.venv/<path-to-site-packages>/editable.pth`:

```pth
/editable
```

`/.venv/<path-to-site-packages>/installed_module.py`:

```py
```

`main.py`:

```py
import json  # ok
import first_party_module  # ok
import extra_module  # ok
import editable_module  # ok
import installed_module  # error: [untyped-import]
```

## Conditional imports

Imports in `TYPE_CHECKING` blocks and stub files are reported even though they don't run, because
they still provide types. Unreachable imports are not reported.

`/.venv/<path-to-site-packages>/untyped/__init__.py`:

```py
class C: ...
```

`main.py`:

```py
import sys
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from untyped import C  # error: [untyped-import]

if sys.version_info < (3, 0):
    from untyped import C  # ok
```

`stub.pyi`:

```pyi
from untyped import C  # error: [untyped-import]
```

## Imports replaced with `Any`

ty ignores the type information of modules that match `replace-imports-with-any`, so it doesn't
matter whether they have any.

```toml
[environment]
python = "/.venv"

[analysis]
replace-imports-with-any = ["replaced", "untyped.replaced"]

[rules]
untyped-import = "warn"
```

`/.venv/<path-to-site-packages>/replaced.py`:

```py
value = 1
```

`/.venv/<path-to-site-packages>/untyped/__init__.py`:

```py
value = 1
```

`/.venv/<path-to-site-packages>/untyped/replaced.py`:

```py
```

`main.py`:

```py
import replaced  # ok
from replaced import value  # ok
import untyped.replaced  # ok
from untyped import replaced  # ok
from untyped import replaced, value  # error: [untyped-import] "Module `untyped`"
```
