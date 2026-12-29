//! The composed bar and `quick_actions` panel: each embedded module drawn on its own and placed
//! over its parent's pixels, as the bar composes them.

use crate::case::{Case, Orientation};
use crate::matrix::cases;
use crate::render::{Look, Painter, Pass, Stage, bar_area, pixmap};
use crate::scene::{Embed, Scene};
use crate::support::Outcome;
use cranky_module_runtime::domain::RenderOutcome;
use cranky_primitives::geometry::{Position, Rect, Scale, Size};
use cranky_primitives::render::RenderBuffer;
use cranky_primitives::{ChildModuleLayout, ChildSizesMap, SizeConstraint};
use cranky_render::layout_engine::domain::RenderNode;
use cranky_wayland::blend::{Area, Layer, Plane, PlaneMut, rebuild};
use tiny_skia::Pixmap;

/// The scale of a composed image, the integer scale of its output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Zoom {
    One,
    Two,
}

impl Zoom {
    pub(crate) const fn scale(self) -> Scale {
        match self {
            Self::One => Scale::new(1.0),
            Self::Two => Scale::new(2.0),
        }
    }

    const fn factor(self) -> i64 {
        match self {
            Self::One => 1,
            Self::Two => 2,
        }
    }
}

/// An embedded module of a composed image: where its parent placed it and its laid-out tree.
#[derive(Debug)]
pub(crate) struct Child {
    layout: ChildModuleLayout,
    tree: RenderNode,
}

impl Child {
    /// Where the parent placed it, and under what constraint.
    pub(crate) const fn layout(&self) -> &ChildModuleLayout {
        &self.layout
    }

    /// Its tree, positioned from its own origin.
    pub(crate) const fn tree(&self) -> &RenderNode {
        &self.tree
    }
}

/// A parent and its embedded modules, laid out and painted: what #551 checks.
#[derive(Debug)]
pub(crate) struct Composition {
    tree: RenderNode,
    children: Vec<Child>,
    image: Pixmap,
}

impl Composition {
    /// The parent's tree.
    pub(crate) const fn tree(&self) -> &RenderNode {
        &self.tree
    }

    /// The embedded modules, in the order of the parent's tree.
    pub(crate) fn children(&self) -> &[Child] {
        &self.children
    }

    pub(crate) const fn image(&self) -> &Pixmap {
        &self.image
    }
}

/// The case `name` of `module` in the matrix.
pub(crate) fn case_of(module: &str, name: &str) -> Outcome<Case> {
    cases()
        .into_iter()
        .find(|case| (case.module(), case.name()) == (module, name))
        .ok_or_else(|| format!("the matrix has no case {module} {name}"))
}

