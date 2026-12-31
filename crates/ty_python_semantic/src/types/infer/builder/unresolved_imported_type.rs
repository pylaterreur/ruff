//! Detects types that are unknown because an import could not be resolved.
//!
//! ty infers `Unknown` for a name bound by an unresolved import. The type does not record its
//! cause, and other errors produce the same type. For a name with an unknown value, we therefore
//! follow its definitions, through re-exports and assignments, to look for such an import.

use std::cmp::Ordering;

use ruff_db::diagnostic::{Annotation, Span};
use ruff_db::parsed::{ParsedModuleRef, parsed_module};
use ruff_python_ast as ast;
use ruff_python_ast::helpers::is_dotted_name;
use ruff_python_ast::name::UnqualifiedName;
use ty_module_resolver::resolve_module_for_import_from;
use ty_python_core::definition::{Definition, DefinitionKind};
use ty_python_core::place::PlaceExpr;
use ty_python_core::scope::ScopeId;
use ty_python_core::{ProgramFile, place_table, semantic_index};

use crate::diagnostic::LintEnabled;
use crate::place::definitions::{DefinitionResolution, definitions_for_module_global};
use crate::place::{Place, Provenance};
use crate::place_load::{PlaceLoadMode, PlaceLoadResolver};
use crate::types::context::InferContext;
use crate::types::diagnostic::UNRESOLVED_IMPORTED_TYPE;
use crate::types::infer::legacy_type_alias::type_expression_assignment;
use crate::types::infer::{infer_legacy_type_alias, legacy_type_alias_parameters};
use crate::types::{Type, binding_type, definition_expression_type};
use crate::{Db, ProgramEnvironment};

use super::imports::format_import_from_module;
use super::{DeferredExpressionState, TypeInferenceBuilder};

impl<'db> TypeInferenceBuilder<'db, '_> {
    /// Reports an expression used as a type if it is unknown because of an unresolved import.
    ///
    /// `ty` is the expression's value type. `definition` is its definition if it has only one.
    ///
    /// A type alias defined in the same file is not reported where it is used, because the names
    /// on its right-hand side are reported instead.
    pub(super) fn check_unresolved_imported_type(
        &self,
        expression: &ast::Expr,
        ty: Type<'db>,
        definition: Option<Definition<'db>>,
    ) {
        let db = self.db();
        if !includes_unknown(db, ty) {
            return;
        }
        let Some(lint) = self.context.enabled_lint(&UNRESOLVED_IMPORTED_TYPE) else {
            return;
        };
        let alias = definition
            .and_then(|definition| type_expression_assignment(db, definition)?.alias)
            .map(|alias| alias.definition);
        let ty = match alias {
            Some(alias) if alias.program_file(db) == self.program_file() => return,
            // The value of `str | Thing` is unknown, but it denotes the type `str | Unknown`.
            Some(alias) => {
                let parameters = legacy_type_alias_parameters(db, alias);
                infer_legacy_type_alias(db, alias, parameters)
                    .ty
                    .unwrap_or_else(|error| error.fallback_type)
            }
            None => ty,
        };
        let evaluation = Evaluation {
            db,
            scope: self.scope(),
            deferred_state: self.deferred_state,
            expression_type: &|expression| self.expression_type(expression),
        };
        if let Some((name, import)) = evaluation.find_unresolved_name(expression) {
            report_unresolved_imported_type(&self.context, lint, "Type", name, ty, import);
        }
    }
}

/// Reports a base of the class defined by `class` if it is unknown because of an unresolved import.
pub(super) fn check_unresolved_imported_base<'db>(
    context: &InferContext<'db, '_>,
    class: Definition<'db>,
    base: &ast::Expr,
    ty: Type<'db>,
) {
    let db = context.db();
    if includes_unknown(db, ty)
        && let Some(lint) = context.enabled_lint(&UNRESOLVED_IMPORTED_TYPE)
        && let Some((name, import)) = find_unresolved_name_in_definition(db, class, base)
    {
        report_unresolved_imported_type(context, lint, "Base class", name, ty, import);
    }
}

fn report_unresolved_imported_type<'db>(
    context: &InferContext<'db, '_>,
    lint: LintEnabled,
    subject: &str,
    name: &ast::Expr,
    ty: Type<'db>,
    import: Definition<'db>,
) {
    let Some(dotted_name) = UnqualifiedName::from_expr(name) else {
        return;
    };
    let Some(builder) = context.report_enabled_lint(lint, name) else {
        return;
    };

    let db = context.db();
    let module = parsed_module(db, import.python_file(db)).load(db);
    let cause = describe_unresolved_import(db, import, &module);
    let unknown = if ty.is_union() {
        "partially unknown"
    } else {
        "unknown"
    };

    let mut diagnostic = builder.into_diagnostic(format_args!(
        "{subject} `{dotted_name}` is {unknown} because {cause}"
    ));
    diagnostic.annotate(
        Annotation::secondary(Span::from(import.focus_range(db, &module)))
            .message("Unresolved import"),
    );
}

