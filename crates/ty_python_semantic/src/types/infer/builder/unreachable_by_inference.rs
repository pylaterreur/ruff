//! Report code that is unreachable because of the types ty infers.
//!
//! A single test can make several blocks unreachable. In this example, `isinstance(value, str)` is
//! always true when it is evaluated, so neither the `else` branch nor the last statement can run:
//!
//! ```python
//! def describe(value: int | str) -> str:
//!     if isinstance(value, int):
//!         return "integer"
//!     elif isinstance(value, str):
//!         return "string"
//!     else:
//!         print("unexpected value")
//!     return "unknown"
//! ```
//!
//! We call the blocks that are unreachable for the same reason a region, and only report the first
//! statement of each region.

use ruff_db::parsed::parsed_module;
use ruff_db::source::source_text;
use ruff_python_ast::name::Name;
use ruff_python_ast::statement_visitor::{StatementVisitor, walk_stmt};
use ruff_python_ast::visitor::source_order::{SourceOrderVisitor, walk_expr};
use ruff_python_ast::{self as ast, AnyNodeRef, find_node::covering_node, helpers::any_over_expr};
use ruff_text_size::{Ranged, TextRange};
use rustc_hash::{FxHashMap, FxHashSet};
use smallvec::SmallVec;
use ty_python_core::definition::{Definition, DefinitionKind};
use ty_python_core::expression::{Expression, ExpressionContext};
use ty_python_core::place::PlaceExpr;
use ty_python_core::predicate::{PredicateNode, ScopedPredicateId};
use ty_python_core::scope::ScopeId;
use ty_python_core::symbol::ScopedSymbolId;
use ty_python_core::{Truthiness, place_table, receiver_attribute_places, semantic_index};

use super::TypeInferenceBuilder;
use super::suspicious_conditions::{
    SuiteExitKind, first_nontrivial_statement, is_special_cased_condition_expression,
    suite_ends_with_exit,
};
use crate::Db;
use crate::diagnostic::LintEnabled;
use crate::place_load::{PlaceLoadMode, PlaceLoadResolver, PlaceLoadSourceKind};
use crate::reachability::{evaluate_reachability_with_cache, unreachability_cause};
use crate::types::definition_resolution::{
    ResolvedDefinition, definitions_for_attribute, find_symbol_in_scope,
};
use crate::types::diagnostic::UNREACHABLE_BY_INFERENCE;
use crate::types::infer::infer_function_default_types;
use crate::types::{CallableType, Type, UnionType, binding_type, definition_expression_type};
use crate::{Program, ProgramEnvironment};

