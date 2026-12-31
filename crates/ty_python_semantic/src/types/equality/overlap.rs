//! Whether the operands of a comparison have enough in common for it to be meaningful.
//!
//! This relation is used by the `non-overlapping-comparison` rule. It differs from type
//! disjointness in both directions:
//!
//! - Objects of disjoint types can be equal, as in `1 == 1.0` or `{1} == frozenset({1})`.
//! - Two unrelated non-final classes are not disjoint, since another class could inherit from both.
//!   The author of a comparison is unlikely to have had such a class in mind, so this relation only
//!   considers inheritance that is known.
//!
//! Types overlap unless there is evidence to the contrary, so gradual types overlap with everything.

use std::iter;

use ty_module_resolver::{KnownModule, file_to_module};

use super::{ComparisonSoundnessPolicy, equality_truthiness, inequality_truthiness, lookup_dunder};
use crate::types::class_base::ClassBase;
use crate::types::cyclic::PairVisitor;
use crate::types::instance::{NominalInstanceType, ProtocolInstanceType};
use crate::types::literal::{LiteralComparisonKind, LiteralValueType, WideLiteralComparison};
use crate::types::tuple::TupleSpec;
use crate::types::{
    ClassType, KnownClass, KnownInstanceType, Type, TypeVarBoundOrConstraints, TypeVarVariance,
    UnionType,
};
use crate::{Db, ProgramEnvironment};

/// Types that are nested more deeply than this are assumed to overlap.
///
/// The type arguments of a class can grow with every step, as in
/// `class Tree[T](list["Tree[list[T]]"])`, so that no pair of types is ever visited twice.
const MAX_DEPTH: u8 = 8;

/// The kind of match that a comparison looks for.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(in crate::types) enum MatchKind {
    /// Objects for which `==` returns `True`, or that `in` finds in a container.
    Equality,
    /// Objects for which `!=` returns `False`.
    Inequality,
    /// References to the same object.
    Identity,
}

/// What the types of two operands have in common.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(in crate::types) enum Overlap {
    /// The operands could match, or not enough is known about them to rule that out.
    Possible,
    /// Both operands could be `None`, but their other values cannot match.
    OnlyNone,
    /// The operands cannot match.
    Never,
}

/// Determine whether an object of type `left` could match an object of type `right`.
///
/// Every object overlaps with `None` itself: checking for `None` is a common way to guard against
/// unexpected values at runtime.
pub(in crate::types) fn operand_overlap<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    left: Type<'db>,
    right: Type<'db>,
    kind: MatchKind,
) -> Overlap {
    let left = left.expand_top_level_aliases(db, env);
    let right = right.expand_top_level_aliases(db, env);

    if left.is_none(db) || right.is_none(db) {
        return Overlap::Possible;
    }

    let checker = OverlapChecker {
        db,
        env,
        kind,
        visitor: &PairVisitor::new(true),
        depth: 0,
    };
    let without_none = |ty: Type<'db>| {
        let union = ty.as_union()?;
        let filtered = union.filter(db, |element| !element.is_none(db));
        (filtered != ty).then_some(filtered)
    };

    if let (Some(left), Some(right)) = (without_none(left), without_none(right)) {
        if checker.types_overlap(left, right) {
            Overlap::Possible
        } else {
            Overlap::OnlyNone
        }
    } else if checker.types_overlap(left, right) {
        Overlap::Possible
    } else {
        Overlap::Never
    }
}

/// Return the type of the objects that a membership test compares its left operand with.
///
/// Return `None` if this is unknown, or if `in` does not search for an equal object: a string
/// contains its substrings, and a custom `__contains__` method can do anything.
pub(in crate::types) fn contained_type<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    container: Type<'db>,
) -> Option<Type<'db>> {
    let union_of_contained_types = |containers: &mut dyn Iterator<Item = Type<'db>>| {
        let contained = containers
            .map(|container| contained_type(db, env, container))
            .collect::<Option<Vec<_>>>()?;
        Some(UnionType::from_elements(db, env, contained))
    };

    let container = generalize(db, env, container.expand_top_level_aliases(db, env));
    match container {
        Type::Union(union) => union_of_contained_types(&mut union.elements(db).iter().copied()),
        Type::Intersection(intersection) if !intersection.positive(db).is_empty() => {
            union_of_contained_types(&mut intersection.positive(db).iter().copied())
        }
        Type::TypedDict(_) => Some(KnownClass::Str.to_instance(db, env)),
        Type::NominalInstance(_) | Type::ProtocolInstance(_) | Type::NewTypeInstance(_) => {
            let class = container.nominal_class(db, env)?;
            if has_unknown_base(db, class)
                || inherits_from_any(
                    db,
                    class,
                    &[KnownClass::Str, KnownClass::Bytes, KnownClass::Bytearray],
                )
                || has_custom_method(
                    db,
                    env,
                    class,
                    "__contains__",
                    &[
                        KnownModule::Builtins,
                        KnownModule::Collections,
                        KnownModule::CollectionsAbcInternal,
                        KnownModule::Typing,
                    ],
                )
            {
                return None;
            }
            // `Mapping.__contains__` looks up a key instead of iterating.
            if let Some(mapping) =
                find_base(db, class, |base| base.is_known(db, KnownClass::Mapping))
            {
                return mapping.specialization(db)?.types(db).first().copied();
            }
            let elements = container.try_iterate(db, env).ok()?;
            Some(elements.homogeneous_element_type(db, env))
        }
        _ => None,
    }
}