/// Describes why an import returned by [`unresolved_import`] cannot be resolved.
fn describe_unresolved_import<'db>(
    db: &'db dyn Db,
    import: Definition<'db>,
    module: &ParsedModuleRef,
) -> String {
    let statement = match import.kind(db) {
        DefinitionKind::Import(import) => {
            return format!("module `{}` cannot be resolved", import.alias(module).name);
        }
        DefinitionKind::ImportFrom(import_from) => {
            let importing_file = import.program_file(db).as_importing_file(db);
            let statement = import_from.import(module);
            if let Some(imported) = resolve_module_for_import_from(db, importing_file, statement) {
                return format!(
                    "module `{}` has no member `{}`",
                    imported.name(db),
                    import_from.alias(module).name
                );
            }
            statement
        }
        DefinitionKind::ImportFromSubmodule(import_from) => import_from.import(module),
        _ => return "an import cannot be resolved".to_string(),
    };
    format!(
        "module `{}` cannot be resolved",
        format_import_from_module(statement.level, statement.module.as_deref())
    )
}

/// Returns whether `ty` is `Unknown`, or a union or intersection that includes it.
fn includes_unknown<'db>(db: &'db dyn Db, ty: Type<'db>) -> bool {
    match ty {
        Type::Union(union) => union
            .elements(db)
            .iter()
            .any(|element| includes_unknown(db, *element)),
        Type::Intersection(intersection) => intersection
            .positive(db)
            .iter()
            .any(|element| includes_unknown(db, *element)),
        _ => ty.is_unknown(),
    }
}

/// Returns the unresolved import that makes the value bound by `definition` unknown, if any.
///
/// For example, `make_base` in `compat.py` is the unresolved import behind `Base` in `models.py`:
///
/// ```python
/// # compat.py
/// from missing import make_base
/// Base = make_base()
///
/// # models.py
/// from compat import Base
/// ```
///
/// This query keeps callers from depending on the syntax tree of the file containing `definition`.
#[salsa::tracked(
    returns(copy),
    cycle_initial = |_, _, _, _| None,
    heap_size = ruff_memory_usage::heap_size
)]
fn unresolved_import<'db>(db: &'db dyn Db, definition: Definition<'db>) -> Option<Definition<'db>> {
    if !includes_unknown(db, binding_type(db, definition)) {
        return None;
    }

    let file = definition.program_file(db);
    let module = parsed_module(db, definition.python_file(db)).load(db);
    let (statement, name) = match definition.kind(db) {
        // These definitions bind a module, which is only unknown if it cannot be resolved.
        DefinitionKind::Import(_) | DefinitionKind::ImportFromSubmodule(_) => {
            return Some(definition);
        }
        DefinitionKind::ImportFrom(import) => {
            (import.import(&module), &import.alias(&module).name.id)
        }
        DefinitionKind::StarImport(import) => (
            import.import(&module),
            place_table(db, definition.scope(db))
                .symbol(import.symbol_id())
                .name(),
        ),
        DefinitionKind::Assignment(assignment) if assignment.unpack().is_none() => {
            let value = assignment.value(&module);
            return find_unresolved_name_in_definition(db, definition, value)
                .map(|(_, import)| import);
        }
        DefinitionKind::NestedBindings(nested) => {
            return nested
                .visible_binding_sources(db, semantic_index(db, file), definition.file_scope(db))
                .filter_map(|bindings| {
                    first_unresolved_import(db, &DefinitionResolution::from_bindings(db, bindings))
                })
                .min_by(|left, right| compare_imports(db, *left, *right));
        }
        _ => return None,
    };

    let Some(imported_module) =
        resolve_module_for_import_from(db, file.as_importing_file(db), statement)
    else {
        return Some(definition);
    };
    let env = ProgramEnvironment::from_definition(definition);
    let imported_module = Type::module_literal(db, file, imported_module);
    match imported_module.member(db, &env, name).place {
        Place::Undefined => Some(definition),
        // In a package's `__init__.py`, `from . import name` finds its own binding if the package
        // has no such member.
        Place::Defined(member) if member.provenance.definition() == Some(definition) => {
            Some(definition)
        }
        Place::Defined(_) => unresolved_import_for_member(db, &env, imported_module, name),
    }
}

/// Finds a name that makes the value of `expression` unknown because of an unresolved import.
///
/// `expression` must be evaluated as part of `definition`, such as the value of an assignment or
/// the base of a class.
fn find_unresolved_name_in_definition<'db, 'ast>(
    db: &'db dyn Db,
    definition: Definition<'db>,
    expression: &'ast ast::Expr,
) -> Option<(&'ast ast::Expr, Definition<'db>)> {
    let file = definition.program_file(db);
    let scope = semantic_index(db, file).expression_scope_id(expression);
    let evaluation = Evaluation {
        db,
        scope: scope.to_scope_id(db, file),
        deferred_state: file.file(db).is_stub(db).into(),
        expression_type: &|expression| definition_expression_type(db, definition, expression),
    };
    evaluation.find_unresolved_name(expression)
}

