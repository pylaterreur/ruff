## Cyclic imports

### Regression tests

#### Issue 261

See: <https://github.com/astral-sh/ty/issues/261>

`main.py`:

```py
from foo import bar

reveal_type(bar)  # revealed: <module 'foo.bar'>
```

`foo/__init__.py`:

```py
from foo import bar

__all__ = ["bar"]
```

`foo/bar/__init__.py`:

```py
# empty
```

#### Issue 113

See: <https://github.com/astral-sh/ty/issues/113>

`main.py`:

```py
from pkg.sub import A

# TODO: This should be `<class 'A'>`
reveal_type(A)  # revealed: Divergent
```

`pkg/outer.py`:

```py
class A: ...
```

`pkg/sub/__init__.py`:

```py
from ..outer import *
from .inner import *
```

`pkg/sub/inner.py`:

```py
from pkg.sub import A
```

### Actual cycle

The following example fails at runtime. Ideally, we would emit a diagnostic here. For now, we only
make sure that this does not lead to a module resolution cycle.

`main.py`:

```py
from module import x

reveal_type(x)  # revealed: Unknown
```

`module.py`:

```py
# error: [missing-module-member]
from module import x
```

### Self-referential `from` import in a nested scope

A `from <self> import <name>` inside a function body should resolve the name from the module's
global scope without triggering a cycle.

See: <https://github.com/astral-sh/ty/issues/2596>

`main.py`:

```py
def foo() -> int:
    return 0

def bar() -> int:
    from main import foo

    return foo()
```

### Self-referential `from` import in the global scope

A module can also import a name from itself in its global scope. The import reads the value that the
name has at that point.

`module.py`:

```py
def coinflip() -> bool:
    return True

class A: ...

x = 1

# TODO: should not be errors
# error: [missing-module-member]
# error: [missing-module-member]
from module import A, x

# TODO: should be `<class 'A'>`
reveal_type(A)  # revealed: Unknown
# TODO: should be `Literal[1]`
reveal_type(x)  # revealed: Unknown

x = "a"

# TODO: should not be an error
# error: [missing-module-member]
from module import x

# TODO: should be `Literal["a"]`
reveal_type(x)  # revealed: Unknown

if coinflip():
    y = 1

# TODO: should be a `possibly-missing-import` error
# error: [missing-module-member]
from module import y

# TODO: this works at runtime, but looking up the public type of `A` can lead to a cycle if the
# value of `x` is assigned to `A` later.
# error: [missing-module-member]
from module import A as x

reveal_type(x)  # revealed: Unknown

del A

# error: [missing-module-member]
from module import A
```

A name that is already bound takes precedence over a submodule of the same name.

`package/__init__.py`:

```py
from .implementation import coinflip, helper, name

# TODO: should not be an error
# error: [missing-module-member]
from . import helper, name

# TODO: should be `def helper() -> int`
reveal_type(helper)  # revealed: <module 'package.helper'>
# TODO: should be `str`
reveal_type(name)  # revealed: Unknown

if coinflip():
    from .implementation import possibly_bound

from . import possibly_bound

# TODO: should be `str | <module 'package.possibly_bound'>`
reveal_type(possibly_bound)  # revealed: <module 'package.possibly_bound'>
```

`package/implementation.py`:

```py
name: str = "implementation"
possibly_bound: str = "implementation"

def coinflip() -> bool:
    return True

def helper() -> int:
    return 1
```

`package/helper.py`:

```py
```

`package/possibly_bound.py`:

```py
```

Typeshed's `os/__init__.pyi` imports a submodule under a different name first.

`renamed/__init__.py`:

```py
from . import submodule as _submodule

submodule = _submodule
reveal_type(submodule)  # revealed: <module 'renamed.submodule'>
```

`renamed/submodule.py`:

```py
```

### Normal self-referential import

Some modules like `sys` in typeshed import themselves. Here, we make sure that this does not lead to
cycles or unresolved imports.

`module/__init__.py`:

```py
import module  # self-referential import

from module.sub import x
```

`module/sub.py`:

```py
x: int = 1
```

`main.py`:

```py
from module import x

reveal_type(x)  # revealed: int
```

### Attribute assignment through a circular re-export

A class imported through a circular re-export is the same class as the original definition. Its
instances can be assigned to attributes annotated with that class, including optional attributes.

`models.py`:

```py
class Item: ...

from reexport import Item

class Container:
    item: Item | None

def set_item(container: Container):
    container.item = Item()
```

`reexport.py`:

```py
from models import Item
```
