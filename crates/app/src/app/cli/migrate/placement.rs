//! The placement keys of one bar table or rule, rewritten as a surface's: `edge` becomes
//! `anchor`, `size` and `length` become `width` and `height`, and `align` is in the anchor.

use super::entries::Entries;
use super::rewrite::renamed;
use cranky_config::domain::{Anchor, Edge, Extent, Placement};
use cranky_primitives::Orientation;
use toml_edit::{Item, Key, value};

/// Whether any rule of a bar turns it from horizontal to vertical or back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Turning {
    Never,
    Somewhere,
}

/// What a rewritten table says about where its surface is; a key left `None` is not added.
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct Plan {
    /// The way the bar ran, which says which extent `size` is.
    orientation: Option<Orientation>,
    anchor: Option<Anchor>,
    width: Option<Extent>,
    height: Option<Extent>,
    edge: Option<Edge>,
    /// The `exclusive = true` a bar had without saying so.
    reserve: Option<bool>,
}

impl Plan {
    /// The plan of a bar table placed as `placement`: the whole of it, and `exclusive = true`,
    /// which [`rewrite`] drops when the table sets the key itself.
    pub(super) fn of_bar(placement: &Placement) -> Self {
        let extents = placement.extents();
        Self {
            orientation: Some(placement.orientation()),
            anchor: Some(placement.anchor()),
            width: Some(extents.width()),
            height: Some(extents.height()),
            edge: placement.corner_edge(),
            reserve: Some(true),
        }
    }

    /// The plan of a rule that sets the keys `set` of a bar placed as `base`, giving `alone`
    /// when the rule is laid over it by itself. Only what those keys change is written, so
    /// rules still compose: a new `edge` says the size only of a bar that some rule turns.
    pub(super) fn of_rule(
        set: &[String],
        (base, alone): (&Placement, &Placement),
        turning: Turning,
    ) -> Self {
        let sets = |name: &str| set.iter().any(|key| key == name);
        let moved = sets("edge");
        let turned = moved && turning == Turning::Somewhere;
        let extents = alone.extents();
        let anchored =
            moved || sets("align") || (sets("length") && alone.anchor() != base.anchor());
        let cornered = alone.corner_edge().or_else(|| base.corner_edge()).is_some();
        let placed = moved || sets("size") || sets("length") || sets("align");
        Self {
            orientation: Some(alone.orientation()),
            anchor: anchored.then(|| alone.anchor()),
            width: turned.then(|| extents.width()),
            height: turned.then(|| extents.height()),
            edge: (placed && cornered && is_corner(alone.anchor())).then(|| alone.edge()),
            reserve: None,
        }
    }

    /// The name `size` or `length` takes.
    fn axis(&self, key: &str) -> &'static str {
        let across = key == "size";
        match self.orientation {
            Some(Orientation::Vertical) if across => "width",
            Some(Orientation::Vertical) => "height",
            _ if across => "height",
            _ => "width",
        }
    }

    /// The keys the plan adds that are not in `written`, in their order.
    fn missing(&self, written: &[(Key, Item)]) -> Vec<(Key, Item)> {
        let wanted = [
            (
                "anchor",
                self.anchor.map(|anchor| value(anchor.as_str())),
            ),
            ("width", self.width.map(extent_item)),
            ("height", self.height.map(extent_item)),
            ("edge", self.edge.map(|edge| value(edge_name(edge)))),
            ("exclusive", self.reserve.map(value)),
        ];
        wanted
            .into_iter()
            .filter(|(name, _)| !written.iter().any(|(key, _)| key.get() == *name))
            .filter_map(|(name, item)| Some((Key::new(name), item?)))
            .collect()
    }
}

/// The table as it is being rewritten.
#[derive(Default)]
struct Rewritten {
    entries: Vec<(Key, Item)>,
    /// The comments of the keys that are gone.
    comments: String,
}

