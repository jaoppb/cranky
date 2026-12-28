//! Gives the images a script named by `src` the pixels the image store has for them.
use super::floating::{PanelSpec, PopupSpec};
use super::kind::VNodeKind;
use super::vnode::VNode;
use cranky_images::domain::picture::{Lookup, Status};
use cranky_images::domain::source::ImageSrc;
use cranky_images::ports::ImageStorePort;
use cranky_primitives::BinaryData;
use cranky_primitives::geometry::Size;

/// The sources of a tree, floating content included, each with what the store had for it.
pub type ImageUses = Vec<(ImageSrc, Status)>;

/// Every source the images of the tree are named by, fallbacks and floating content included.
#[must_use]
pub fn image_sources(vnode: &VNode) -> Vec<ImageSrc> {
    let mut sources = Vec::new();
    collect(vnode, &mut sources);
    sources
}

fn collect(vnode: &VNode, sources: &mut Vec<ImageSrc>) {
    if let VNodeKind::Image { src, fallback, .. } = &vnode.kind {
        sources.extend(src.clone());
        nested(fallback.as_deref(), sources);
    }
    for child in children_of(&vnode.kind) {
        collect(child, sources);
    }
    nested(vnode.tooltip.as_deref(), sources);
    nested(vnode.popup.as_ref().map(PopupSpec::content), sources);
    nested(vnode.panel.as_ref().map(PanelSpec::content), sources);
}

fn nested(vnode: Option<&VNode>, sources: &mut Vec<ImageSrc>) {
    if let Some(vnode) = vnode {
        collect(vnode, sources);
    }
}

/// `vnode` with every image named by a source given the pixels `store` has for it, and what the
/// store answered for each.
///
/// While a source loads or after it failed, its image has no pixels, or is replaced by its
/// fallback node when it has one.
///
/// Asking the store for a source it does not know starts its load.
#[must_use]
pub fn resolve_image_sources(vnode: &VNode, store: &dyn ImageStorePort) -> (VNode, ImageUses) {
    let mut uses = ImageUses::new();
    let resolved = resolve(vnode, store, &mut uses);
    (resolved, uses)
}

fn children_of(kind: &VNodeKind) -> &[VNode] {
    match kind {
        VNodeKind::Flex { children } | VNodeKind::Grid { children } => children,
        _ => &[],
    }
}

fn resolve(vnode: &VNode, store: &dyn ImageStorePort, uses: &mut ImageUses) -> VNode {
    let mut result = vnode.clone();
    if let Some(fallback) = resolve_kind(&mut result.kind, store, uses) {
        return resolve(&fallback, store, uses);
    }
    result.tooltip = result
        .tooltip
        .as_deref()
        .map(|tooltip| Box::new(resolve(tooltip, store, uses)));
    result.popup = result
        .popup
        .as_ref()
        .map(|popup| resolve_popup(popup, store, uses));
    result.panel = result
        .panel
        .as_ref()
        .map(|panel| resolve_panel(panel, store, uses));
    result
}

/// Resolves the image `kind` is, or the children of the container it is; returns the node that
/// takes its place, for an image with a fallback and no picture yet.
fn resolve_kind(
    kind: &mut VNodeKind,
    store: &dyn ImageStorePort,
    uses: &mut ImageUses,
) -> Option<Box<VNode>> {
    match kind {
        VNodeKind::Flex { children } | VNodeKind::Grid { children } => {
            for child in children.iter_mut() {
                *child = resolve(child, store, uses);
            }
            None
        }
        VNodeKind::Image {
            data,
            pixel_size,
            src,
            fallback,
        } => {
            let source = src.take()?;
            (*data, *pixel_size) = pixels(&source, store, uses);
            fallback.take().filter(|_| data.is_empty())
        }
        _ => None,
    }
}

