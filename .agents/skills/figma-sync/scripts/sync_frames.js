// Sync the reference frames with the gallery.
// Run with `use_figma`, with __MANIFEST__ replaced by the output of frames.py and
// __MODE__ by "plan" (report, write nothing) or "apply".
// It writes only frames it tagged; `upload` lists the frames whose image is stale.
const MANIFEST = "__MANIFEST__";
const APPLY = "__MODE__" === "apply";
const PREFIX = "cranky-sync:";
const PAGES = ["Bar", "Status", "Panels"];

const report = { created: [], deleted: [], upload: [], left: [] };
const wanted = new Map(MANIFEST.split(";").map((line) => {
  const [identity, size, hash] = line.split(" ");
  const [width, height] = size.split("x").map(Number);
  return [identity, { width, height, hash }];
}));

const sections = {};
const tagged = new Map();
for (const page of figma.root.children.filter((p) => PAGES.includes(p.name))) {
  await page.loadAsync();
  for (const section of page.children.filter((n) => n.type === "SECTION")) sections[section.name] = section;
  for (const frame of page.findAll((n) => n.type === "FRAME" && n.name.startsWith(PREFIX))) {
    const identity = frame.name.slice(PREFIX.length);
    tagged.set(identity, [...(tagged.get(identity) || []), frame]);
  }
}
const modules = new Set([...wanted.keys()].map((identity) => identity.split("/")[0]));
for (const name of Object.keys(sections)) {
  if (!modules.has(name)) report.left.push(`section ${name}: its module is gone`);
}

const hashOf = (frame) => (Array.isArray(frame.fills) && frame.fills[0]?.imageHash) || "";

for (const [identity, frames] of tagged) {
  if (frames.length > 1) {
    report.left.push(`${identity}: ${frames.length} frames carry this tag`);
  } else if (!wanted.has(identity)) {
    report.deleted.push(identity);
    if (APPLY) frames[0].remove();
  }
}

for (const [identity, spec] of wanted) {
  const frames = tagged.get(identity) || [];
  if (frames.length > 1) continue;
  let frame = frames[0];
  if (!frame) {
    const section = sections[identity.split("/")[0]];
    if (!section) {
      report.left.push(`${identity}: no section for its module`);
      continue;
    }
    report.created.push(identity);
    if (!APPLY) continue;
    frame = figma.createFrame();
    frame.name = PREFIX + identity;
    frame.fills = [];
    const right = Math.max(0, ...section.children.map((n) => n.x + n.width));
    section.appendChild(frame);
    frame.resize(spec.width, spec.height);
    frame.x = right + 40;
    frame.y = 40;
    section.resizeWithoutConstraints(
      Math.max(section.width, frame.x + spec.width + 40),
      Math.max(section.height, frame.y + spec.height + 40),
    );
  } else if (frame.width !== spec.width || frame.height !== spec.height) {
    if (APPLY) frame.resize(spec.width, spec.height);
    report.upload.push(`${identity} ${frame.id}`);
    continue;
  }
  if (!hashOf(frame).startsWith(spec.hash)) report.upload.push(`${identity} ${frame.id}`);
}
return { mode: APPLY ? "apply" : "plan", images: wanted.size, ...report };