/// Return whether `ty` is an instance of a class without a custom `__eq__` method.
pub(in crate::types) fn has_default_equality<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    ty: Type<'db>,
) -> bool {
    ty.as_nominal_instance().is_some_and(|instance| {
        let class = instance.class(db, env);
        !ty.is_none(db)
            && find_method(db, env, class, "__eq__").is_none()
            // Pydantic defines `BaseModel.__eq__` under `if not TYPE_CHECKING`.
            && !inherits_from_any(db, class, &[KnownClass::PydanticBaseModel])
    })
}

struct OverlapChecker<'a, 'db> {
    db: &'db dyn Db,
    env: &'a ProgramEnvironment<'db>,
    kind: MatchKind,
    visitor: &'a PairVisitor<'db, MatchKind, bool>,
    /// The number of types that contain the types that are being compared.
    depth: u8,
}

impl<'db> OverlapChecker<'_, 'db> {
    fn types_overlap(&self, left: Type<'db>, right: Type<'db>) -> bool {
        if left == right || self.depth == MAX_DEPTH {
            return true;
        }
        // The visitor needs to see the aliases themselves in order to detect recursive ones.
        self.visitor.visit(self.db, (left, right), || {
            let left = generalize(self.db, self.env, left.resolve_type_alias(self.db));
            let right = generalize(self.db, self.env, right.resolve_type_alias(self.db));
            let nested = Self {
                depth: self.depth + 1,
                ..*self
            };
            left == right || nested.distinct_types_overlap(left, right)
        })
    }

    fn distinct_types_overlap(&self, left: Type<'db>, right: Type<'db>) -> bool {
        let Self { db, env, .. } = *self;

        match (left, right) {
            (Type::Union(_), Type::Union(_))
                if let Some(comparison) = WideLiteralComparison::new(db, env, left, right) =>
            {
                let kind = match self.kind {
                    MatchKind::Equality | MatchKind::Inequality => LiteralComparisonKind::Equality,
                    MatchKind::Identity => LiteralComparisonKind::Identity,
                };
                !comparison.truthiness(db, kind).is_always_false()
            }
            (Type::Union(union), other) | (other, Type::Union(union)) => union
                .elements(db)
                .iter()
                .any(|element| self.types_overlap(*element, other)),

            // Comparing a value with `True` or `False` is usually deliberate.
            (Type::LiteralValue(left), Type::LiteralValue(right))
                if left.is_bool() && right.is_bool() =>
            {
                true
            }
            (literal @ Type::LiteralValue(_), other) | (other, literal @ Type::LiteralValue(_))
                if self.has_known_values(other) && self.values_never_match(literal, other) =>
            {
                false
            }

            (Type::TypeVar(left), Type::TypeVar(right)) if left.is_same_typevar_as(db, right) => {
                true
            }
            (Type::TypeVar(typevar), other) | (other, Type::TypeVar(typevar)) => {
                match typevar.typevar(db).bound_or_constraints(db, env) {
                    None => true,
                    Some(TypeVarBoundOrConstraints::UpperBound(bound)) => {
                        self.types_overlap(bound, other)
                    }
                    Some(TypeVarBoundOrConstraints::Constraints(constraints)) => constraints
                        .elements(db)
                        .iter()
                        .any(|constraint| self.types_overlap(*constraint, other)),
                }
            }

            (Type::Intersection(intersection), other)
            | (other, Type::Intersection(intersection)) => {
                let elements = intersection.positive(db);
                elements.iter().any(Type::is_dynamic)
                    || !elements.iter().any(|ty| self.constrains_class(*ty))
                    || elements
                        .iter()
                        .filter(|ty| self.constrains_class(**ty) || !self.constrains_class(other))
                        .any(|ty| self.types_overlap(*ty, other))
            }

            (Type::EnumComplement(complement), other)
            | (other, Type::EnumComplement(complement)) => {
                let enum_class = complement.enum_class(db);
                self.types_overlap(enum_class.to_non_generic_instance(db, env), other)
            }
            (ty @ Type::LiteralValue(literal), other)
            | (other, ty @ Type::LiteralValue(literal)) => {
                // `Color.RED` can implement a protocol that `Color` doesn't implement.
                ty.is_assignable_to(db, env, other)
                    || self.types_overlap(literal.fallback_instance(db, env), other)
            }

            (Type::NewTypeInstance(_), Type::NewTypeInstance(_)) => {
                left.is_subtype_of(db, env, right) || right.is_subtype_of(db, env, left)
            }
            (Type::NewTypeInstance(newtype), other) | (other, Type::NewTypeInstance(newtype)) => {
                self.types_overlap(newtype.concrete_base_type(db), other)
            }

            (left, right) if self.is_callable_object(left) && self.is_callable_object(right) => {
                true
            }
            (callable, other) | (other, callable) if self.is_callable_object(callable) => {
                self.runtime_instance(other).is_none_or(|instance| {
                    let class = instance.class(db, env);
                    self.matches_anything(class)
                        || find_method(db, env, class, "__call__").is_some()
                })
            }

            (Type::ProtocolInstance(protocol), Type::NominalInstance(instance))
            | (Type::NominalInstance(instance), Type::ProtocolInstance(protocol)) => {
                self.protocol_overlaps_with_instance(protocol, instance)
            }
            // An object can implement any number of protocols.
            (Type::ProtocolInstance(_), _) | (_, Type::ProtocolInstance(_)) => true,

            (Type::TypedDict(_), Type::TypedDict(_)) => true,

            (left, right) if is_class_object(left) && is_class_object(right) => {
                self.class_objects_overlap(left, right)
            }

            _ => {
                let (Some(left), Some(right)) =
                    (self.runtime_instance(left), self.runtime_instance(right))
                else {
                    return true;
                };
                self.instances_overlap(left, right)
            }
        }
    }

    /// Return whether ty can evaluate a comparison between `ty` and a literal by looking at the
    /// values that `ty` stands for.
    fn has_known_values(&self, ty: Type<'db>) -> bool {
        match ty {
            Type::LiteralValue(_) | Type::EnumComplement(_) => true,
            Type::Intersection(intersection) => {
                intersection.enum_complement(self.db, self.env).is_some()
            }
            _ => ty.is_enum(self.db, self.env),
        }
    }

    fn values_never_match(&self, left: Type<'db>, right: Type<'db>) -> bool {
        let Self { db, env, .. } = *self;
        let policy = ComparisonSoundnessPolicy::CONSERVATIVE;
        match self.kind {
            MatchKind::Equality => {
                equality_truthiness(db, env, left, right, policy).is_always_false()
            }
            MatchKind::Inequality => {
                inequality_truthiness(db, env, left, right, policy).is_always_true()
            }
            MatchKind::Identity => left
                .identity_comparison_truthiness(db, env, right)
                .is_always_false(),
        }
    }

    /// Return whether `ty` tells us which class an object belongs to.
    ///
    /// For example, all we know about an object of type `A & HasName` is that it is an instance of
    /// `A`, since instances of any class could implement the protocol `HasName`. The protocol only
    /// matters in a comparison with an object whose class isn't known either.
    fn constrains_class(&self, ty: Type<'db>) -> bool {
        match ty.resolve_type_alias(self.db) {
            Type::Divergent(_)
            | Type::ProtocolInstance(_)
            | Type::Callable(_)
            | Type::AlwaysTruthy
            | Type::AlwaysFalsy => false,
            Type::TypeVar(typevar) => typevar
                .typevar(self.db)
                .bound_or_constraints(self.db, self.env)
                .is_some(),
            ty => !ty.is_object(),
        }
    }

    /// Return whether `ty` describes a function, or an object that is only known to be callable.
    fn is_callable_object(&self, ty: Type<'db>) -> bool {
        match ty {
            Type::Callable(_)
            | Type::FunctionLiteral(_)
            | Type::BoundMethod(_)
            | Type::KnownBoundMethod(_) => true,
            Type::NominalInstance(instance) => instance
                .class(self.db, self.env)
                .is_known(self.db, KnownClass::FunctionType),
            _ => false,
        }
    }

    fn protocol_overlaps_with_instance(
        &self,
        protocol: ProtocolInstanceType<'db>,
        instance: NominalInstanceType<'db>,
    ) -> bool {
        let Self { db, env, .. } = *self;
        let Some(protocol) = protocol.class_origin(db) else {
            return true;
        };
        let class = instance.class(db, env);

        if self.matches_anything(class) || self.has_custom_comparison(*protocol) {
            return true;
        }

        if let Some(base) = find_base(db, class, |base| {
            base.class_literal(db) == protocol.class_literal(db)
        }) {
            return self.type_arguments_overlap(base, *protocol);
        }

        // Ignore the type arguments: `list[int | str]` doesn't implement `SupportsAppend[int]`,
        // but the same object could still have been passed as both.
        let erase = |class: ClassType<'db>| {
            Type::instance(db, env, class.class_literal(db).unknown_specialization(db))
        };
        let protocol = erase(*protocol);
        erase(class).is_assignable_to(db, env, protocol)
            || self
                .classes_with_equal_instances(class)
                .iter()
                .any(|class| {
                    class
                        .to_instance_unknown(db, env)
                        .is_assignable_to(db, env, protocol)
                })
    }

    /// Return the classes whose instances can be equal to instances of `class` despite not being
    /// related to it.
    fn classes_with_equal_instances(&self, class: ClassType<'db>) -> &'static [KnownClass] {
        const NUMBERS: &[KnownClass] = &[KnownClass::Int, KnownClass::Float, KnownClass::Complex];
        const BUFFERS: &[KnownClass] = &[
            KnownClass::Bytes,
            KnownClass::Bytearray,
            KnownClass::Memoryview,
        ];
        const SETS: &[KnownClass] = &[KnownClass::Set, KnownClass::FrozenSet];

        if self.kind == MatchKind::Identity {
            return &[];
        }
        [NUMBERS, BUFFERS, SETS]
            .into_iter()
            .find(|classes| inherits_from_any(self.db, class, classes))
            .unwrap_or_default()
    }

    /// Compare two class objects by looking at their ancestry. Type arguments are irrelevant,
    /// since `type(x)` is `list` for any list `x`.
    fn class_objects_overlap(&self, left: Type<'db>, right: Type<'db>) -> bool {
        let Self { db, env, .. } = *self;

        if [left, right].into_iter().any(|class| {
            self.runtime_instance(class)
                .is_none_or(|metaclass| self.has_custom_comparison(metaclass.class(db, env)))
        }) {
            return true;
        }

        let class_of_instances = |class_object: Type<'db>| {
            class_object
                .to_instance_approximation(db, env)?
                .nominal_class(db, env)
                .filter(|class| {
                    !class.is_protocol(db)
                        && !class.is_known(db, KnownClass::FunctionType)
                        && !has_unknown_base(db, *class)
                })
        };
        let (Some(left), Some(right)) = (class_of_instances(left), class_of_instances(right))
        else {
            return true;
        };
        left.is_subtype_of_class_literal(db, right.class_literal(db))
            || right.is_subtype_of_class_literal(db, left.class_literal(db))
    }

    /// Return an instance of the class that objects of type `ty` have at runtime.
    ///
    /// Return `None` if that class doesn't determine what the objects can be equal to. Notably,
    /// this is the case for the objects that represent types at runtime, such as `Any` and
    /// `Optional[int]`.
    fn runtime_instance(&self, ty: Type<'db>) -> Option<NominalInstanceType<'db>> {
        let Self { db, env, .. } = *self;
        match ty {
            Type::NominalInstance(instance) => Some(instance),
            Type::TypedDict(_) => KnownClass::Dict
                .to_specialized_instance(
                    db,
                    env,
                    &[KnownClass::Str.to_instance(db, env), Type::object()],
                )
                .as_nominal_instance(),
            Type::ClassLiteral(_)
            | Type::GenericAlias(_)
            | Type::SubclassOf(_)
            | Type::FunctionLiteral(_)
            | Type::BoundMethod(_)
            | Type::KnownBoundMethod(_)
            | Type::ModuleLiteral(_) => ty
                .to_meta_type(db, env)
                .to_instance_approximation(db, env)?
                .as_nominal_instance(),
            _ => None,
        }
    }

    fn instances_overlap(
        &self,
        left: NominalInstanceType<'db>,
        right: NominalInstanceType<'db>,
    ) -> bool {
        let Self { db, env, .. } = *self;
        let left_class = left.class(db, env);
        let right_class = right.class(db, env);
        let classes = [left_class, right_class];

        if classes.iter().any(|class| self.matches_anything(*class)) {
            return true;
        }

        let tuples_overlap = || match (left.tuple_spec(db, env), right.tuple_spec(db, env)) {
            (Some(left), Some(right)) => Some(self.tuples_overlap(&left, &right)),
            _ => None,
        };

        if self.kind != MatchKind::Identity {
            if let Some(overlap) = tuples_overlap() {
                return overlap;
            }
            if classes.iter().all(|class| is_number(db, *class)) {
                return true;
            }
            // These classes compare their contents with any object that has a buffer.
            if classes.iter().any(|class| {
                inherits_from_any(db, *class, &[KnownClass::Bytearray, KnownClass::Memoryview])
            }) && classes
                .iter()
                .all(|class| find_method(db, env, *class, "__buffer__").is_some())
            {
                return true;
            }
            // Instances of any two subclasses of these classes can be equal to each other.
            for known_class in [
                KnownClass::AbstractSet,
                KnownClass::Mapping,
                KnownClass::List,
                KnownClass::Str,
                KnownClass::Bytes,
            ] {
                let find_known_base =
                    |class| find_base(db, class, |base| base.is_known(db, known_class));
                if let (Some(left), Some(right)) =
                    (find_known_base(left_class), find_known_base(right_class))
                {
                    return self.type_arguments_overlap(left, right);
                }
            }
        }

        let find_class = |class: ClassType<'db>, target: ClassType<'db>| {
            let target = target.class_literal(db);
            find_base(db, class, |base| base.class_literal(db) == target)
        };
        if let Some(left_base) = find_class(left_class, right_class) {
            tuples_overlap().unwrap_or_else(|| self.type_arguments_overlap(left_base, right_class))
        } else if let Some(right_base) = find_class(right_class, left_class) {
            tuples_overlap().unwrap_or_else(|| self.type_arguments_overlap(left_class, right_base))
        } else {
            false
        }
    }

    fn tuples_overlap(&self, left: &TupleSpec<'db>, right: &TupleSpec<'db>) -> bool {
        let can_have_length_of = |tuple: &TupleSpec<'db>, other: &TupleSpec<'db>| {
            let maximum = tuple.len().maximum();
            maximum.is_none_or(|maximum| other.len().minimum() <= maximum)
        };
        can_have_length_of(left, right)
            && can_have_length_of(right, left)
            && left
                .try_for_each_element_pair(self.db, right, |left, right| {
                    self.types_overlap(left, right).then_some(()).ok_or(())
                })
                .is_ok()
    }

    /// Compare the type arguments of two specializations of the same class.
    ///
    /// Two containers without elements can be equal regardless of their type arguments, but a
    /// comparison between containers of unrelated elements is still likely to be a mistake.
    fn type_arguments_overlap(&self, left: ClassType<'db>, right: ClassType<'db>) -> bool {
        let db = self.db;
        let (Some(left), Some(right)) = (left.specialization(db), right.specialization(db)) else {
            return true;
        };
        iter::zip(
            left.generic_context(db).variables(db),
            iter::zip(left.types(db), right.types(db)),
        )
        .all(|(typevar, (left, right))| {
            // An object that accepts both `int` and `str` belongs to both `Consumer[int]` and
            // `Consumer[str]` if `Consumer` is contravariant.
            matches!(
                typevar.variance(db),
                TypeVarVariance::Bivariant | TypeVarVariance::Contravariant
            ) || typevar.is_paramspec(db)
                || typevar.is_typevartuple(db)
                || self.types_overlap(*left, *right)
        })
    }

    /// Return whether an instance of `class` could match any other object.
    fn matches_anything(&self, class: ClassType<'db>) -> bool {
        let db = self.db;
        class.is_object(db)
            || has_unknown_base(db, class)
            // By convention, a method like `__eq__` is annotated as if it never returned
            // `NotImplemented`.
            || class.is_known(db, KnownClass::NotImplementedType)
            || self.has_custom_comparison(class)
    }

    /// Return whether instances of `class` could be equal to unrelated objects.
    fn has_custom_comparison(&self, class: ClassType<'db>) -> bool {
        let methods: &[&'static str] = match self.kind {
            MatchKind::Equality => &["__eq__"],
            MatchKind::Inequality => &["__ne__", "__eq__"],
            MatchKind::Identity => &[],
        };
        // `OrderedDict` and `Counter` objects are only equal to other mappings, and a `deque` only to
        // other `deque`s. The other classes in `collections` with an `__eq__` method, `UserList` and
        // `UserString`, can be equal to a `list` or `str` that they don't inherit from.
        let modules: &[KnownModule] =
            if inherits_from_any(self.db, class, &[KnownClass::Dict, KnownClass::Deque]) {
                &[
                    KnownModule::Builtins,
                    KnownModule::Collections,
                    KnownModule::CollectionsAbcInternal,
                    KnownModule::Typing,
                ]
            } else {
                &[
                    KnownModule::Builtins,
                    KnownModule::CollectionsAbcInternal,
                    KnownModule::Typing,
                ]
            };
        methods
            .iter()
            .any(|name| has_custom_method(self.db, self.env, class, name, modules))
    }
}