impl<'db> TypeInferenceBuilder<'db, '_> {
    /// Report the unreachable regions in the body of a scope.
    ///
    /// All types in the body must already be inferred.
    pub(super) fn check_scope_for_unreachable_code(&self, body: &[ast::Stmt]) {
        if let Some(lint) = self.context.enabled_lint(&UNREACHABLE_BY_INFERENCE)
            && !self.context.in_stub()
        {
            UnreachableCodeChecker {
                builder: self,
                lint,
                origin: None,
                reported: FxHashSet::default(),
                undetermined: FxHashMap::default(),
            }
            .visit_body(body);
        }
    }

    /// Whether `statement` is reachable from the start of its scope.
    fn is_statement_reachable(&self, statement: &ast::Stmt) -> bool {
        let db = self.db();
        let use_def = self.index.use_def_map(db, self.scope().file_scope_id(db));
        use_def
            .reachability_constraints_for(statement.range())
            .all(|constraint| {
                evaluate_reachability_with_cache(
                    db,
                    Some(self.reachability_cache()),
                    use_def.reachability_constraints(),
                    use_def.predicates(),
                    constraint,
                )
                .may_be_true()
            })
    }

    /// Whether `suite`, which is unreachable, appears to be unreachable on purpose.
    fn is_deliberately_unreachable(&self, suite: &[ast::Stmt]) -> bool {
        // An unreachable `yield` can turn a function into a generator function.
        if let [ast::Stmt::Expr(statement)] = suite
            && statement.value.is_yield_expr()
            && self
                .index
                .yield_expressions(self.scope().file_scope_id(self.db()))
                .len()
                == 1
        {
            return true;
        }
        suite_ends_with_exit(self, suite, SuiteExitKind::DefensiveInUnreachableCode)
    }

    /// Whether to assume that `predicate` could have another outcome.
    ///
    /// This applies to predicates that depend on an untrusted value, and to conditions that another
    /// rule reports.
    fn is_undetermined(&self, predicate: ScopedPredicateId) -> bool {
        let db = self.db();
        let env = self.program_environment();
        let node = |expression: Expression<'db>| expression.node_ref(db).node(self.module());
        let is_condition_undetermined = |condition| {
            self.trusted_truthiness(condition).is_ambiguous()
                || self.is_outcome_reported_as_redundant(condition)
        };
        let predicates = self
            .index
            .use_def_map(db, self.scope().file_scope_id(db))
            .predicates();
        match predicates[predicate].node {
            PredicateNode::Expression(test) => is_condition_undetermined(node(test)),
            PredicateNode::WhileConditionOnEntry(entry) => {
                is_condition_undetermined(node(entry.expression(db)))
            }
            PredicateNode::Pattern(pattern) => {
                // A case can also be unreachable because the guard of a previous case is always
                // true.
                let mut previous_guards =
                    std::iter::successors(pattern.previous_predicate(db), |p| {
                        p.previous_predicate(db)
                    })
                    .filter_map(|p| p.guard(db))
                    .map(node);
                self.depends_on_untrusted_value(node(pattern.subject(db)))
                    || previous_guards.any(|guard| {
                        self.expression_truthiness(guard, ExpressionContext::Condition)
                            .is_always_true()
                            && is_condition_undetermined(guard)
                    })
            }
            PredicateNode::IsNonEmptyIterable(iterable) => {
                self.depends_on_untrusted_value(node(iterable))
            }
            PredicateNode::ContextManagerSuppresses {
                expression,
                is_async,
            } => {
                // ty assumes that a context manager doesn't suppress exceptions if `__exit__`
                // returns `bool | None`, but it can return `True`.
                let method = if is_async { "__aexit__" } else { "__exit__" };
                !self
                    .expression_type(node(expression))
                    .member(db, env, method)
                    .ignore_possibly_undefined()
                    .is_some_and(|exit| {
                        self.all_results(exit, is_async, |ty| ty.bool(db, env).is_always_false())
                    })
            }
            PredicateNode::FlowAlternative(_)
            | PredicateNode::IsNonTerminalCall(_)
            | PredicateNode::StarImportPlaceholder(_)
            | PredicateNode::SubjectElementPattern(_) => false,
        }
    }

    /// The truthiness of `condition`, assuming that literal operands, operands that depend on an
    /// untrusted value, and comparisons that another rule reports can be both true and false.
    fn trusted_truthiness(&self, condition: &ast::Expr) -> Truthiness {
        match condition {
            ast::Expr::BoolOp(ast::ExprBoolOp { op, values, .. }) => {
                values
                    .iter()
                    .fold(Truthiness::from(op.is_and()), |result, value| match op {
                        ast::BoolOp::And => result.and_then(|| self.trusted_truthiness(value)),
                        ast::BoolOp::Or => result.or_else(|| self.trusted_truthiness(value)),
                    })
            }
            ast::Expr::UnaryOp(ast::ExprUnaryOp {
                op: ast::UnaryOp::Not,
                operand,
                ..
            }) => self.trusted_truthiness(operand).negate(),
            // A literal operand, as in `verbose and False`, is almost certainly deliberate.
            ast::Expr::BooleanLiteral(_)
            | ast::Expr::NoneLiteral(_)
            | ast::Expr::NumberLiteral(_) => Truthiness::Ambiguous,
            ast::Expr::Compare(compare) if self.reports_non_overlapping_comparison(compare) => {
                Truthiness::Ambiguous
            }
            _ if self.depends_on_untrusted_value(condition) => Truthiness::Ambiguous,
            _ => self.expression_truthiness(condition, ExpressionContext::Condition),
        }
    }

    /// Whether `test` has an operand that can easily have another value than the one ty infers.
    ///
    /// An operand can depend on the Python version or the platform. ty also knows the exact value of
    /// a variable or an attribute after an assignment or a comparison. It does not know that a call
    /// can change an attribute, for example:
    ///
    /// ```python
    /// def drain(self) -> None:
    ///     self.done = False
    ///     self.read()  # Can set `self.done` to `True`
    ///     if self.done:
    ///         self.close()
    /// ```
    fn depends_on_untrusted_value(&self, test: &ast::Expr) -> bool {
        let db = self.db();
        let env = self.program_environment();
        let scope = self.scope().file_scope_id(db);
        let mut is_object = false;
        any_over_expr(test, |operand| {
            // The object of an attribute or a subscript is visited right after it.
            let is_object = std::mem::replace(
                &mut is_object,
                operand.is_attribute_expr() || operand.is_subscript_expr(),
            );
            if is_special_cased_condition_expression(db, self.program_file(), operand, |operand| {
                self.expression_type(operand)
            }) {
                return true;
            }
            if self.index.try_expression_scope_id(operand) != Some(scope) {
                return false;
            }
            let Some(ty) = self.try_expression_type(operand) else {
                return false;
            };
            match operand {
                // Names are inferred as `Never` in operands that ty considers unreachable, such as
                // the second one in `sys.platform == "win32" and path is None`.
                ast::Expr::Name(_) | ast::Expr::Attribute(_) | ast::Expr::Subscript(_)
                    if ty.is_never() =>
                {
                    true
                }
                ast::Expr::Name(name) => {
                    name.ctx.is_load()
                        && (self.has_untrusted_definition(name)
                            || self.is_exact_value(ty) && !self.is_narrowed_by_test(name, ty))
                }
                ast::Expr::Attribute(attribute) => {
                    let object = self.expression_type(&attribute.value);
                    let is_enum_member = object.is_class_literal() && ty.is_enum_literal();
                    let is_enum_member_attribute = object.is_enum_literal();
                    self.is_exact_value(ty) && !is_enum_member && !is_enum_member_attribute
                        || !is_object && self.is_narrowed_by_earlier_statement(operand)
                        || attribute_has_untrusted_definition(
                            db,
                            env.program(db),
                            object,
                            attribute.attr.id.clone(),
                        )
                }
                ast::Expr::Subscript(_) => {
                    self.is_exact_value(ty)
                        || !is_object && self.is_narrowed_by_earlier_statement(operand)
                }
                // The type can be that of the default in a call like `options.get("debug", False)`.
                ast::Expr::Call(call) => {
                    self.is_exact_value(ty)
                        && call
                            .arguments
                            .iter_source_order()
                            .any(|argument| self.try_expression_type(argument.value()) == Some(ty))
                }
                // Subclasses can override the method in `type(self).run is not Base.run`.
                ast::Expr::Compare(ast::ExprCompare { operands, .. }) => {
                    let types = || operands.iter().map(|operand| self.expression_type(operand));
                    types().any(|ty| matches!(ty, Type::FunctionLiteral(_) | Type::BoundMethod(_)))
                        && types().all(|ty| {
                            ty.is_assignable_to(db, env, Type::Callable(CallableType::top(db)))
                        })
                }
                _ => false,
            }
        })
    }

    /// Whether ty only knows the type of `expression` because of an earlier statement.
    ///
    /// `expression` is an attribute or a subscript. ty assumes that a call doesn't change its value:
    ///
    /// ```python
    /// def read(self) -> None:
    ///     if self.connection is None:
    ///         return
    ///     self.close()  # Can set `self.connection` to `None`
    ///     if self.connection is None:
    ///         print("closed")
    /// ```
    fn is_narrowed_by_earlier_statement(&self, expression: &ast::Expr) -> bool {
        let Some(place) = PlaceExpr::try_from_expr(expression) else {
            return false;
        };
        if !self.is_narrowed(expression) {
            return false;
        }
        // Previous tests in the same statement, such as those in an `elif` chain, also narrow it.
        let mut first_use = FirstUse {
            place,
            expression: None,
        };
        if let Some(statement) = covering_node(self.module().syntax().into(), expression.range())
            .ancestors()
            .find(|node| node.is_statement())
        {
            statement.visit_source_order(&mut first_use);
        }
        first_use
            .expression
            .is_none_or(|expression| self.is_narrowed(expression))
    }

    /// Whether `place` has a more precise type than other uses of the same attribute or item.
    fn is_narrowed(&self, place: &ast::Expr) -> bool {
        let db = self.db();
        let env = self.program_environment();
        let Some(ty) = self.try_expression_type(place) else {
            return false;
        };
        let general_type = match place {
            ast::Expr::Attribute(attribute) => self
                .expression_type(&attribute.value)
                .member(db, env, &attribute.attr)
                .ignore_possibly_undefined(),
            ast::Expr::Subscript(subscript) => self
                .expression_type(&subscript.value)
                .subscript(
                    db,
                    env,
                    self.expression_type(&subscript.slice),
                    ast::ExprContext::Load,
                )
                .ok(),
            _ => None,
        };
        general_type.is_some_and(|general_type| !ty.is_equivalent_to(db, env, general_type))
    }

    /// Whether the variable `name` has a definition that [`is_untrusted_definition`] selects.
    fn has_untrusted_definition(&self, name: &ast::ExprName) -> bool {
        let db = self.db();
        self.index
            .visible_ancestor_scopes(self.scope().file_scope_id(db))
            .find_map(|(scope, _)| {
                let symbol = self.index.place_table(scope).symbol_id(&name.id)?;
                symbol_has_untrusted_definition(db, self.index.scope_id(scope), symbol)
            })
            .unwrap_or(false)
    }

    /// Whether `ty` only contains `None`, the empty tuple, and literals that don't come from an
    /// explicit `Literal` annotation.
    fn is_exact_value(&self, ty: Type<'db>) -> bool {
        let db = self.db();
        match ty {
            Type::LiteralValue(literal) => literal.is_promotable(),
            Type::Union(union) => union
                .elements(db)
                .iter()
                .all(|element| self.is_exact_value(*element)),
            _ => ty.is_none(db) || ty == Type::empty_tuple(db, self.program_environment()),
        }
    }

    /// Whether tests in this scope narrowed the type of the variable `name` to `ty`.
    ///
    /// This is not the case if `ty` is the type of the assigned value, or if a call can change the
    /// variable because it is also bound in another scope.
    fn is_narrowed_by_test(&self, name: &ast::ExprName, ty: Type<'db>) -> bool {
        let db = self.db();
        let env = self.program_environment();
        let mut assigned_types = SmallVec::<[_; 2]>::new();
        let mut is_bound_elsewhere = false;
        PlaceLoadResolver::new(
            db,
            env,
            self.index,
            self.scope(),
            &PlaceExpr::from_expr_name(name),
            PlaceLoadMode::AtExpression(name.into()),
            Some(self.reachability_cache()),
        )
        .resolve(|source| match source.kind() {
            PlaceLoadSourceKind::Bindings(bindings) => {
                for definition in bindings
                    .clone()
                    .filter_map(|binding| binding.binding.definition())
                {
                    is_bound_elsewhere |=
                        matches!(definition.kind(db), DefinitionKind::NestedBindings(_));
                    assigned_types.push(binding_type(db, definition));
                }
            }
            PlaceLoadSourceKind::DefinitionsFromOwningScope { .. }
            | PlaceLoadSourceKind::Implicit(_) => is_bound_elsewhere = true,
        });
        !is_bound_elsewhere
            && !UnionType::from_elements(db, env, assigned_types).is_equivalent_to(db, env, ty)
    }

    /// Whether a call to `callee` in unreachable code would never return.
    ///
    /// Names in unreachable code are inferred as `Never`, so look at their definitions instead.
    pub(super) fn is_unreachable_callee_terminal(
        &self,
        callee: &ast::Expr,
        is_await: bool,
    ) -> bool {
        self.type_from_definitions(callee).is_some_and(|callee| {
            self.all_results(callee, is_await, |ty| {
                ty.is_equivalent_to(self.db(), self.program_environment(), Type::Never)
            })
        })
    }

    /// Whether `callee` is callable, and everything that it can return satisfies `condition`.
    fn all_results(
        &self,
        callee: Type<'db>,
        is_await: bool,
        condition: impl Fn(Type<'db>) -> bool,
    ) -> bool {
        let db = self.db();
        let env = self.program_environment();
        callee
            .try_upcast_to_callable(db, env)
            .is_some_and(|callables| {
                callables.signatures(db).into_iter().all(|signature| {
                    let return_ty = if is_await {
                        signature.return_ty.try_await(db, env).ok()
                    } else {
                        Some(signature.return_ty)
                    };
                    return_ty.is_some_and(&condition)
                })
            })
    }

    /// The type of `expression` according to the definitions of the names in it.
    fn type_from_definitions(&self, expression: &ast::Expr) -> Option<Type<'db>> {
        let db = self.db();
        let env = self.program_environment();
        match expression {
            ast::Expr::Name(name) => PlaceLoadResolver::new(
                db,
                env,
                self.index,
                self.scope(),
                &PlaceExpr::from_expr_name(name),
                PlaceLoadMode::Deferred,
                None,
            )
            .resolve(|_| {})
            .place
            .ignore_possibly_undefined(),
            ast::Expr::Attribute(attribute) => self
                .type_from_definitions(&attribute.value)?
                .member(db, env, &attribute.attr)
                .ignore_possibly_undefined(),
            _ => None,
        }
    }

    /// The range of the code that `predicate` tests, and a message that explains its `outcome`.
    fn describe_cause(
        &self,
        predicate: ScopedPredicateId,
        outcome: Truthiness,
    ) -> Option<(TextRange, &'static str)> {
        let db = self.db();
        let module = self.module();
        let range = |expression: Expression<'db>| expression.node_ref(db).node(module).range();
        let predicate = self
            .index
            .use_def_map(db, self.scope().file_scope_id(db))
            .predicates()[predicate];
        let is_true = outcome.negate_if(!predicate.is_positive).is_always_true();
        let condition = if is_true {
            "Condition is always true"
        } else {
            "Condition is always false"
        };

        Some(match predicate.node {
            PredicateNode::Expression(test) => (range(test), condition),
            PredicateNode::WhileConditionOnEntry(entry) => (range(entry.expression(db)), condition),
            PredicateNode::IsNonTerminalCall(call) => {
                (range(call.call_expr(db)), "This call never returns")
            }
            PredicateNode::ContextManagerSuppresses { expression, .. } => (
                range(expression),
                "This context manager does not suppress exceptions",
            ),
            PredicateNode::IsNonEmptyIterable(iterable) => (
                range(iterable),
                if is_true {
                    "This iterable is never empty"
                } else {
                    "This iterable is always empty"
                },
            ),
            PredicateNode::Pattern(pattern) => {
                let subject = range(pattern.subject(db));
                let cases = covering_node(module.syntax().into(), subject)
                    .ancestors()
                    .find_map(|node| match node {
                        AnyNodeRef::StmtMatch(statement) => Some(&statement.cases),
                        _ => None,
                    })?;
                let index = std::iter::successors(pattern.previous_predicate(db), |p| {
                    p.previous_predicate(db)
                })
                .count();
                (
                    cases.get(index)?.pattern.range(),
                    if is_true {
                        "This pattern matches every remaining value"
                    } else {
                        "This pattern never matches"
                    },
                )
            }
            PredicateNode::SubjectElementPattern(_)
            | PredicateNode::FlowAlternative(_)
            | PredicateNode::StarImportPlaceholder(_) => return None,
        })
    }
}

