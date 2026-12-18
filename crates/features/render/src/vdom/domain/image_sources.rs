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

/// Whether any image of the tree, floating content included, is named by a source.
#[must_use]
pub fn has_image_sources(vnode: &VNode) -> bool {
    let own = matches!(vnode.kind, VNodeKind::Image { src: Some(_), .. });
    own || children_of(&vnode.kind).iter().any(has_image_sources)
        || vnode.tooltip.as_deref().is_some_and(has_image_sources)
        || vnode
            .popup
            .as_ref()
            .is_some_and(|popup| has_image_sources(popup.content()))
        || vnode
            .panel
            .as_ref()
            .is_some_and(|panel| has_image_sources(panel.content()))
}

/// `vnode` with every image named by a source given the pixels `store` has for it (none while it
/// loads or after it failed), and what the store answered for each.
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
    resolve_kind(&mut result.kind, store, uses);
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

/// Resolves the image `kind` is, or the children of the container it is.
fn resolve_kind(kind: &mut VNodeKind, store: &dyn ImageStorePort, uses: &mut ImageUses) {
    match kind {
        VNodeKind::Flex { children } | VNodeKind::Grid { children } => {
            for child in children.iter_mut() {
                *child = resolve(child, store, uses);
            }
        }
        VNodeKind::Image {
            data,
            pixel_size,
            src,
        } => {
            if let Some(source) = src.take() {
                (*data, *pixel_size) = pixels(&source, store, uses);
            }
        }
        _ => {}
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
        assert!(has_image_sources(&tree));

        let (resolved, uses) = resolve_image_sources(&tree, &store);
        assert!(!has_image_sources(&resolved));
        assert_eq!(uses.len(), 3);
        let tooltip = first_child(&resolved).tooltip().unwrap();
        assert_eq!(picture_of(tooltip).0, vec![9, 8, 7, 6]);
        let popup = resolved.popup().unwrap().content();
        assert_eq!(picture_of(first_child(popup)).0, vec![9, 8, 7, 6]);
        let panel = resolved.panel().unwrap().content();
        assert_eq!(picture_of(first_child(panel)).0, vec![9, 8, 7, 6]);
    }

    #[test]
    fn pixel_images_are_left_alone() {
        let tree = flex(vec![VNode::new_image(
            ImageContent::new(vec![1, 2, 3, 4], Size::new(1, 1)),
            ElementSelectors::default(),
            None,
        )]);
        assert!(!has_image_sources(&tree));
        let (resolved, uses) = resolve_image_sources(&tree, &Store::new(&[]));
        assert_eq!(resolved, tree);
        assert_eq!(uses, ImageUses::new());
    }
}
