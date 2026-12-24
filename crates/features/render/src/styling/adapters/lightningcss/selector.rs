//! Compiles lightningcss selectors into the domain's `CompiledSelector` steps; components
//! and pseudo-classes the matcher does not support are ignored.
use super::bar_names;
use crate::styling::domain::{Combinator, CompiledSelector, PseudoClass, SelectorStep};
use cranky_primitives::Edge;
use lightningcss::properties::custom::{Token, TokenList, TokenOrValue};
use lightningcss::selector::{
    Combinator as LightningCombinator, Component, PseudoClass as LightningPseudoClass,
    PseudoElement, Selector,
};
use parcel_selectors::parser::NthType;

/// The pseudo-elements a slider has, which the style sheet reaches as `::name`.
const SLIDER_PARTS: [&str; 2] = ["fill", "handle"];

const fn convert_combinator(comb: LightningCombinator) -> Option<Combinator> {
    match comb {
        LightningCombinator::Child => Some(Combinator::Child),
        LightningCombinator::Descendant => Some(Combinator::Descendant),
        LightningCombinator::NextSibling => Some(Combinator::NextSibling),
        LightningCombinator::LaterSibling => Some(Combinator::LaterSibling),
        _ => None,
    }
}

pub(crate) fn compile_nth_data(
    nth_data: &parcel_selectors::parser::NthSelectorData,
    step: &mut SelectorStep,
) {
    if let Some(pseudo_class) = nth_pseudo_class(nth_data) {
        step.pseudo_classes.push(pseudo_class);
    }
}

/// The structural pseudo-class an `:nth-*` component stands for, or `None` for the
/// type-based forms the matcher does not support.
fn nth_pseudo_class(nth_data: &parcel_selectors::parser::NthSelectorData) -> Option<PseudoClass> {
    match nth_data.ty {
        NthType::Child if nth_data.is_function() => Some(PseudoClass::NthChild {
            step_size: nth_data.a,
            offset: nth_data.b,
        }),
        NthType::Child => Some(PseudoClass::FirstChild),
        NthType::LastChild if nth_data.is_function() => Some(PseudoClass::NthLastChild {
            step_size: nth_data.a,
            offset: nth_data.b,
        }),
        NthType::LastChild => Some(PseudoClass::LastChild),
        NthType::OnlyChild => Some(PseudoClass::OnlyChild),
        _ => None,
    }
}

pub(crate) fn compile_pseudo_class(pseudo: &LightningPseudoClass<'_>, step: &mut SelectorStep) {
    match pseudo {
        LightningPseudoClass::Hover => step.pseudo_classes.push(PseudoClass::Hover),
        LightningPseudoClass::Active => step.pseudo_classes.push(PseudoClass::Active),
        LightningPseudoClass::Focus | LightningPseudoClass::FocusVisible => {
            step.pseudo_classes.push(PseudoClass::Focused);
        }
        LightningPseudoClass::Custom { name } if name.as_ref() == "focused" => {
            step.pseudo_classes.push(PseudoClass::Focused);
        }
        LightningPseudoClass::Custom { name } if name.as_ref() == bar_names::HORIZONTAL => {
            step.pseudo_classes.push(PseudoClass::Horizontal);
        }
        LightningPseudoClass::Custom { name } if name.as_ref() == bar_names::VERTICAL => {
            step.pseudo_classes.push(PseudoClass::Vertical);
        }
        LightningPseudoClass::CustomFunction { name, arguments }
            if name.as_ref().eq_ignore_ascii_case("edge") =>
        {
            step.pseudo_classes.push(edge_pseudo_class(arguments));
        }
        _ => {}
    }
}

/// The `:edge()` pseudo-class for the identifier in `arguments`, or [`PseudoClass::Never`] with a
/// warning when it names no edge.
fn edge_pseudo_class(arguments: &TokenList<'_>) -> PseudoClass {
    let argument = arguments.0.iter().find_map(|token| match token {
        TokenOrValue::Token(Token::Ident(ident)) => Some(ident.as_ref().to_ascii_lowercase()),
        _ => None,
    });
    let edge = argument.as_deref().and_then(Edge::from_name);
    edge.map_or_else(
        || {
            log_unknown_edge(argument.as_deref());
            PseudoClass::Never
        },
        PseudoClass::Edge,
    )
}

/// Logs that an `:edge()` selector names no edge (`argument` is its identifier, if it has one) and
/// so matches nothing.
///
/// Kept out of line to keep its caller under `cognitive_complexity`.
fn log_unknown_edge(argument: Option<&str>) {
    tracing::warn!(
        argument = argument.unwrap_or_default(),
        "`:edge()` names no edge (top, bottom, left or right); the selector matches nothing"
    );
}

#[must_use]
pub(crate) fn compile_selector(selector: &Selector<'_>) -> CompiledSelector {
    let mut steps = Vec::new();
    let mut current_step = SelectorStep::default();
    let mut part = None;

    for component in selector.iter_raw_match_order() {
        if let Component::Combinator(comb) = component {
            current_step.combinator = convert_combinator(*comb);
            steps.push(std::mem::take(&mut current_step));
        } else if let Component::PseudoElement(pseudo) = component {
            part = part_name(pseudo);
        } else {
            compile_component(component, &mut current_step);
        }
    }
    steps.push(current_step);
    if let Some(tag) = part {
        steps.insert(0, part_step(tag));
    }

    CompiledSelector { steps }
}

/// The part of a slider a `::fill` or `::handle` pseudo-element names, lower-cased.
fn part_name(pseudo: &PseudoElement<'_>) -> Option<String> {
    let PseudoElement::Custom { name } = pseudo else {
        return None;
    };
    let lower = name.as_ref().to_ascii_lowercase();
    SLIDER_PARTS.contains(&lower.as_str()).then_some(lower)
}

/// The step that selects the part `tag` of the element the steps after it select: the part is a
/// child element of that tag, so `.volume::fill` is `.volume > fill`.
fn part_step(tag: String) -> SelectorStep {
    SelectorStep {
        tag: Some(tag),
        combinator: Some(Combinator::Child),
        ..SelectorStep::default()
    }
}

/// Adds what one component other than a combinator requires to `step`; components the
/// matcher does not support are ignored.
fn compile_component(component: &Component<'_>, step: &mut SelectorStep) {
    match component {
        Component::LocalName(local_name) => {
            step.tag = Some(local_name.name.as_ref().to_lowercase());
        }
        Component::ID(id) => step.id = Some(id.as_ref().to_string()),
        Component::Class(class) => step.classes.push(class.as_ref().to_string()),
        Component::Nth(nth_data) => compile_nth_data(nth_data, step),
        Component::NthOf(nth_of_data) => compile_nth_data(nth_of_data.nth_data(), step),
        Component::Empty => step.pseudo_classes.push(PseudoClass::Empty),
        Component::Root => step.pseudo_classes.push(PseudoClass::Root),
        Component::Negation(selectors) => {
            step.negations
                .extend(selectors.as_ref().iter().map(compile_selector));
        }
        Component::NonTSPseudoClass(pseudo) => compile_pseudo_class(pseudo, step),
        _ => {}
    }
}