/// Whether a definition of `symbol` in `scope` is untrusted, or `None` if it has no visible
/// definition in this scope.
///
/// Every condition that mentions a variable needs this, and a variable can have many definitions.
#[salsa::tracked(
    returns(copy),
    cycle_initial = |_, _, _, _, _| None,
    heap_size = ruff_memory_usage::heap_size
)]
fn symbol_has_untrusted_definition<'db>(
    db: &'db dyn Db,
    scope: ScopeId<'db>,
    symbol: ScopedSymbolId,
) -> Option<bool> {
    let name = place_table(db, scope).symbol(symbol).name();
    let definitions = find_symbol_in_scope(db, scope, name);
    if definitions.is_empty() {
        return None;
    }
    Some(
        definitions
            .into_iter()
            .any(|definition| is_untrusted_definition(db, definition)),
    )
}

/// Whether a definition of the attribute `name` of `object` is untrusted.
#[salsa::tracked(
    returns(copy),
    cycle_initial = |_, _, _, _, _, _| false,
    heap_size = ruff_memory_usage::heap_size
)]
// Salsa copies this attribute to both the query wrapper and its inner function. The wrapper
// consumes `name`, so `#[expect]` would produce an unfulfilled lint expectation there.
#[allow(clippy::needless_pass_by_value, reason = "Salsa owns the query key")]
fn attribute_has_untrusted_definition<'db>(
    db: &'db dyn Db,
    program: Program<'db>,
    object: Type<'db>,
    name: Name,
) -> bool {
    let env = ProgramEnvironment::from_program(program);
    definitions_for_attribute(db, &env, object, &name)
        .iter()
        .filter_map(ResolvedDefinition::definition)
        .any(|definition| {
            let index = semantic_index(db, definition.program_file(db));
            let class = index
                .ancestor_scopes(definition.file_scope(db))
                .find(|(_, scope)| scope.kind().is_class());
            match class {
                Some((class, _)) => class_attribute_has_untrusted_definition(
                    db,
                    index.scope_id(class),
                    name.clone(),
                ),
                None => is_untrusted_definition(db, definition),
            }
        })
}