/// Replace each literal type that was inferred from the value of an expression by the class of that
/// value.
///
/// For example, a variable that is initialized to `0` has the type `Literal[0]`, but it could be a
/// constant that is meant to be edited.
pub(in crate::types) fn generalize<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    ty: Type<'db>,
) -> Type<'db> {
    let is_inferred_literal = |ty: &Type<'db>| {
        ty.as_literal_value()
            .is_some_and(LiteralValueType::is_promotable)
    };

    match ty {
        Type::LiteralValue(literal) if literal.is_promotable() => {
            literal.fallback_instance(db, env)
        }
        Type::Union(union) if union.elements(db).iter().any(is_inferred_literal) => {
            union.map(db, env, |element| generalize(db, env, *element))
        }
        Type::KnownInstance(range @ KnownInstanceType::Range { .. }) => {
            range.instance_fallback(db, env)
        }
        Type::TypeIs(_) | Type::TypeGuard(_) => KnownClass::Bool.to_instance(db, env),
        ty => ty,
    }
}

const fn is_class_object(ty: Type<'_>) -> bool {
    matches!(
        ty,
        Type::ClassLiteral(_) | Type::GenericAlias(_) | Type::SubclassOf(_)
    )
}

fn has_unknown_base<'db>(db: &'db dyn Db, class: ClassType<'db>) -> bool {
    class.iter_mro(db).any(|base| {
        matches!(
            base,
            ClassBase::Any | ClassBase::Dynamic(_) | ClassBase::Divergent(_)
        )
    })
}