/// The pixels and size `store` has for `source`, empty when it has none yet; records the answer.
fn pixels(
    source: &ImageSrc,
    store: &dyn ImageStorePort,
    uses: &mut ImageUses,
) -> (BinaryData, Size) {
    let (status, pixels) = match store.lookup(source) {
        Lookup::Ready(picture) => (Status::Ready, (picture.data().clone(), picture.size())),
        Lookup::Pending => (Status::Pending, (BinaryData::default(), Size::new(0, 0))),
        Lookup::Failed => (Status::Failed, (BinaryData::default(), Size::new(0, 0))),
    };
    uses.push((source.clone(), status));
    pixels
}

fn resolve_popup(popup: &PopupSpec, store: &dyn ImageStorePort, uses: &mut ImageUses) -> PopupSpec {
    let content = resolve(popup.content(), store, uses);
    PopupSpec::new(Box::new(content))
        .with_anchor(popup.anchor_direction())
        .with_offset(popup.offset())
}

fn resolve_panel(panel: &PanelSpec, store: &dyn ImageStorePort, uses: &mut ImageUses) -> PanelSpec {
    let content = resolve(panel.content(), store, uses);
    PanelSpec::new(Box::new(content))
        .with_layer(panel.layer())
        .with_anchor(panel.anchor())
        .with_margin(*panel.margin())
        .with_exclusive_zone(panel.exclusive_zone())
        .with_keyboard(panel.keyboard())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vdom::domain::floating::{PanelSpec, PopupSpec};
    use crate::vdom::domain::{ElementSelectors, ImageContent, Interactions};
    use cranky_images::domain::picture::Picture;
    use std::collections::HashMap;
    use std::sync::Arc;
    use tokio::sync::watch;

    struct Store {
        answers: HashMap<ImageSrc, Lookup>,
        settled: watch::Sender<u64>,
    }

    impl Store {
        fn new(answers: &[(&str, Lookup)]) -> Self {
            let answers = answers
                .iter()
                .map(|(src, lookup)| (ImageSrc::new(*src), lookup.clone()))
                .collect();
            Self {
                answers,
                settled: watch::channel(0).0,
            }
        }
    }

    impl ImageStorePort for Store {
        fn lookup(&self, src: &ImageSrc) -> Lookup {
            self.answers.get(src).cloned().unwrap_or(Lookup::Pending)
        }

        fn status(&self, _src: &ImageSrc) -> Status {
            Status::Absent
        }

        fn settled(&self) -> watch::Receiver<u64> {
            self.settled.subscribe()
        }
    }

    fn ready() -> Lookup {
        let data = BinaryData::new(vec![9, 8, 7, 6]);
        Lookup::Ready(Arc::new(Picture::new(data, Size::new(1, 1))))
    }

    fn image(src: &str) -> VNode {
        VNode::new_image(
            ImageContent::from_src(ImageSrc::new(src)),
            ElementSelectors::default(),
            None,
        )
    }

    fn flex(children: Vec<VNode>) -> VNode {
        VNode::new_flex(
            children,
            ElementSelectors::default(),
            Interactions::default(),
        )
    }

    /// The pixels and source of the image `vnode` is.
    fn picture_of(vnode: &VNode) -> (Vec<u8>, Size, Option<ImageSrc>) {
        let VNodeKind::Image {
            data,
            pixel_size,
            src,
            ..
        } = vnode.kind()
        else {
            panic!("not an image");
        };
        (data.as_slice().to_vec(), *pixel_size, src.clone())
    }

    fn first_child(vnode: &VNode) -> &VNode {
        children_of(vnode.kind()).first().unwrap()
    }

    #[test]
    fn a_ready_source_becomes_pixels_without_its_source() {
        let store = Store::new(&[("/a.png", ready())]);
        let (tree, uses) = resolve_image_sources(&image("/a.png"), &store);
        assert_eq!(picture_of(&tree), (vec![9, 8, 7, 6], Size::new(1, 1), None));
        assert_eq!(uses, vec![(ImageSrc::new("/a.png"), Status::Ready)]);
    }

    #[test]
    fn a_pending_and_a_failed_source_become_empty() {
        let store = Store::new(&[("/p.png", Lookup::Pending), ("/f.png", Lookup::Failed)]);
        let tree = flex(vec![image("/p.png"), image("/f.png")]);
        let (resolved, uses) = resolve_image_sources(&tree, &store);
        let children = children_of(resolved.kind());
        for child in children {
            assert_eq!(picture_of(child), (Vec::new(), Size::new(0, 0), None));
        }
        assert_eq!(
            uses,
            vec![
                (ImageSrc::new("/p.png"), Status::Pending),
                (ImageSrc::new("/f.png"), Status::Failed)
            ]
        );
    }

    fn image_with_fallback(src: &str) -> VNode {
        let fallback = flex(vec![image("/glyph.png")]);
        let content = ImageContent::from_src(ImageSrc::new(src)).with_fallback(fallback);
        VNode::new_image(content, ElementSelectors::default(), None)
    }

    #[test]
    fn a_fallback_stands_in_while_the_source_is_pending_or_failed() {
        let store = Store::new(&[("/f.png", Lookup::Failed), ("/glyph.png", ready())]);
        for src in ["/pending.png", "/f.png"] {
            let (resolved, uses) = resolve_image_sources(&image_with_fallback(src), &store);
            let glyph = picture_of(first_child(&resolved));
            assert_eq!(glyph.0, vec![9, 8, 7, 6], "{src}");
            assert_eq!(uses[0].0, ImageSrc::new(src));
            assert_eq!(uses.len(), 2, "the fallback's own source is reported too");
        }
    }

    #[test]
    fn a_ready_source_drops_its_fallback() {
        let store = Store::new(&[("/a.png", ready())]);
        let (resolved, uses) = resolve_image_sources(&image_with_fallback("/a.png"), &store);
        assert_eq!(resolved.tag(), image("/a.png").tag());
        assert_eq!(picture_of(&resolved).0, vec![9, 8, 7, 6]);
        assert!(matches!(
            resolved.kind(),
            VNodeKind::Image { fallback: None, .. }
        ));
        assert_eq!(uses.len(), 1);
    }

    #[test]
    fn sources_in_floating_content_are_resolved_and_reported() {
        let store = Store::new(&[("/a.png", ready())]);
        let tooltip = image("/a.png");
        let tipped = VNode::new_image(
            ImageContent::new(vec![1, 1, 1, 1], Size::new(1, 1)),
            ElementSelectors::default(),
            Some(Box::new(tooltip)),
        );
        let popup = flex(vec![image("/a.png")]);
        let panel = flex(vec![image("/a.png")]);
        let tree = flex(vec![tipped])
            .with_popup(PopupSpec::new(Box::new(popup)))
            .with_panel(PanelSpec::new(Box::new(panel)));
        assert_eq!(image_sources(&tree).len(), 3);

        let (resolved, uses) = resolve_image_sources(&tree, &store);
        assert_eq!(image_sources(&resolved), []);
        assert_eq!(uses.len(), 3);
        let tooltip = first_child(&resolved).tooltip().unwrap();
        assert_eq!(picture_of(tooltip).0, vec![9, 8, 7, 6]);
        let popup = resolved.popup().unwrap().content();
        assert_eq!(picture_of(first_child(popup)).0, vec![9, 8, 7, 6]);
        let panel = resolved.panel().unwrap().content();
        assert_eq!(picture_of(first_child(panel)).0, vec![9, 8, 7, 6]);
    }

    #[test]
    fn a_fallbacks_source_is_one_of_the_trees() {
        let nested = VNode::new_image(
            ImageContent::from_src(ImageSrc::new("/a.png")).with_fallback(image("/b.png")),
            ElementSelectors::default(),
            None,
        );
        assert_eq!(
            image_sources(&nested),
            [ImageSrc::new("/a.png"), ImageSrc::new("/b.png")]
        );
    }

    #[test]
    fn pixel_images_are_left_alone() {
        let tree = flex(vec![VNode::new_image(
            ImageContent::new(vec![1, 2, 3, 4], Size::new(1, 1)),
            ElementSelectors::default(),
            None,
        )]);
        assert_eq!(image_sources(&tree), []);
        let (resolved, uses) = resolve_image_sources(&tree, &Store::new(&[]));
        assert_eq!(resolved, tree);
        assert_eq!(uses, ImageUses::new());
    }
}
