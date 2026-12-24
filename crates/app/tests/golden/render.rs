//! A row drawn by the render pipeline: script, `VNode`, taffy layout and the tiny-skia canvas.

use crate::case::{Case, Content};
use crate::scene::Scene;
use crate::signals::media::COVER;
use crate::support::{Outcome, because};
use cranky::app::style_resolver;
use cranky_canvas::adapters::tiny_skia::TinySkiaCanvasFactory;
use cranky_images::domain::picture::{Lookup, Picture};
use cranky_images::domain::source::ImageSrc;
use cranky_module_runtime::domain::{LayoutContext, RenderOutcome, RenderPipeline, paint_floating};
use cranky_module_runtime::test_support::{FakeImageStore, process_monitor};
use cranky_primitives::geometry::{Position, Rect, Scale, Size};
use cranky_primitives::render::RenderBuffer;
use cranky_primitives::{BinaryData, MonitorFocus, MonitorId, SizeConstraint};
use cranky_render::layout_engine::adapters::taffy::TaffyLayoutAdapter;
use cranky_render::styling::ports::StyleResolverPort;
use cranky_render::vdom::domain::{InteractedNodes, InteractionContext};
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use tiny_skia::{IntSize, Pixmap};

const FONT_VARIABLE: &str = "CRANKY_GOLDEN_FONT_DIR";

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
        Ok(Self { canvases, images })
    }

    /// The factory, for text drawn outside a module.
    pub(crate) fn canvases(&self) -> TinySkiaCanvasFactory {
        self.canvases.clone()
    }

    /// Draws `scene` as `case` asks: a size pass, then a paint pass at the measured size.
    pub(crate) fn draw(&self, case: &Case, scene: &Scene) -> Outcome<Drawn> {
        let styles = style_resolver(scene.module().styles(), &scene.environment());
        let mut stage = Stage::new(scene, styles);
        let size_pass = Pass {
            bounds: None,
            constraint: SizeConstraint::new(case.host_width(), None),
        };
        let measured = self.run(&mut stage, size_pass)?;
        let size = *measured.render_tree().rect().size();
        match case.content() {
            Content::Module => {
                let width = case.host_width().unwrap_or_else(|| size.width());
                self.draw_module(&mut stage, Extent { size, width })
            }
            Content::OpenPopup => self.draw_popup(&measured),
        }
    }

    /// Paints the module at its measured size, its constraint pinned to the extent's width.
    fn draw_module(&self, stage: &mut Stage<'_>, extent: Extent) -> Outcome<Drawn> {
        let Extent { size, width } = extent;
        if size.width() == 0 || size.height() == 0 {
            return Ok(Drawn { size, image: None });
        }
        let paint_pass = Pass {
            bounds: Some(Rect::new(Position::new(0, 0), size)),
            constraint: SizeConstraint::new(Some(width), None),
        };
        let outcome = self.run(stage, paint_pass)?;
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

    fn run(&self, stage: &mut Stage<'_>, pass: Pass) -> Outcome<RenderOutcome> {
        let monitor = MonitorId::new("DP-1");
        let mut canvases = self.canvases();
        let [tree, popup, panel, tooltip] = &mut stage.engines;
        let context = LayoutContext {
            monitor_id: &monitor,
            scale: Scale::new(1.0),
            bar_view: stage.scene.bar(),
            style_resolver: stage.styles.as_ref(),
            images: &self.images,
            child_errors: &HashMap::new(),
            current_bounds: pass.bounds,
            current_constraint: pass.constraint,
            current_child_sizes: None,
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

/// The size a module measured and the width it is painted under.
#[derive(Clone, Copy)]
struct Extent {
    size: Size,
    width: u32,
}

/// The bounds and constraint of one pass.
#[derive(Clone, Copy)]
struct Pass {
    bounds: Option<Rect>,
    constraint: SizeConstraint,
}

/// What both passes of one row share.
struct Stage<'a> {
    scene: &'a Scene,
    styles: Arc<dyn StyleResolverPort>,
    interaction: InteractionContext,
    pipeline: RenderPipeline,
    engines: [TaffyLayoutAdapter; 4],
}

impl<'a> Stage<'a> {
    fn new(scene: &'a Scene, styles: Arc<dyn StyleResolverPort>) -> Self {
        let nodes = InteractedNodes::new(None, None, None);
        let interaction =
            InteractionContext::new(nodes, MonitorFocus::Focused).with_bar_edge(scene.bar().edge());
        Self {
            scene,
            styles,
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

/// The cover every player points at: a gradient of 64 by 64 pixels.
fn cover() -> Picture {
    let pixels: Vec<u8> = (0_u8..64)
        .flat_map(|y| (0_u8..64).map(move |x| (x, y)))
        .flat_map(|(x, y)| [x.saturating_mul(4), y.saturating_mul(4), 160, 255])
        .collect();
    Picture::new(BinaryData::new(pixels), Size::new(64, 64))
}
