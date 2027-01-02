//! A row drawn by the render pipeline: script, `VNode`, taffy layout and the tiny-skia canvas.

use crate::case::{BAR_SIZE, Case, Content};
use crate::scene::Scene;
use crate::signals::media::COVER;
use crate::signals::notifications::{APP, FACE, WIDE};
use crate::support::{Outcome, because};
use cranky::app::style_resolver;
use cranky_canvas::adapters::tiny_skia::TinySkiaCanvasFactory;
use cranky_images::adapters::{LoadingImageStore, SystemFetcher};
use cranky_images::domain::picture::{Lookup, Picture};
use cranky_images::domain::source::ImageSrc;
use cranky_images::ports::ImageStorePort;
use cranky_module_runtime::domain::{LayoutContext, RenderOutcome, RenderPipeline, paint_floating};
use cranky_module_runtime::test_support::{FakeImageStore, process_monitor};
use cranky_primitives::geometry::{Position, Rect, Scale, Size};
use cranky_primitives::render::RenderBuffer;
use cranky_primitives::{BinaryData, ChildSizesMap, Edge, MonitorFocus, MonitorId, SizeConstraint};
use cranky_render::layout_engine::adapters::taffy::TaffyLayoutAdapter;
use cranky_render::styling::ports::StyleResolverPort;
use cranky_render::vdom::domain::{InteractedNodes, InteractionContext, NodeRef};
use cranky_test_utils::block_on;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use tiny_skia::{IntSize, Pixmap};

const FONT_VARIABLE: &str = "CRANKY_GOLDEN_FONT_DIR";

/// The length of the horizontal bar's output and the height of the vertical one's.
const OUTPUT_LENGTH: u32 = 1920;

/// The size of the whole bar on `edge`: the full length of its output's edge.
pub(crate) const fn bar_area(edge: Edge) -> Size {
    match edge {
        Edge::Top | Edge::Bottom => Size::new(OUTPUT_LENGTH, BAR_SIZE),
        Edge::Left | Edge::Right => Size::new(BAR_SIZE, OUTPUT_LENGTH),
    }
}

/// How the pointer and the monitor's focus stand while a module is drawn.
#[derive(Debug, Clone)]
pub(crate) struct Look {
    hovered: Option<NodeRef>,
    focused: Option<NodeRef>,
    monitor: MonitorFocus,
}

impl Look {
    /// No pointer on the module, on the focused monitor.
    pub(crate) const fn at_rest() -> Self {
        Self {
            hovered: None,
            focused: None,
            monitor: MonitorFocus::Focused,
        }
    }

    /// The pointer on `node`.
    pub(crate) fn hovering(node: NodeRef) -> Self {
        Self {
            hovered: Some(node),
            ..Self::at_rest()
        }
    }

    /// The keyboard focus on `node`.
    pub(crate) fn focusing(node: NodeRef) -> Self {
        Self {
            focused: Some(node),
            ..Self::at_rest()
        }
    }

    /// No pointer on the module, on a monitor without the focus.
    pub(crate) fn unfocused() -> Self {
        Self {
            monitor: MonitorFocus::Unfocused,
            ..Self::at_rest()
        }
    }
}

/// The folder of the pinned font that `value`, the variable's, names.
pub(crate) fn font_dir(value: Option<OsString>) -> Outcome<PathBuf> {
    value.map(PathBuf::from).ok_or_else(|| {
        format!(
            "{FONT_VARIABLE} is not set; run the tests in the devShell (`nix develop`), which \
             exports the folder of the pinned font"
        )
    })
}

/// The canvas of the pinned font, loaded once and cloned for each row.
pub(crate) struct Painter {
    canvases: TinySkiaCanvasFactory,
    images: FakeImageStore,
}

/// What a row measures and the image of it, none when it has no area.
pub(crate) struct Drawn {
    size: Size,
    image: Option<Pixmap>,
}

impl Drawn {
    pub(crate) const fn size(&self) -> Size {
        self.size
    }

    pub(crate) const fn image(&self) -> Option<&Pixmap> {
        self.image.as_ref()
    }
}

impl Painter {
    pub(crate) fn new() -> Outcome<Self> {
        let folder = font_dir(std::env::var_os(FONT_VARIABLE))?;
        let canvases =
            TinySkiaCanvasFactory::from_font_dir(&folder).map_err(because(FONT_VARIABLE))?;
        let images = FakeImageStore::default();
        images.set(&ImageSrc::new(COVER), Lookup::Ready(Arc::new(cover())));
        for (src, picture) in [(FACE, face()), (WIDE, wide()), (APP, app_icon())] {
            images.set(&ImageSrc::new(src), Lookup::Ready(Arc::new(picture)));
        }
        embedded_images(&images)?;
        Ok(Self { canvases, images })
    }