/// Whether a definition of the attribute `name` in the body or a method of `class` is untrusted.
///
/// Every subclass is another type of object that can have the attribute, and a class can assign it
/// many times.
#[salsa::tracked(
    returns(copy),
    cycle_initial = |_, _, _, _, _| false,
    heap_size = ruff_memory_usage::heap_size
)]
// See `attribute_has_untrusted_definition`.
#[allow(clippy::needless_pass_by_value, reason = "Salsa owns the query key")]
fn class_attribute_has_untrusted_definition<'db>(
    db: &'db dyn Db,
    class: ScopeId<'db>,
    name: Name,
) -> bool {
    let is_untrusted_in_body = place_table(db, class)
        .symbol_id(&name)
        .and_then(|symbol| symbol_has_untrusted_definition(db, class, symbol))
        .unwrap_or(false);
    let index = semantic_index(db, class.program_file(db));
    is_untrusted_in_body
        || receiver_attribute_places(db, class, &name).any(|(method, place)| {
            index
                .use_def_map(db, method)
                .reachable_member_bindings(place)
                .filter_map(|binding| binding.binding.definition())
                .any(|definition| is_untrusted_definition(db, definition))
        })
}

/// Whether `definition` shows that a variable or an attribute can have a value that its type
/// excludes.
///
/// A definition in an `if TYPE_CHECKING` block can have an alternative that ty ignores, and a value
/// can contradict its annotation:
///
/// ```python
/// if TYPE_CHECKING:
///     import ssl
/// else:
///     ssl = None
///
/// def connect(retries: int = None) -> None: ...
/// ```
fn is_untrusted_definition<'db>(db: &'db dyn Db, definition: Definition<'db>) -> bool {
    // Stub files don't contain values.
    if definition.file(db).is_stub(db) {
        return false;
    }

    let module = parsed_module(db, definition.python_file(db)).load(db);
    let index = semantic_index(db, definition.program_file(db));
    let kind = definition.kind(db);
    if index.is_in_type_checking_block(definition.file_scope(db), kind.target_range(&module)) {
        return true;
    }

    let value_type = match kind {
        DefinitionKind::Parameter(parameter) => {
            let Some(default) = parameter.node(&module).default() else {
                return false;
            };
            let Some(function) = definition.scope(db).node(db).as_function() else {
                return false;
            };
            let function = index.expect_single_definition(db, function.node(&module));
            infer_function_default_types(db, function).expression_type(default)
        }
        DefinitionKind::Assignment(assignment) if assignment.unpack().is_none() => {
            definition_expression_type(db, definition, assignment.value(&module))
        }
        DefinitionKind::AnnotatedAssignment(assignment) => {
            let Some(value) = assignment.value(&module) else {
                return false;
            };
            definition_expression_type(db, definition, value)
        }
        _ => return false,
    };
    !value_type.is_assignable_to(
        db,
        &ProgramEnvironment::from_definition(definition),
        binding_type(db, definition),
    )
}

