//! Whether two sets of surfaces behave the same: the same names, and for each the same surface
//! with no rule and with every combination of its rules that a monitor could get.

use cranky_config::domain::{
    Anchor, BarConfig, BarRule, BarsConfig, Edge, Extent, Extents, Placement,
};
use cranky_primitives::{MonitorFocus, Orientation};

/// The rules a surface may have for its combinations to be checked one by one.
const MOST_RULES: usize = 16;

/// Where a surface is, as far as anyone can tell: its edge, the way it runs, its size and its
/// anchor, which along an axis it fills says nothing.
type Seen = (Option<Edge>, Orientation, Extents, Anchor);

/// How `after` differs from `before`, `None` when it does not.
pub(super) fn difference(before: &BarsConfig, after: &BarsConfig) -> Option<String> {
    let names = |bars: &BarsConfig| {
        bars.iter()
            .map(|bar| bar.name().clone())
            .collect::<Vec<_>>()
    };
    if names(before) != names(after) {
        return Some("the surfaces differ".to_owned());
    }
    before
        .iter()
        .zip(after.iter())
        .find_map(|(before, after)| bar_difference(before, after))
}

/// How the surface `after` differs from `before`.
fn bar_difference(before: &BarConfig, after: &BarConfig) -> Option<String> {
    let name = before.name().as_str();
    let conditions = |rule: &BarRule| (rule.monitors().cloned(), rule.focused());
    let same_rules = before
        .rules()
        .iter()
        .map(conditions)
        .eq(after.rules().iter().map(conditions));
    if !same_rules {
        return Some(format!("the rules of bar \"{name}\" differ"));
    }
    let count = before.rules().len();
    if count > MOST_RULES {
        return Some(format!("bar \"{name}\" has too many rules to check"));
    }
    let combination = (0..1_u32 << count)
        .map(|mask| chosen(mask, count))
        .filter(|chosen| possible(before.rules(), chosen))
        .find(|chosen| laid(before, chosen) != laid(after, chosen))?;
    Some(describe(name, &combination))
}

/// The positions of the rules `mask` picks out of `count`.
fn chosen(mask: u32, count: usize) -> Vec<usize> {
    (0_u32..)
        .take(count)
        .zip(0..count)
        .filter(|(bit, _)| mask & (1 << bit) != 0)
        .map(|(_, index)| index)
        .collect()
}

/// Whether some monitor gets exactly the rules `chosen`. Rules with different `monitors` are
/// taken to overlap or not as needed.
fn possible(rules: &[BarRule], chosen: &[usize]) -> bool {
    [MonitorFocus::Focused, MonitorFocus::Unfocused]
        .into_iter()
        .any(|focus| {
            let (inside, outside): (Vec<_>, Vec<_>) = rules
                .iter()
                .enumerate()
                .partition(|(index, _)| chosen.contains(index));
            let holds = |rule: &BarRule| rule.focused().is_none_or(|wanted| wanted == focus);
            let implied = |rule: &BarRule| {
                rule.monitors().is_none()
                    || inside
                        .iter()
                        .any(|(_, other)| other.monitors() == rule.monitors())
            };
            inside.iter().all(|(_, rule)| holds(rule))
                && !outside.iter().any(|(_, rule)| holds(rule) && implied(rule))
        })
}

/// `bar` with the rules `chosen` laid over it, as a monitor shows it, and where it is then.
fn laid(bar: &BarConfig, chosen: &[usize]) -> (BarConfig, Seen) {
    let rules = chosen.iter().filter_map(|index| bar.rules().get(*index));
    let resolved = rules.fold(bar.clone(), |shown, rule| {
        let candidate = rule.overrides().apply_to(shown.clone());
        let next = if candidate.validate().is_empty() {
            candidate
        } else {
            shown
        };
        rule.overrides().apply_content(next)
    });
    let seen = seen(resolved.placement());
    let rest = resolved
        .with_placement(Placement::default())
        .with_rules(Vec::new());
    (rest, seen)
}

fn seen(placement: &Placement) -> Seen {
    let extents = placement.extents();
    let orientation = placement.orientation();
    let anchor = match (placement.touching_edge(), extents.along(orientation)) {
        (Some(edge), Extent::Fill) => middle_of(edge),
        _ => placement.anchor(),
    };
    (placement.touching_edge(), orientation, extents, anchor)
}

const fn middle_of(edge: Edge) -> Anchor {
    match edge {
        Edge::Top => Anchor::Top,
        Edge::Right => Anchor::Right,
        Edge::Bottom => Anchor::Bottom,
        Edge::Left => Anchor::Left,
    }
}

/// What is said of the combination `chosen` of the bar `name`.
fn describe(name: &str, chosen: &[usize]) -> String {
    let numbers: Vec<String> = chosen
        .iter()
        .map(|index| index.saturating_add(1).to_string())
        .collect();
    let rules = match numbers.split_last() {
        None => return format!("bar \"{name}\" has no [surface.*] spelling"),
        Some((only, [])) => format!("rule {only}"),
        Some((last, others)) => format!("rules {} and {last} together", others.join(", ")),
    };
    format!("{rules} of bar \"{name}\" cannot be written for a surface; rewrite them by hand")
}
