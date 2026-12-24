//! The page of the gallery: plain HTML and CSS, opened from disk.

use super::{Entry, Extras};
use crate::case::Check;
use crate::inputs::INPUTS;
use crate::shot::Shot;

const HEAD: &str = "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
<title>Cranky golden images</title>\n<style>\n\
body { background: #1a1b26; color: #c0caf5; font-family: monospace; margin: 2rem; }\n\
figure { border-top: 1px solid #414868; margin: 0; padding: 1rem 0; }\n\
figcaption { color: #a9b1d6; margin-bottom: 0.5rem; }\n\
img { vertical-align: top; margin-right: 1rem; outline: 1px dashed #565f89; }\n\
</style>\n</head>\n<body>\n<h1>Cranky golden images</h1>\n";

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The inputs the approved table gives the case.
fn inputs(entry: &Entry) -> &'static str {
    let wanted = (entry.case.module(), entry.case.name());
    INPUTS
        .iter()
        .find(|(module, name, _)| (*module, *name) == wanted)
        .map_or("", |(_, _, inputs)| inputs)
}

fn pictures(entry: &Entry) -> String {
    if entry.case.check() == Check::DrawsNothing {
        return "<em>draws nothing</em>".to_owned();
    }
    let tags = entry.images.iter().map(|(orientation, _)| {
        let source = entry.case.reference(*orientation);
        let label = escaped(&entry.case.row(*orientation));
        format!("<img src=\"images/{source}\" alt=\"{label}\">")
    });
    tags.collect()
}

fn figure(entry: &Entry) -> String {
    format!(
        "<figure>\n<figcaption><strong>{}</strong> ({:?}): {}</figcaption>\n{}\n</figure>\n",
        entry.case.name(),
        entry.case.host(),
        escaped(inputs(entry)),
        pictures(entry)
    )
}

/// A section of images beyond the cases, each captioned with its reference.
fn extras(heading: &str, shots: &[Shot]) -> String {
    let figures = shots.iter().map(|shot| {
        let source = shot.reference();
        format!(
            "<figure>\n<figcaption>{source}</figcaption>\n\
             <img src=\"images/{source}\" alt=\"{source}\">\n</figure>\n"
        )
    });
    format!("<h2>{heading}</h2>\n{}", figures.collect::<String>())
}

/// The whole page: the composed images, the modules and cases, then the pointer states.
pub(super) fn page(entries: &[Entry], shots: &Extras) -> String {
    let mut body = HEAD.to_owned();
    body.push_str(&extras("composed", &shots.composed));
    for module in entries.chunk_by(|left, right| left.case.module() == right.case.module()) {
        let name = module.first().map_or("", |entry| entry.case.module());
        body.extend(["<h2>", name, "</h2>\n"]);
        body.extend(module.iter().map(figure));
    }
    body.push_str(&extras("pointer states", &shots.pointer));
    body.push_str("</body>\n</html>\n");
    body
}