    /// The factory, for text drawn outside a module.
    pub(crate) fn canvases(&self) -> TinySkiaCanvasFactory {
        self.canvases.clone()
    }

    /// Draws `scene` as `case` asks: a size pass, then a paint pass at the measured size.
    pub(crate) fn draw(&self, case: &Case, scene: &Scene) -> Outcome<Drawn> {
        self.draw_as(case, &mut Stage::new(scene, &Look::at_rest()))
    }

    /// Draws the row on `stage`, which holds its interaction state.
    pub(crate) fn draw_as(&self, case: &Case, stage: &mut Stage<'_>) -> Outcome<Drawn> {
        let size_pass = Pass::measure(SizeConstraint::new(case.host_width(), None));
        let measured = self.run(stage, size_pass)?;
        let measured_size = *measured.render_tree().rect().size();
        // The bar's surface is what the output gives it, not what its slots measure.
        let (size, height) = if case.module() == "bar" {
            let area = bar_area(stage.scene.bar().edge().unwrap_or_default());
            (area, Some(area.height()))
        } else {
            (measured_size, None)
        };
        match case.content() {
            Content::Module => {
                let width = case.host_width().unwrap_or_else(|| size.width());
                let extent = Extent {
                    size,
                    width,
                    height,
                };
                self.draw_module(stage, extent)
            }
            Content::OpenPopup => self.draw_popup(&measured),
        }
    }

    /// Paints the module at its measured size, its constraint pinned to the extent's width.
    fn draw_module(&self, stage: &mut Stage<'_>, extent: Extent) -> Outcome<Drawn> {
        let Extent {
            size,
            width,
            height,
        } = extent;
        if size.width() == 0 || size.height() == 0 {
            return Ok(Drawn { size, image: None });
        }
        let bounds = Rect::new(Position::new(0, 0), size);
        let constraint = SizeConstraint::new(Some(width), height);
        let outcome = self.run(stage, Pass::paint(bounds, constraint))?;
        let (buffer, _) = outcome.buffer().ok_or("nothing was painted")?;
        let image = Some(pixmap(buffer)?);
        Ok(Drawn { size, image })
    }

    fn draw_popup(&self, outcome: &RenderOutcome) -> Outcome<Drawn> {
        let popup = outcome.popup_layout().ok_or("the popup is not open")?;
        let mut canvases = self.canvases();
        let (buffer, _) = paint_floating(popup.node(), &mut canvases, Scale::new(1.0))
            .ok_or("the popup has no area")?;
        let image = pixmap(&buffer)?;
        let size = Size::new(image.width(), image.height());
        Ok(Drawn {
            size,
            image: Some(image),
        })
    }

    /// Runs one pass of the pipeline over `stage`.
    pub(crate) fn run(&self, stage: &mut Stage<'_>, pass: Pass<'_>) -> Outcome<RenderOutcome> {
        let monitor = MonitorId::new("DP-1");
        let mut canvases = self.canvases();
        let [tree, popup, panel, tooltip] = &mut stage.engines;
        let context = LayoutContext {
            monitor_id: &monitor,
            scale: pass.scale,
            bar_view: stage.scene.bar(),
            tree_role: stage.scene.tree_role(),
            style_resolver: stage.styles.as_ref(),
            images: &self.images,
            child_errors: &HashMap::new(),
            current_bounds: pass.bounds,
            current_constraint: pass.constraint,
            current_child_sizes: pass.child_sizes,
            scroll_positions: &mut cranky_module_runtime::domain::ScrollPositions::default(),
            interaction_context: Some(stage.interaction.clone()),
            canvas_factory: &mut canvases,
            layout_engine: tree,
            popup_layout_engine: popup,
            panel_layout_engine: panel,
            tooltip_layout_engine: tooltip,
        };
        process_monitor(&mut stage.pipeline, stage.scene.module(), context)
            .ok_or_else(|| "the pipeline rendered nothing".to_owned())
    }
}

/// The size a module is painted at and the constraint it is painted under.
#[derive(Clone, Copy)]
struct Extent {
    size: Size,
    width: u32,
    height: Option<u32>,
}

/// What one pass is given: where to paint, the constraint, the scale and the children's sizes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Pass<'a> {
    bounds: Option<Rect>,
    constraint: SizeConstraint,
    scale: Scale,
    child_sizes: Option<&'a ChildSizesMap>,
}

impl<'a> Pass<'a> {
    /// A size pass under `constraint`, at scale 1: it lays out and paints nothing.
    pub(crate) const fn measure(constraint: SizeConstraint) -> Self {
        Self {
            bounds: None,
            constraint,
            scale: Scale::new(1.0),
            child_sizes: None,
        }
    }

    /// A pass that paints into `bounds` under `constraint`, at scale 1.
    pub(crate) const fn paint(bounds: Rect, constraint: SizeConstraint) -> Self {
        Self {
            bounds: Some(bounds),
            ..Self::measure(constraint)
        }
    }