impl Rewritten {
    /// Puts a key the plan adds before the placement keys that come after it in [`ORDER`], else
    /// after the ones that come before it, else first.
    fn add(&mut self, entry: (Key, Item)) {
        let Some(rank) = rank_of(&entry.0) else {
            return;
        };
        let after = |(key, _): &(Key, Item)| rank_of(key).is_some_and(|other| other > rank);
        let before = |(key, _): &(Key, Item)| rank_of(key).is_some_and(|other| other < rank);
        let next = self.entries.iter().position(after);
        let previous = self.entries.iter().rposition(before);
        let index = next.or_else(|| previous.map(|found| found.saturating_add(1)));
        self.entries.insert(index.unwrap_or_default(), entry);
    }

    /// Takes one key of the bar table.
    fn take(&mut self, plan: &Plan, (key, item): (Key, Item)) {
        match key.get() {
            "edge" => self.anchor_at(plan, (&key, &item)),
            "align" => self.drop_key(&key, &item),
            name @ ("size" | "length") => self.entries.push((renamed(&key, plan.axis(name)), item)),
            _ => self.entries.push((key, item)),
        }
    }

    /// Puts the anchor where `edge` was, with its comments.
    fn anchor_at(&mut self, plan: &Plan, (key, item): (&Key, &Item)) {
        let Some(anchor) = plan.anchor else {
            return self.drop_key(key, item);
        };
        let mut written = value(anchor.as_str());
        if let (Some(old), Some(new)) = (item.as_value(), written.as_value_mut()) {
            *new.decor_mut() = old.decor().clone();
        }
        self.entries.push((renamed(key, "anchor"), written));
    }

    /// Keeps the comments of a key that is not written any more.
    fn drop_key(&mut self, key: &Key, item: &Item) {
        let above = key.leaf_decor().prefix().and_then(|prefix| prefix.as_str());
        let beside = item
            .as_value()
            .and_then(|old| old.decor().suffix())
            .and_then(|suffix| suffix.as_str());
        let comments = above
            .into_iter()
            .chain(beside)
            .flat_map(str::lines)
            .map(str::trim)
            .filter(|line| line.starts_with('#'));
        for line in comments {
            self.comments.push_str(line);
            self.comments.push('\n');
        }
    }

    /// The entries with the missing keys in place and the kept comments above the anchor.
    fn finish(mut self, plan: &Plan) -> Vec<(Key, Item)> {
        for entry in plan.missing(&self.entries) {
            self.add(entry);
        }
        let anchor = self
            .entries
            .iter_mut()
            .find(|(key, _)| key.get() == "anchor");
        if let Some((key, _)) = anchor.filter(|_| !self.comments.is_empty()) {
            let own = key.leaf_decor().prefix().and_then(|prefix| prefix.as_str());
            let prefix = format!("{}{}", own.unwrap_or_default(), self.comments);
            key.leaf_decor_mut().set_prefix(prefix);
        }
        self.entries
    }
}

/// Rewrites the placement keys of `table` as `plan` says.
pub(super) fn rewrite(table: &mut dyn Entries, plan: &Plan) {
    let entries = table.take();
    let reserve = plan
        .reserve
        .filter(|_| !entries.iter().any(|(key, _)| key.get() == "exclusive"));
    let plan = Plan { reserve, ..*plan };
    let mut rewritten = Rewritten::default();
    for entry in entries {
        rewritten.take(&plan, entry);
    }
    for (key, item) in rewritten.finish(&plan) {
        table.put(&key, item);
    }
}

/// The order of the keys that say where a surface is.
const ORDER: [&str; 5] = ["anchor", "width", "height", "edge", "exclusive"];

fn rank_of(key: &Key) -> Option<usize> {
    ORDER.iter().position(|name| *name == key.get())
}

const fn is_corner(anchor: Anchor) -> bool {
    anchor.top_or_bottom().is_some() && anchor.left_or_right().is_some()
}

const fn edge_name(edge: Edge) -> &'static str {
    match edge {
        Edge::Top => "top",
        Edge::Right => "right",
        Edge::Bottom => "bottom",
        Edge::Left => "left",
    }
}

/// `extent` as a surface's `width` or `height` writes it.
fn extent_item(extent: Extent) -> Item {
    match extent {
        Extent::Pixels(pixels) => value(i64::from(pixels)),
        Extent::Fill => value("fill"),
        Extent::Percent(percent) => value(format!("{percent}%")),
        Extent::Auto => value("auto"),
    }
}
