//! Diagnostics for comparisons between types that have nothing in common.

use ruff_python_ast as ast;
use ruff_text_size::{Ranged, TextRange};

use crate::types::diagnostic::NON_OVERLAPPING_COMPARISON;
use crate::types::display::DisplaySettings;
use crate::types::equality::overlap::{
    MatchKind, Overlap, contained_type, generalize, has_default_equality, operand_overlap,
};
use crate::types::iteration::{
    extract_fixed_length_iterable_element_types, extract_literal_container_element_types,
};
use crate::types::literal::LiteralValueType;
use crate::types::{Type, UnionType};

use super::TypeInferenceBuilder;
use super::suspicious_conditions::is_special_cased_condition_expression;

/// A comparison between operands that cannot match, except possibly because both are `None`.
struct NonOverlappingComparison<'db> {
    left: Type<'db>,
    right: Type<'db>,
    /// The type of the elements of the right operand, if this is a membership test.
    element: Option<Type<'db>>,
    kind: MatchKind,
    overlap: Overlap,
}

/// Whether to use the narrowed types of attributes and subscripts.
#[derive(Copy, Clone)]
enum PlaceNarrowing {
    Applied,
    Ignored,
}

impl<'db> TypeInferenceBuilder<'db, '_> {
    /// Report the comparison `left op right` if the types of its operands have nothing in common.
    pub(super) fn report_non_overlapping_comparison(
        &self,
        left: &ast::Expr,
        op: ast::CmpOp,
        right: &ast::Expr,
    ) {
        let Some(lint) = self.context.enabled_lint(&NON_OVERLAPPING_COMPARISON) else {
            return;
        };
        let Some(comparison) = self.non_overlapping_comparison(left, op, right) else {
            return;
        };
        let range = TextRange::new(left.start(), right.end());
        let Some(builder) = self.context.report_enabled_lint(lint, range) else {
            return;
        };

        let db = self.db();
        let env = self.program_environment();
        let NonOverlappingComparison {
            left: left_type,
            right: right_type,
            element,
            kind,
            overlap,
        } = comparison;

        let settings = DisplaySettings::from_possibly_ambiguous_types(
            db,
            env,
            [left_type, right_type].into_iter().chain(element),
        );
        let left_display = left_type.display_with(db, env, settings.clone());
        let right_display = right_type.display_with(db, env, settings.clone());
        let element_display =
            element.map(|element| element.display_with(db, env, settings.clone()));
        let only_none = overlap == Overlap::OnlyNone;

        let mut diagnostic = builder.into_diagnostic(format_args!(
            "{} between {}",
            if element.is_some() {
                "Membership test"
            } else {
                "Comparison"
            },
            if only_none {
                "types that only have `None` in common"
            } else {
                "non-overlapping types"
            }
        ));

        diagnostic.annotate(
            self.context
                .secondary(left)
                .message(format_args!("Has type `{left_display}`")),
        );
        let right_annotation = self.context.secondary(right);
        diagnostic.annotate(if let Some(element) = &element_display {
            right_annotation.message(format_args!(
                "Has type `{right_display}`, with elements of type `{element}`"
            ))
        } else {
            right_annotation.message(format_args!("Has type `{right_display}`"))
        });

        match (element_display, only_none) {
            (None, false) => diagnostic.set_concise_message(format_args!(
                "Comparison between non-overlapping types `{left_display}` and `{right_display}`"
            )),
            (None, true) => diagnostic.set_concise_message(format_args!(
                "Comparison between types `{left_display}` and `{right_display}`, \
                which only have `None` in common"
            )),
            (Some(element), false) => diagnostic.set_concise_message(format_args!(
                "Membership test for `{left_display}` in `{right_display}`, \
                whose elements have the non-overlapping type `{element}`"
            )),
            (Some(element), true) => diagnostic.set_concise_message(format_args!(
                "Membership test for `{left_display}` in `{right_display}`, \
                whose elements have the type `{element}`: only `None` can match"
            )),
        }

        let compared = element.unwrap_or(right_type);
        if kind != MatchKind::Identity
            && has_default_equality(db, env, left_type)
            && has_default_equality(db, env, compared)
        {
            diagnostic.info(format_args!(
                "`{left_display}` and `{}` are unrelated classes, \
                and neither has a custom `__eq__` method",
                compared.display_with(db, env, settings.clone())
            ));
        }
    }

    /// Return whether [`Self::report_non_overlapping_comparison`] reports any part of `compare`.
    pub(super) fn reports_non_overlapping_comparison(&self, compare: &ast::ExprCompare) -> bool {
        self.context.is_lint_enabled(&NON_OVERLAPPING_COMPARISON)
            && compare.iter().any(|(left, op, right)| {
                self.non_overlapping_comparison(left, *op, right).is_some()
                    && self
                        .context
                        .is_range_reachable(TextRange::new(left.start(), right.end()))
            })
    }

    fn non_overlapping_comparison(
        &self,
        left: &ast::Expr,
        op: ast::CmpOp,
        right: &ast::Expr,
    ) -> Option<NonOverlappingComparison<'db>> {
        self.non_overlapping_types(left, op, right, PlaceNarrowing::Applied)?;

        // The type of a variable such as `"\r\n" if sys.platform == "win32" else "\n"` can depend
        // on the platform that ty assumes.
        if [left, right].into_iter().any(|operand| {
            operand.is_name_expr()
                && is_special_cased_condition_expression(
                    self.db(),
                    self.program_file(),
                    operand,
                    |expression| self.expression_type(expression),
                )
        }) {
            return None;
        }

        // ty doesn't invalidate the narrowed type of an attribute or a subscript if a call could
        // have changed its value, so the comparison needs to be suspicious without narrowing too.
        self.non_overlapping_types(left, op, right, PlaceNarrowing::Ignored)
    }

    fn non_overlapping_types(
        &self,
        left: &ast::Expr,
        op: ast::CmpOp,
        right: &ast::Expr,
        narrowing: PlaceNarrowing,
    ) -> Option<NonOverlappingComparison<'db>> {
        let db = self.db();
        let env = self.program_environment();

        let kind = match op {
            ast::CmpOp::Eq | ast::CmpOp::In | ast::CmpOp::NotIn => MatchKind::Equality,
            ast::CmpOp::NotEq => MatchKind::Inequality,
            ast::CmpOp::Is | ast::CmpOp::IsNot => MatchKind::Identity,
            ast::CmpOp::Lt | ast::CmpOp::LtE | ast::CmpOp::Gt | ast::CmpOp::GtE => return None,
        };
        let left_type = self.compared_type(left, narrowing);
        let right_type = self.compared_type(right, narrowing);
        let element = match op {
            ast::CmpOp::In | ast::CmpOp::NotIn => {
                Some(self.contained_type(right, right_type, narrowing)?)
            }
            _ => None,
        };

        match operand_overlap(db, env, left_type, element.unwrap_or(right_type), kind) {
            Overlap::Possible => None,
            overlap @ (Overlap::OnlyNone | Overlap::Never) => Some(NonOverlappingComparison {
                left: left_type,
                right: right_type,
                element,
                kind,
                overlap,
            }),
        }
    }

    /// Return the type of the elements in `container`, unless any object could be a valid element.
    ///
    /// Look at each element of a list, tuple or set display individually. The type that ty infers
    /// for `["a", "b"]` is `list[str]`, which doesn't tell us that it cannot contain `"c"`.
    fn contained_type(
        &self,
        container: &ast::Expr,
        container_type: Type<'db>,
        narrowing: PlaceNarrowing,
    ) -> Option<Type<'db>> {
        let db = self.db();
        let env = self.program_environment();
        let compared_type = |element: &ast::Expr| self.compared_type(element, narrowing);

        let elements = if container.is_tuple_expr() {
            extract_fixed_length_iterable_element_types(db, env, container, compared_type)
        } else {
            extract_literal_container_element_types(db, env, container, compared_type)
        };
        let Some(elements) = elements else {
            return contained_type(db, env, container_type);
        };
        // `value in (None, "")` checks for `None`, which is always allowed.
        if elements.iter().any(|element| element.is_none(db)) {
            return None;
        }
        Some(UnionType::from_elements(db, env, elements))
    }

    /// Return the type that the rule considers `operand` to have.
    ///
    /// An inferred literal type, such as the type of a constant, is too specific to base a
    /// diagnostic on. Only a literal that is spelled out in the comparison keeps its type.
    fn compared_type(&self, operand: &ast::Expr, narrowing: PlaceNarrowing) -> Type<'db> {
        let db = self.db();
        let env = self.program_environment();
        let inferred = self.expression_type(operand);

        let (ty, is_spelled_out) = match operand {
            ast::Expr::StringLiteral(_)
            | ast::Expr::BytesLiteral(_)
            | ast::Expr::NumberLiteral(_)
            | ast::Expr::BooleanLiteral(_) => (inferred, true),
            ast::Expr::UnaryOp(unary) => (inferred, unary.operand.is_number_literal_expr()),
            ast::Expr::Attribute(attribute) => {
                let value = self.expression_type(&attribute.value);
                let member = value
                    .member(db, env, &attribute.attr)
                    .ignore_possibly_undefined()
                    .unwrap_or(inferred);
                let is_enum_member = value.is_class_literal()
                    && member
                        .as_literal_value()
                        .is_some_and(LiteralValueType::is_enum);
                match narrowing {
                    PlaceNarrowing::Applied if !is_enum_member => (inferred, false),
                    PlaceNarrowing::Applied | PlaceNarrowing::Ignored => (member, is_enum_member),
                }
            }
            ast::Expr::Subscript(subscript) if matches!(narrowing, PlaceNarrowing::Ignored) => {
                let element = self
                    .expression_type(&subscript.value)
                    .subscript(
                        db,
                        env,
                        self.expression_type(&subscript.slice),
                        ast::ExprContext::Load,
                    )
                    .unwrap_or(inferred);
                (element, false)
            }
            _ => (inferred, false),
        };

        match ty {
            Type::LiteralValue(literal) if is_spelled_out => {
                Type::LiteralValue(literal.to_unpromotable())
            }
            _ => generalize(db, env, ty),
        }
    }
}
