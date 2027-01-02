//! One image per `:hover` or `:focus` selector of a module's sheets: the first element it matches,
//! in that state, in the first case of the matrix that has one, in the horizontal bar.

use crate::case::{Case, Check, Content, Orientation};
use crate::matrix::cases;
use crate::parts::SHEETS;
use crate::render::{Look, Painter, Stage};
use crate::scene::Scene;
use crate::shot::Shot;
use crate::support::{Outcome, because};
use crate::tree;
use cranky_render::vdom::domain::{NodeRef, SurfaceSpace};
use std::collections::BTreeSet;
use tiny_skia::Pixmap;

/// The pseudo-class a selector styles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum State {
    Hover,
    Focus,
}

impl State {
    const fn name(self) -> &'static str {
        match self {
            Self::Hover => "hover",
            Self::Focus => "focus",
        }
    }

    /// The pointer or focus on `node`.
    fn active(self, node: NodeRef) -> Look {
        match self {
            Self::Hover => Look::hovering(node),
            Self::Focus => Look::focusing(node),
        }
    }

    /// The same render with the state off.
    fn inactive(self) -> Look {
        match self {
            Self::Hover => Look::at_rest(),
            Self::Focus => Look::unfocused(),
        }
    }
}

/// A compound class selector in a state, as `.item.active:hover`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Selector {
    classes: Vec<String>,
    state: State,
}

impl Selector {
    /// The selector `text`, which must be classes followed by `:hover` or `:focus`.
    pub(crate) fn parse(text: &str) -> Outcome<Self> {
        let unread = || format!("`{text}`: only `.class:hover` and `.class:focus` are goldened");
        let (compound, state) = text.rsplit_once(':').ok_or_else(unread)?;
        let state = match state {
            "hover" => State::Hover,
            "focus" => State::Focus,
            _ => return Err(unread()),
        };
        let mut parts = compound.split('.');
        let classes: Vec<String> = (parts.next() == Some(""))
            .then(|| parts.map(str::to_owned).collect())
            .ok_or_else(unread)?;
        let plain = |class: &String| {
            !class.is_empty()
                && class
                    .chars()
                    .all(|letter| letter.is_alphanumeric() || letter == '-')
        };
        (!classes.is_empty() && classes.iter().all(plain))
            .then_some(Self { classes, state })
            .ok_or_else(unread)
    }

    pub(crate) fn name(&self) -> String {
        format!("{}-{}", self.state.name(), self.classes.join("-"))
    }

    pub(crate) fn classes(&self) -> &[String] {
        &self.classes
    }

    /// The interaction that puts `node` in this state.
    pub(crate) fn look(&self, node: NodeRef) -> Look {
        self.state.active(node)
    }

    /// The interaction with this state off.
    pub(crate) fn plain_look(&self) -> Look {
        self.state.inactive()
    }
}

/// `sheet` without its comments.
fn uncommented(sheet: &str) -> String {
    let mut pieces = sheet.split("/*");
    let mut kept = pieces.next().unwrap_or_default().to_owned();
    for piece in pieces {
        kept.push_str(piece.split_once("*/").map_or("", |(_, rest)| rest));
    }
    kept
}

/// The `:hover` and `:focus` selectors of `sheet`.
pub(crate) fn selectors(sheet: &str) -> Outcome<BTreeSet<Selector>> {
    uncommented(sheet)
        .split('}')
        .filter_map(|rule| rule.split_once('{'))
        .flat_map(|(prelude, _)| prelude.split(','))
        .map(str::trim)
        // A part that colours the `text` inside it is the same state as the part.
        .map(|text| text.strip_suffix(" text").unwrap_or(text))
        // Which elements a rule leaves out is not part of the state.
        .map(|text| text.strip_suffix(":not(:root)").unwrap_or(text))
        .filter(|text| text.contains(":hover") || text.contains(":focus"))
        .map(Selector::parse)
        .collect()
}

/// The sheets a module's cases are styled with.
fn selectors_of(case: &Case) -> Outcome<BTreeSet<Selector>> {
    let scene = Scene::set_up(case, Orientation::Horizontal, "lua")?;
    let mut found = BTreeSet::new();
    // The shared sheets are drawn state by state by the parts fixture.
    let own = scene.module().style_sheets().into_iter();
    for style in own.filter(|style| !SHEETS.contains(&style.as_str())) {
        let sheet = cranky_embedded::styles::source(style.as_str())
            .ok_or_else(|| format!("no sheet {}", style.as_str()))?;
        found.extend(selectors(sheet)?);
    }
    Ok(found)
}