/// Finds the first use of a place in a statement, without its nested blocks.
struct FirstUse<'a> {
    place: PlaceExpr,
    expression: Option<&'a ast::Expr>,
}

impl<'a> SourceOrderVisitor<'a> for FirstUse<'a> {
    fn visit_body(&mut self, _: &'a [ast::Stmt]) {}

    fn visit_expr(&mut self, expression: &'a ast::Expr) {
        if self.expression.is_some() {
            return;
        }
        if PlaceExpr::try_from_expr(expression).as_ref() == Some(&self.place) {
            self.expression = Some(expression);
        } else {
            walk_expr(self, expression);
        }
    }
}

/// Finds the unreachable regions in one scope.
struct UnreachableCodeChecker<'a, 'db, 'ast> {
    builder: &'a TypeInferenceBuilder<'db, 'ast>,
    lint: LintEnabled,
    /// The reachable statement that contains or precedes the code being checked.
    origin: Option<&'a ast::Stmt>,
    /// The predicates that made the regions reported so far unreachable.
    reported: FxHashSet<ScopedPredicateId>,
    /// The results of [`TypeInferenceBuilder::is_undetermined`].
    undetermined: FxHashMap<ScopedPredicateId, bool>,
}

impl<'a> StatementVisitor<'a> for UnreachableCodeChecker<'a, '_, '_> {
    fn visit_body(&mut self, suite: &'a [ast::Stmt]) {
        let parent = self.origin;
        let (reachable, unreachable) = self.split_at_unreachable(suite);
        for statement in reachable {
            self.origin = Some(statement);
            self.visit_stmt(statement);
        }
        if !unreachable.is_empty() {
            self.check_unreachable_suite(unreachable);
        }
        self.origin = parent;
    }

    fn visit_stmt(&mut self, statement: &'a ast::Stmt) {
        // Nested scopes are checked when their own bodies are inferred.
        if !matches!(
            statement,
            ast::Stmt::FunctionDef(_) | ast::Stmt::ClassDef(_)
        ) {
            walk_stmt(self, statement);
        }
    }
}