    /// This pass at `scale`.
    pub(crate) const fn zoomed(mut self, scale: Scale) -> Self {
        self.scale = scale;
        self
    }

    /// This pass with the sizes the embedded modules reported.
    pub(crate) const fn with_children(mut self, sizes: &'a ChildSizesMap) -> Self {
        self.child_sizes = Some(sizes);
        self
    }
}

/// What the passes of one module share.
pub(crate) struct Stage<'a> {
    scene: &'a Scene,
    styles: Arc<dyn StyleResolverPort>,
    interaction: InteractionContext,
    pipeline: RenderPipeline,
    engines: [TaffyLayoutAdapter; 4],
}

impl<'a> Stage<'a> {
    /// The passes of `scene` under the pointer and focus of `look`.
    pub(crate) fn new(scene: &'a Scene, look: &Look) -> Self {
        let nodes = InteractedNodes::new(look.hovered.clone(), None, look.focused.clone());
        let interaction = InteractionContext::new(nodes, look.monitor)
            .with_bar_edge(scene.bar().edge().unwrap_or_default());
        Self {
            scene,
            styles: style_resolver(&scene.module().style_sheets(), &scene.environment()),
            interaction,
            pipeline: RenderPipeline::new(),
            engines: std::array::from_fn(|_| TaffyLayoutAdapter::default()),
        }
    }
}

/// The painted `buffer`, premultiplied BGRA, as a premultiplied RGBA pixmap.
pub(crate) fn pixmap(buffer: &RenderBuffer) -> Outcome<Pixmap> {
    let size = *buffer.size();
    let data: Vec<u8> = buffer
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[blue, green, red, alpha]| [red, green, blue, alpha])
        .collect();
    let extent = IntSize::from_wh(size.width(), size.height()).ok_or("an empty buffer")?;
    Pixmap::from_vec(data, extent).ok_or_else(|| "a buffer of the wrong length".to_owned())
}

/// Gives `images` every built-in picture, read and decoded as the bar's own store does it.
fn embedded_images(images: &FakeImageStore) -> Outcome {
    block_on(async {
        let store = LoadingImageStore::new(Arc::new(SystemFetcher::new(Vec::new())));
        for name in cranky_embedded::images::file_names() {
            let src = ImageSrc::new(format!("embedded:{name}"));
            let found = loaded(&store, &src).await?;
            images.set(&src, found);
        }
        Ok(())
    })
}

/// What `store` has for `src` once it has ended loading it.
async fn loaded(store: &LoadingImageStore, src: &ImageSrc) -> Outcome<Lookup> {
    let mut settled = store.settled();
    let mut found = store.lookup(src);
    while found == Lookup::Pending {
        settled
            .changed()
            .await
            .map_err(because("the image store"))?;
        found = store.lookup(src);
    }
    Ok(found)
}

/// The cover every player points at: a gradient of 64 by 64 pixels.
fn cover() -> Picture {
    let pixels: Vec<u8> = (0_u8..64)
        .flat_map(|y| (0_u8..64).map(move |x| (x, y)))
        .flat_map(|(x, y)| [x.saturating_mul(4), y.saturating_mul(4), 160, 255])
        .collect();
    Picture::new(BinaryData::new(pixels), Size::new(64, 64))
}

/// A picture of `width` by `height` whose pixel at a place is what `colour` says.
fn drawn((width, height): (u8, u8), colour: impl Fn(u8, u8) -> [u8; 3]) -> Picture {
    let pixels: Vec<u8> = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            let [red, green, blue] = colour(x, y);
            [red, green, blue, 255]
        })
        .collect();
    let size = Size::new(width.into(), height.into());
    Picture::new(BinaryData::new(pixels), size)
}

/// A portrait: a head and shoulders over a gradient.
fn face() -> Picture {
    drawn((128, 128), |x, y| {
        let head = x.abs_diff(64) < 26 && y.abs_diff(48) < 26;
        let shoulders = x.abs_diff(64) < 42 && y > 90;
        match (head, shoulders) {
            (true, _) => [240, 200, 170],
            (_, true) => [60, 70, 90],
            _ => [x, y, 160],
        }
    })
}

/// A screenshot, wider than it is high: two lines of text on a gradient.
fn wide() -> Picture {
    drawn((128, 72), |x, y| {
        let line = x > 8 && ((10..18).contains(&y) && x < 64 || (28..36).contains(&y) && x < 96);
        if line {
            [240, 240, 240]
        } else {
            [40, x.saturating_add(100), 90]
        }
    })
}

/// An app's icon: a white triangle on blue.
fn app_icon() -> Picture {
    drawn((128, 128), |x, y| {
        let inside = (24..100).contains(&y) && x.abs_diff(64) < y.saturating_sub(24) / 2;
        if inside {
            [255, 255, 255]
        } else {
            [42, 171, 238]
        }
    })
}