/// Where the default bar configured by `overlay` places the modules of its slots, each of which
/// measures `measured`, under the user's own `bar.css` when `sheet` is one.
pub(crate) fn slot_bounds(
    painter: &Painter,
    orientation: Orientation,
    (overlay, measured, sheet): (&'static str, Size, Option<&str>),
) -> Outcome<Vec<ChildModuleLayout>> {
    let case = case_of("bar", "default")?.over(overlay);
    let root = Scene::set_up(&case, orientation, "lua")?;
    if let Some(sheet) = sheet {
        root.restyle("bar.css", sheet)?;
    }
    let mut stage = Stage::new(&root, &Look::at_rest());
    let first = painter.run(&mut stage, Pass::measure(SizeConstraint::none()))?;
    let mut sizes = ChildSizesMap::new();
    for layout in first.child_layouts() {
        sizes.insert(layout.key().clone(), measured);
    }
    let plan = Plan {
        orientation,
        zoom: Zoom::One,
        area: Some(bar_area(orientation.edge())),
    };
    Ok(painted_parent(painter, &mut stage, (&plan, &sizes))?
        .child_layouts()
        .to_vec())
}

/// Every box of the default bar's own tree in `orientation` under `look`, parents before
/// children, its slots holding modules of one size.
pub(crate) fn bar_boxes(
    painter: &Painter,
    orientation: Orientation,
    look: &Look,
) -> Outcome<Vec<Rect>> {
    let case = case_of("bar", "default")?;
    let root = Scene::set_up(&case, orientation, "lua")?;
    let mut stage = Stage::new(&root, look);
    let first = painter.run(&mut stage, Pass::measure(SizeConstraint::none()))?;
    let mut sizes = ChildSizesMap::new();
    for layout in first.child_layouts() {
        sizes.insert(layout.key().clone(), Size::new(20, 14));
    }
    let plan = Plan {
        orientation,
        zoom: Zoom::One,
        area: Some(bar_area(orientation.edge())),
    };
    let outcome = painted_parent(painter, &mut stage, (&plan, &sizes))?;
    let mut boxes = Vec::new();
    collect_boxes(outcome.render_tree(), &mut boxes);
    Ok(boxes)
}

fn collect_boxes(node: &RenderNode, boxes: &mut Vec<Rect>) {
    boxes.push(node.rect());
    for child in node.children() {
        collect_boxes(child, boxes);
    }
}

/// The default bar in `orientation`, each module of its slots on its own default case.
pub(crate) fn bar(painter: &Painter, orientation: Orientation, zoom: Zoom) -> Outcome<Composition> {
    let case = case_of("bar", "default")?;
    let root = Scene::set_up(&case, orientation, "lua")?;
    let plan = Plan {
        orientation,
        zoom,
        area: Some(bar_area(orientation.edge())),
    };
    compose(
        painter,
        &root,
        (&plan, &|module| case_of(module, "default")),
    )
}

/// The `quick_actions` panel in the vertical drawer, its sections fed as the panel is.
pub(crate) fn quick_actions(painter: &Painter) -> Outcome<Composition> {
    let case = case_of("quick_actions", "default")?;
    let root = Scene::set_up(&case, Orientation::Vertical, "lua")?;
    let plan = Plan {
        orientation: Orientation::Vertical,
        zoom: Zoom::One,
        area: None,
    };
    compose(painter, &root, (&plan, &|_| Ok(case)))
}

/// How a parent is composed; `area` is what its surface is given, none for what it measures.
struct Plan {
    orientation: Orientation,
    zoom: Zoom,
    area: Option<Size>,
}

/// The case whose configuration and signals an embedded module is drawn under.
type Source<'a> = &'a dyn Fn(&str) -> Outcome<Case>;

/// The scene of the module `layout` embeds.
fn child_scene(layout: &ChildModuleLayout, (plan, source): (&Plan, Source<'_>)) -> Outcome<Scene> {
    let name = layout.key().name().clone();
    let case = source(name.as_str())?;
    let embed = Embed::with(name, layout.options().clone());
    Scene::embedded(&case, plan.orientation, &embed)
}

/// The size each embedded module reports to its parent.
fn measured_sizes(
    painter: &Painter,
    stages: &mut [Stage<'_>],
    (layouts, zoom): (&[ChildModuleLayout], Zoom),
) -> Outcome<ChildSizesMap> {
    let mut sizes = ChildSizesMap::new();
    for (stage, layout) in stages.iter_mut().zip(layouts) {
        let pass = Pass::measure(SizeConstraint::none()).zoomed(zoom.scale());
        let outcome = painter.run(stage, pass)?;
        sizes.insert(layout.key().clone(), *outcome.render_tree().rect().size());
    }
    Ok(sizes)
}

/// The parent painted with its children's sizes known: at its area, or at what it then measures.
fn painted_parent(
    painter: &Painter,
    stage: &mut Stage<'_>,
    (plan, sizes): (&Plan, &ChildSizesMap),
) -> Outcome<RenderOutcome> {
    let size = if let Some(area) = plan.area {
        area
    } else {
        let pass = Pass::measure(SizeConstraint::none()).with_children(sizes);
        *painter.run(stage, pass)?.render_tree().rect().size()
    };
    let height = plan.area.map(|area| area.height());
    let constraint = SizeConstraint::new(Some(size.width()), height);
    let pass = Pass::paint(Rect::new(Position::new(0, 0), size), constraint);
    painter.run(stage, pass.zoomed(plan.zoom.scale()).with_children(sizes))
}

/// An embedded module painted where its parent placed it, with the layer it makes there.
fn placed(
    painter: &Painter,
    stage: &mut Stage<'_>,
    (layout, zoom): (&ChildModuleLayout, Zoom),
) -> Outcome<(Child, Layer)> {
    let bounds = layout.bounds();
    let pass = Pass::paint(bounds.rect(), bounds.constraint()).zoomed(zoom.scale());
    let outcome = painter.run(stage, pass)?;
    let (buffer, position) = outcome.buffer().ok_or("a child has no area")?;
    let child = Child {
        layout: layout.clone(),
        tree: outcome.render_tree().clone(),
    };
    Ok((child, layer(buffer, *position, zoom)))
}

/// The layer `buffer` makes at `position`, logical, over a parent painted at `zoom`.
fn layer(buffer: &RenderBuffer, position: Position, zoom: Zoom) -> Layer {
    let origin = (
        i64::from(position.x()).saturating_mul(zoom.factor()),
        i64::from(position.y()).saturating_mul(zoom.factor()),
    );
    let size = (i64::from(buffer.width()), i64::from(buffer.height()));
    Layer::new(Area::new(origin, size), buffer.data().to_vec())
}

/// `base` with every layer blended over it.
fn blended(base: &RenderBuffer, layers: &[Layer]) -> Outcome<Pixmap> {
    let size = *base.size();
    let width = i64::from(size.width());
    let mut data = vec![0; base.data().len()];
    let dst = PlaneMut::new(&mut data, width);
    let clip = Area::of_size(size);
    rebuild(dst, Plane::new(base.data(), width), (layers, clip));
    pixmap(&RenderBuffer::new(data, size))
}

fn compose(
    painter: &Painter,
    root: &Scene,
    (plan, source): (&Plan, Source<'_>),
) -> Outcome<Composition> {
    let mut stage = Stage::new(root, &Look::at_rest());
    // A first pass, with no child size, only names the modules the parent embeds.
    let first = painter.run(&mut stage, Pass::measure(SizeConstraint::none()))?;
    let layouts = first.child_layouts();
    let scenes = layouts
        .iter()
        .map(|layout| child_scene(layout, (plan, source)))
        .collect::<Outcome<Vec<_>>>()?;
    let mut stages: Vec<Stage<'_>> = scenes
        .iter()
        .map(|scene| Stage::new(scene, &Look::at_rest()))
        .collect();
    let sizes = measured_sizes(painter, &mut stages, (layouts, plan.zoom))?;
    let parent = painted_parent(painter, &mut stage, (plan, &sizes))?;
    let drawn = stages
        .iter_mut()
        .zip(parent.child_layouts())
        .map(|(stage, layout)| placed(painter, stage, (layout, plan.zoom)))
        .collect::<Outcome<Vec<_>>>()?;
    let (children, layers): (Vec<_>, Vec<_>) = drawn.into_iter().unzip();
    let (buffer, _) = parent.buffer().ok_or("the parent painted nothing")?;
    Ok(Composition {
        tree: parent.render_tree().clone(),
        image: blended(buffer, &layers)?,
        children,
    })
}