impl<'a> UnreachableCodeChecker<'a, '_, '_> {
    fn split_at_unreachable(&self, suite: &'a [ast::Stmt]) -> (&'a [ast::Stmt], &'a [ast::Stmt]) {
        // Statements after an unreachable statement are unreachable too. Most suites have no
        // unreachable statements, so check the last statement first.
        if suite
            .last()
            .is_none_or(|last| self.builder.is_statement_reachable(last))
        {
            return (suite, &[]);
        }
        suite.split_at(
            suite.partition_point(|statement| self.builder.is_statement_reachable(statement)),
        )
    }

    /// Report the start of `suite` unless it belongs to a region that was already reported.
    fn check_unreachable_suite(&mut self, suite: &[ast::Stmt]) {
        let builder = self.builder;
        let db = builder.db();
        let Some(origin) = self.origin else {
            return;
        };
        let suite = self.statements_in_same_cell(origin, suite);
        let Some(first) = first_nontrivial_statement(suite) else {
            return;
        };

        let use_def = builder
            .index
            .use_def_map(db, builder.scope().file_scope_id(db));
        let Some((cause, outcome)) = use_def
            .reachability_constraints_for(first.range())
            .find_map(|constraint| {
                unreachability_cause(
                    db,
                    builder.program_environment(),
                    use_def,
                    constraint,
                    |predicate| {
                        *self
                            .undetermined
                            .entry(predicate)
                            .or_insert_with(|| builder.is_undetermined(predicate))
                    },
                )
            })
        else {
            return;
        };

        if self.reported.contains(&cause) || builder.is_deliberately_unreachable(suite) {
            return;
        }
        self.reported.insert(cause);

        let Some(diagnostic) = builder
            .context
            .report_unreachable_code(self.lint, origin, first)
        else {
            return;
        };
        let mut diagnostic = diagnostic.into_diagnostic("Code is unreachable");
        let message = "This statement is unreachable";
        diagnostic.set_primary_annotation_message(message);
        diagnostic.set_concise_message(message);
        if let Some((range, message)) = builder.describe_cause(cause, outcome) {
            diagnostic.annotate(builder.context.secondary(range).message(message));
        }
    }

    /// The statements of `suite` that are in the same notebook cell as `origin`.
    ///
    /// The user can run the next cell even if the current one always raises an exception.
    fn statements_in_same_cell<'s>(
        &self,
        origin: &ast::Stmt,
        suite: &'s [ast::Stmt],
    ) -> &'s [ast::Stmt] {
        let source = source_text(self.builder.db(), self.builder.file());
        let Some(notebook) = source.as_notebook() else {
            return suite;
        };
        let end = suite.partition_point(|statement| {
            !notebook
                .cell_offsets()
                .has_cell_boundary(TextRange::new(origin.start(), statement.start()))
        });
        &suite[..end]
    }
}