/// Describes where and when an expression is evaluated.
struct Evaluation<'a, 'db> {
    db: &'db dyn Db,
    scope: ScopeId<'db>,
    deferred_state: DeferredExpressionState,
    expression_type: &'a dyn Fn(&ast::Expr) -> Type<'db>,
}

impl<'db> Evaluation<'_, 'db> {
    /// Finds a name that makes the value of `expression` unknown because of an unresolved import.
    ///
    /// Returns the name, which can be dotted, and the import. For example, this returns
    /// `orm.make_base` for `orm.make_base(cls=Base)` if `orm` cannot be resolved.
    fn find_unresolved_name<'ast>(
        &self,
        expression: &'ast ast::Expr,
    ) -> Option<(&'ast ast::Expr, Definition<'db>)> {
        if is_dotted_name(expression) {
            return Some((expression, self.unresolved_import(expression)?));
        }
        match expression {
            ast::Expr::Attribute(attribute) => self.find_unresolved_name(&attribute.value),
            ast::Expr::Subscript(subscript) => self.find_unresolved_name(&subscript.value),
            ast::Expr::Call(call) => self.find_unresolved_name(&call.func),
            ast::Expr::BinOp(binary) => self.first_unresolved_name([&binary.left, &binary.right]),
            ast::Expr::If(conditional) => {
                self.first_unresolved_name([&conditional.body, &conditional.orelse])
            }
            _ => None,
        }
    }

    fn first_unresolved_name<'ast>(
        &self,
        alternatives: [&'ast ast::Expr; 2],
    ) -> Option<(&'ast ast::Expr, Definition<'db>)> {
        alternatives
            .into_iter()
            .filter_map(|expression| self.find_unresolved_name(expression))
            .min_by(|(_, left), (_, right)| compare_imports(self.db, *left, *right))
    }

    /// Returns the unresolved import that makes the value of a dotted name unknown, if any.
    fn unresolved_import(&self, name: &ast::Expr) -> Option<Definition<'db>> {
        let db = self.db;
        let env = ProgramEnvironment::from_scope(self.scope);
        match name {
            ast::Expr::Name(name) if name.ctx.is_load() => {
                let index = semantic_index(db, self.scope.program_file(db));
                let place_expr = PlaceExpr::from_expr_name(name);
                let mode = match self.deferred_state {
                    DeferredExpressionState::None => {
                        PlaceLoadMode::AtExpression(ast::ExprRef::Name(name))
                    }
                    DeferredExpressionState::Deferred => PlaceLoadMode::Deferred,
                    DeferredExpressionState::InStringAnnotation(_) => {
                        PlaceLoadMode::StringAnnotation
                    }
                };
                let resolver =
                    PlaceLoadResolver::new(db, &env, index, self.scope, &place_expr, mode, None);
                first_unresolved_import(db, &DefinitionResolution::from_resolver(db, resolver))
            }
            ast::Expr::Attribute(attribute) => {
                self.unresolved_import(&attribute.value).or_else(|| {
                    let receiver = (self.expression_type)(&attribute.value);
                    unresolved_import_for_member(db, &env, receiver, &attribute.attr)
                })
            }
            _ => None,
        }
    }
}

/// Returns the unresolved import that makes the value of an attribute unknown, if any.
fn unresolved_import_for_member<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    receiver: Type<'db>,
    name: &str,
) -> Option<Definition<'db>> {
    let Place::Defined(member) = receiver.member(db, env, name).place else {
        return None;
    };
    match member.provenance {
        Provenance::SingleDefinition(definition) => unresolved_import(db, definition),
        Provenance::MultipleDefinitions if let Type::ModuleLiteral(module) = receiver => {
            let file = ProgramFile::new(db, module.module(db).file(db)?, env.program(db));
            first_unresolved_import(db, &definitions_for_module_global(db, file, name)?)
        }
        Provenance::MultipleDefinitions | Provenance::Unknown => None,
    }
}

fn first_unresolved_import<'db>(
    db: &'db dyn Db,
    resolution: &DefinitionResolution<'db>,
) -> Option<Definition<'db>> {
    resolution
        .definitions()
        .iter()
        .filter_map(|definition| unresolved_import(db, *definition))
        .min_by(|left, right| compare_imports(db, *left, *right))
}

/// Compares unresolved imports by path and position.
///
/// If modules import each other, the order in which [`unresolved_import`] finds these imports
/// depends on which module is checked first. The smallest one doesn't.
fn compare_imports<'db>(
    db: &'db dyn Db,
    left: Definition<'db>,
    right: Definition<'db>,
) -> Ordering {
    if left == right {
        return Ordering::Equal;
    }
    let position = |import: Definition<'db>| {
        let module = parsed_module(db, import.python_file(db)).load(db);
        (
            import.file(db).path(db).as_str(),
            import.kind(db).target_range(&module).start(),
        )
    };
    position(left).cmp(&position(right))
}