/// The element `selector` matches in what `case` draws.
fn matched(case: &Case, selector: &Selector) -> Outcome<Option<NodeRef>> {
    let tree = Scene::set_up(case, Orientation::Horizontal, "lua")?.tree()?;
    let (root, surface) = match case.content() {
        Content::Module => (Some(&tree), SurfaceSpace::Bar),
        Content::OpenPopup => (tree::popup_content(&tree), SurfaceSpace::Popup),
    };
    let wanted = |node: &_| tree::has_classes(node, &selector.classes);
    Ok(root
        .and_then(|root| tree::first(root, surface, &wanted))
        .map(|(_, node)| node))
}

fn drawn(painter: &Painter, case: &Case, look: &Look) -> Outcome<Pixmap> {
    let scene = Scene::set_up(case, Orientation::Horizontal, "lua")?;
    let drawn = painter.draw_as(case, &mut Stage::new(&scene, look))?;
    drawn
        .image()
        .cloned()
        .ok_or_else(|| "has no image".to_owned())
}

/// The image of `case` with `node` in the state of `selector`; it must differ from the image with
/// the state off, or the rule does nothing.
pub(crate) fn shot(
    painter: &Painter,
    case: &Case,
    (selector, node): (&Selector, NodeRef),
) -> Outcome<Shot> {
    let name = selector.name();
    let styled = drawn(painter, case, &selector.state.active(node))?;
    let plain = drawn(painter, case, &selector.state.inactive())?;
    if styled == plain {
        return Err(format!("{name}: the image is the one with the state off"));
    }
    let reference = format!("{}/{}-{name}.png", case.module(), case.name());
    Ok(Shot::new(reference, styled))
}

/// A module's rows that draw one kind of content: the inline popups count as modules of their own.
struct Unit {
    module: &'static str,
    content: Content,
    cases: Vec<Case>,
}

fn units() -> Vec<Unit> {
    let mut units: Vec<Unit> = Vec::new();
    let mut drawing = cases();
    drawing.retain(|case| case.check() != Check::DrawsNothing);
    for case in drawing {
        let same = units
            .iter_mut()
            .find(|unit| (unit.module, unit.content) == (case.module(), case.content()));
        match same {
            Some(unit) => unit.cases.push(case),
            None => units.push(Unit {
                module: case.module(),
                content: case.content(),
                cases: vec![case],
            }),
        }
    }
    units
}

/// The first case of `unit` with an element `selector` matches, drawn in its state.
fn unit_shot(painter: &Painter, unit: &Unit, selector: &Selector) -> Option<Outcome<Shot>> {
    unit.cases.iter().find_map(|case| {
        let found = matched(case, selector).map_err(because(case.module()));
        let shot = found
            .transpose()?
            .and_then(|node| shot(painter, case, (selector, node)).map_err(because(case.module())));
        Some(shot)
    })
}

/// The shots of `selector` in every unit of `units` that has an element for it, or the failure of
/// a selector none has.
pub(crate) fn selector_shots(
    painter: &Painter,
    (module, selector): (&str, &Selector),
    units: &[&[Case]],
) -> Vec<Outcome<Shot>> {
    let shots: Vec<Outcome<Shot>> = units
        .iter()
        .filter_map(|cases| {
            let first = cases.first()?;
            let unit = Unit {
                module: first.module(),
                content: first.content(),
                cases: cases.to_vec(),
            };
            unit_shot(painter, &unit, selector)
        })
        .collect();
    if shots.is_empty() {
        let name = selector.name();
        return vec![Err(format!(
            "{module} {name}: no case has an element it matches; add one or remove the rule"
        ))];
    }
    shots
}

/// The shots of every selector of the sheets of `module`, whose units are `units`.
fn module_shots(painter: &Painter, module: &str, units: &[&[Case]]) -> Vec<Outcome<Shot>> {
    let Some(case) = units.iter().find_map(|cases| cases.first()) else {
        return Vec::new();
    };
    match selectors_of(case) {
        Ok(found) => found
            .iter()
            .flat_map(|selector| selector_shots(painter, (module, selector), units))
            .collect(),
        Err(failure) => vec![Err(format!("{module}: {failure}"))],
    }
}

/// The hover and focus images of every module, in the order of the matrix.
pub(crate) fn shots(painter: &Painter) -> Vec<Outcome<Shot>> {
    let units = units();
    let mut modules: Vec<&str> = units.iter().map(|unit| unit.module).collect();
    let mut seen = BTreeSet::new();
    modules.retain(|module| seen.insert(*module));
    modules
        .into_iter()
        .flat_map(|module| {
            let of_module: Vec<&[Case]> = units
                .iter()
                .filter(|unit| unit.module == module)
                .map(|unit| unit.cases.as_slice())
                .collect();
            module_shots(painter, module, &of_module)
        })
        .collect()
}