fn find_base<'db>(
    db: &'db dyn Db,
    class: ClassType<'db>,
    predicate: impl FnMut(&ClassType<'db>) -> bool,
) -> Option<ClassType<'db>> {
    class
        .iter_mro(db)
        .filter_map(ClassBase::into_class)
        .find(predicate)
}

fn inherits_from_any<'db>(
    db: &'db dyn Db,
    class: ClassType<'db>,
    known_classes: &[KnownClass],
) -> bool {
    find_base(db, class, |base| {
        base.known(db)
            .is_some_and(|known| known_classes.contains(&known))
    })
    .is_some()
}

/// Return whether `class` is a builtin number, or one of the abstract classes in the `numbers`
/// module. The builtin classes are registered as subclasses of the latter at runtime.
fn is_number<'db>(db: &'db dyn Db, class: ClassType<'db>) -> bool {
    inherits_from_any(
        db,
        class,
        &[KnownClass::Int, KnownClass::Float, KnownClass::Complex],
    ) || find_base(db, class, |base| {
        let file = base.class_literal(db).program_file(db);
        file_to_module(db, file.resolver_file(db))
            .is_some_and(|module| module.is_known(db, KnownModule::Numbers))
    })
    .is_some()
}

/// Look up a method in the MRO of `class`, excluding `object`.
fn find_method<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    class: ClassType<'db>,
    name: &'static str,
) -> Option<Type<'db>> {
    lookup_dunder(db, env, class.into(), name)?.ignore_possibly_undefined()
}

/// Return whether the definition of a method that `class` has comes from outside `modules`.
fn has_custom_method<'db>(
    db: &'db dyn Db,
    env: &ProgramEnvironment<'db>,
    class: ClassType<'db>,
    name: &'static str,
    modules: &[KnownModule],
) -> bool {
    find_method(db, env, class, name).is_some_and(|method| {
        method
            .as_function_literal()
            .and_then(|function| {
                file_to_module(db, function.program_file(db).resolver_file(db))?.known(db)
            })
            .is_none_or(|module| !modules.contains(&module))
    })
}
