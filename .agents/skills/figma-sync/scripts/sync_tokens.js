// Sync the tokens of base.css into the variables and the focus-ring paint style.
// Run with `use_figma`, with __TOKENS__ replaced by the output of tokens.py and
// __MODE__ by "plan" (report, write nothing) or "apply".
// It writes only what it tagged; everything else is reported and left.
const TOKENS = __TOKENS__;
const APPLY = "__MODE__" === "apply";
const PREFIX = "cranky-sync:";
const COLLECTION = "base.css";

const report = { created: [], updated: [], deleted: [], left: [], mismatched: [] };
const short = (token) => token.slice(2);
const tagOf = (item) => (item.description.startsWith(PREFIX) ? item.description.slice(PREFIX.length) : null);
const rgb = (hex) => ({
  r: parseInt(hex.slice(1, 3), 16) / 255,
  g: parseInt(hex.slice(3, 5), 16) / 255,
  b: parseInt(hex.slice(5, 7), 16) / 255,
});
const close = (a, b) => Math.abs(a - b) < 0.002;
const same = (type, held, value) => {
  if (type !== "COLOR") return held === value;
  const want = rgb(value);
  return held && "r" in held && ["r", "g", "b"].every((c) => close(held[c], want[c])) && close(held.a ?? 1, 1);
};
const scopes = (token, type) => {
  if (type === "COLOR") return ["ALL_FILLS", "STROKE_COLOR"];
  if (type === "STRING") return ["FONT_FAMILY"];
  if (token.startsWith("--space-")) return ["GAP"];
  if (token.startsWith("--radius-")) return ["CORNER_RADIUS"];
  if (token.startsWith("--text-")) return ["FONT_SIZE"];
  if (token === "--border-width") return ["STROKE_FLOAT"];
  return ["WIDTH_HEIGHT"];
};

let collection = (await figma.variables.getLocalVariableCollectionsAsync()).find((c) => c.name === COLLECTION);
if (!collection && APPLY) {
  collection = figma.variables.createVariableCollection(COLLECTION);
  collection.renameMode(collection.modes[0].modeId, "Value");
}
const mode = collection && collection.modes[0].modeId;
const held = collection
  ? (await figma.variables.getLocalVariablesAsync()).filter((v) => v.variableCollectionId === collection.id)
  : [];

// A variable is the original of a token when its tag and its name agree.
const originals = {};
for (const variable of held) {
  const token = tagOf(variable);
  if (token === null) report.left.push(`${variable.name}: not created by the sync`);
  else if (short(token) !== variable.name) report.left.push(`${variable.name}: a copy of ${token}`);
  else originals[token] = variable;
}

for (const [token, spec] of Object.entries(TOKENS)) {
  if (spec.type === "GRADIENT") continue;
  let variable = originals[token];
  if (!variable) {
    if (held.some((v) => v.name === short(token))) {
      report.mismatched.push(`${token}: an untagged variable holds its name`);
      continue;
    }
    report.created.push(token);
    if (!APPLY) continue;
    variable = figma.variables.createVariable(short(token), collection, spec.type);
    variable.description = PREFIX + token;
    variable.scopes = scopes(token, spec.type);
    variable.setVariableCodeSyntax("WEB", `var(${token})`);
    variable.setValueForMode(mode, spec.type === "COLOR" ? rgb(spec.value) : spec.value);
    originals[token] = variable;
  } else if (variable.resolvedType !== spec.type) {
    report.mismatched.push(`${token}: is ${variable.resolvedType}, base.css says ${spec.type}`);
  } else if (!same(spec.type, variable.valuesByMode[mode], spec.value)) {
    report.updated.push(token);
    if (APPLY) variable.setValueForMode(mode, spec.type === "COLOR" ? rgb(spec.value) : spec.value);
  }
}

// Gradients cannot be variables: each is a paint style with stops bound to the colour variables.
const styles = await figma.getLocalPaintStylesAsync();
for (const [token, spec] of Object.entries(TOKENS)) {
  if (spec.type !== "GRADIENT") continue;
  if (spec.angle !== 45) throw new Error(`${token}: only 45deg is mapped, got ${spec.angle}deg`);
  let style = styles.find((s) => tagOf(s) === token && s.name === short(token));
  const bound = style && style.paints[0] && style.paints[0].gradientStops;
  const current = bound && spec.stops.every((stop, i) => bound[i]?.boundVariables?.color?.id === originals[stop]?.id);
  if (current) continue;
  if (!style && styles.some((s) => s.name === short(token))) {
    report.mismatched.push(`${token}: an untagged style holds its name`);
    continue;
  }
  report[style ? "updated" : "created"].push(token);
  if (!APPLY) continue;
  if (!style) {
    style = figma.createPaintStyle();
    style.name = short(token);
    style.description = PREFIX + token;
  }
  style.paints = [{
    type: "GRADIENT_LINEAR",
    gradientTransform: [[0.5, -0.5, 0.5], [0.5, 0.5, 0]],
    gradientStops: spec.stops.map((stop, position) => ({
      position,
      color: { ...rgb(TOKENS[stop].value), a: 1 },
      boundVariables: { color: { type: "VARIABLE_ALIAS", id: originals[stop].id } },
    })),
  }];
}

// Delete only originals whose token is gone and that nothing uses.
const gone = Object.entries(originals).filter(([token]) => !(token in TOKENS));
const goneStyles = styles.filter((s) => tagOf(s) !== null && short(tagOf(s)) === s.name && !(tagOf(s) in TOKENS));
if (gone.length || goneStyles.length) {
  const used = new Set();
  const note = (value) => {
    if (Array.isArray(value)) value.forEach(note);
    else if (value && typeof value === "object") {
      if (value.type === "VARIABLE_ALIAS") used.add(value.id);
      else Object.values(value).forEach(note);
    }
  };
  const usedStyles = new Set();
  for (const page of figma.root.children) {
    await page.loadAsync();
    for (const node of page.findAll(() => true)) {
      note(node.boundVariables);
      for (const field of ["fills", "strokes"]) {
        if (Array.isArray(node[field])) node[field].forEach((paint) => note(paint.boundVariables));
      }
      for (const field of ["fillStyleId", "strokeStyleId"]) {
        if (typeof node[field] === "string") usedStyles.add(node[field]);
      }
    }
  }
  for (const style of [...styles, ...(await figma.getLocalTextStylesAsync())]) {
    note(style.boundVariables);
    (style.paints || []).forEach((paint) => (paint.gradientStops || []).forEach((stop) => note(stop.boundVariables)));
  }
  for (const variable of held) note(variable.valuesByMode);
  for (const style of goneStyles) {
    if (usedStyles.has(style.id)) report.left.push(`${style.name}: token gone, but a layer uses the style`);
    else {
      report.deleted.push(tagOf(style));
      if (APPLY) style.remove();
    }
  }
  for (const [token, variable] of gone) {
    if (used.has(variable.id)) report.left.push(`${variable.name}: token gone, but still used`);
    else {
      report.deleted.push(token);
      if (APPLY) variable.remove();
    }
  }
}

// Read the values back against base.css.
if (APPLY) {
  for (const [token, spec] of Object.entries(TOKENS)) {
    if (spec.type === "GRADIENT" || !originals[token]) continue;
    const value = (await figma.variables.getVariableByIdAsync(originals[token].id)).valuesByMode[mode];
    if (!same(spec.type, value, spec.value)) report.mismatched.push(`${token}: read back differs`);
  }
}
return { mode: APPLY ? "apply" : "plan", tokens: Object.keys(TOKENS).length, ...report };
