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

### Circular re-exports

An import can lead back to the symbol that it binds. The other modules run before the import is
complete, so they see the previous value of the symbol. If it has none, they import the submodule of
that name. The parent package always runs first, so its `config` takes precedence over the one in
`package.user`.

`main.py`:

```py
from package import function, submodule

# TODO: should be `def function() -> int`
reveal_type(function)  # revealed: Divergent
# TODO: should be `<module 'package.submodule'>`
reveal_type(submodule)  # revealed: Divergent
```

`package/__init__.py`:

```py
from . import config
from .implementation import function
from .reexport import *
from .user import renamed as submodule

# error: [possibly-missing-import]
from .conditional import function
```

`package/implementation.py`:

```py
def function() -> int:
    return 1
```

`package/reexport.py`:

```py
from .user import config, function
```

`package/user/__init__.py`:

```py
from package import config, function, submodule as renamed

# TODO: should be `<module 'package.config'>`
reveal_type(config)  # revealed: Divergent
# TODO: should be `def function() -> int`
reveal_type(function)  # revealed: Divergent
# TODO: should be `<module 'package.submodule'>`
reveal_type(renamed)  # revealed: Divergent
```

`package/conditional.py`:

```py
def coinflip() -> bool:
    return True

if coinflip():
    from package import function
```

`package/config.py`:

```py
```

`package/submodule.py`:

```py
```

`package/user/config.py`:

```py
```

If two modules import a name from each other, its value depends on the module that is imported
first. Each module keeps its own value, whichever of them is checked first.

`a/__init__.py`:

```py
x = 1

from b import submodule, x

# TODO: should be `Literal[1]`
reveal_type(x)  # revealed: Divergent
# TODO: should be `<module 'a.submodule'>`
reveal_type(submodule)  # revealed: Divergent
```

`b/__init__.py`:

```py
x = "b"

from a import submodule, x

# TODO: should be `Literal["b"]`
reveal_type(x)  # revealed: Divergent
# TODO: should be `<module 'b.submodule'>`
reveal_type(submodule)  # revealed: Divergent
```

`a/submodule.py`:

```py
```

`b/submodule.py`:

```py
```

The previous value is ignored if the import can also lead to another definition.

`fallback/__init__.py`:

```py
from .implementation import value
from .user import value

# TODO: should be `int | str`
reveal_type(value)  # revealed: str
```

`fallback/implementation.py`:

```py
value: int = 1
```

`fallback/user.py`:

```py
def default() -> str:
    return ""

try:
    from fallback import value
except ImportError:
    value = default()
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

A cycle between other modules doesn't lead back to the symbol that the import binds, so its previous
value doesn't matter.

`other.py`:

```py
y = 1

from first import y

reveal_type(y)  # revealed: Divergent
```

`first.py`:

```py
from second import y
```

`second.py`:

```py
from first import y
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
