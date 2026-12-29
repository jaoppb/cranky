# Brand

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="brand/lockup-dark.svg">
  <img src="brand/lockup-light.svg" alt="Cranky" width="328">
</picture>

Cranky's built-in look is called **Blunt block**: near-black, square, built from solid blocks, with one loud colour and a short temper. This page says what it is made of, so that a module, a document or a terminal can match it.

It is a default, not a rule. Every colour, font and shape is a line of CSS you are free to replace (see "Customising a builtin" in the [README](../README.md)), and nothing here limits what your own modules look like. A second built-in theme, Rusted machine, is planned for v0.26.0 and gets its own part of this page when it ships.

## Personality

Cranky is a blunt tool. It states what is, does not decorate it and does not apologise for it. A bone-white block names a thing, a rust block says "this one, now", and everything else stays out of the way.

## Logo

The mark is a square cog with eight teeth, two brows and a flat mouth cut out. The wordmark is `CRANKY.` in Martian Mono ExtraBold capitals, with a square rust full stop.

| File | What it is | Use it on |
| --- | --- | --- |
| [`cog-dark.svg`](brand/cog-dark.svg) | the cog in rust `#ff5a1f` | a dark ground |
| [`cog-light.svg`](brand/cog-light.svg) | the cog in darker rust `#c63d0a` | a light ground |
| [`wordmark-dark.svg`](brand/wordmark-dark.svg), [`wordmark-light.svg`](brand/wordmark-light.svg) | the wordmark alone | dark, light |
| [`lockup-dark.svg`](brand/lockup-dark.svg), [`lockup-light.svg`](brand/lockup-light.svg) | the cog beside the wordmark | dark, light |
| [`avatar.svg`](brand/avatar.svg), `avatar.png` | the cog on `#0c0c0d`, 512 px square | a profile picture |
| [`social-preview.svg`](brand/social-preview.svg), `social-preview.png` | the lockup and the tagline, 1280 by 640 px | a link preview |

- The cut-outs are holes, so the ground shows through them. On the brand's own black that ground is `#0c0c0d`.
- The cog is drawn on an 8 by 8 grid. At 16, 24 and 32 px every edge but the slant of the brows lands on a whole pixel, so prefer those sizes and their multiples.
- One colour is allowed where two are not possible: fill the whole cog, or the whole wordmark, with a single colour.
- Never rounded, never tilted, never smiling. Do not redraw, outline, stretch or shade it.
- The wordmark is outlines, not text: the files need no font installed.

**Licence.** The logo files are under the [MIT licence](../LICENSE), like the code. Please do not use them to pass another project, or a changed Cranky, off as this one. The letters of the wordmark and of the tagline are outlines of [Martian Mono](https://github.com/evilmartians/mono) 1.1.0 (Std ExtraBold) by Evil Martians, used under the [SIL Open Font License 1.1](https://openfontlicense.org/); the full stop is drawn square.

## Colour

The values are the custom properties at the top of [`assets/styles/base.css`](../assets/styles/base.css), the one place they are written. This is what each is for.

| Token | Role |
| --- | --- |
| `--bg` | The ground: near-black. |
| `--surface`, `--surface-card`, `--surface-raised`, `--surface-hover`, `--surface-button`, `--surface-active` | Steps of the same black, each a little lighter. Hover is one step up. |
| `--outline` | The line around a panel. The one other border is the red outline of a critical toast. |
| `--fg` | Bone: text, and the block that names a thing (a card heading, a pressed button), with dark text on it. |
| `--fg-dim`, `--muted` | Secondary text, and what is disabled. |
| `--fg-bright` | White, for the one value that must stand out. |
| `--accent` | Rust. Spent only on what is active, selected or being grabbed. |
| `--accent-alt` | A lighter rust, for a second step of the accent. |
| `--danger` | Red. Only what is wrong. |
| `--info`, `--ok`, `--warn` | Tints that always arrive with a word. |
| `--focus-ring` | A solid rust rule. |

- One loud colour. If two things on screen are rust, one of them is not the active one.
- A state is never told apart by hue alone: it also gets a block, an inversion or a word.
- Text reaches a contrast of 4.5:1 on its ground.

## Type

One family, [Martian Mono](https://github.com/evilmartians/mono), in two weights.

| Text | Set in |
| --- | --- |
| Labels (`CPU`, `RAM`, a card heading) | Bold capitals, at the smallest size |
| Values (the time, a reading) | Bold |
| Sentences and tooltips | Regular, lowercase |

Capitals are typed by the script, not transformed. ExtraBold appears only in the wordmark, which is why that is shipped as outlines.

## Shape

- Radius 0, always.
- A block is a fill. Nothing inside a surface has a border; the only lines are the outline of a panel and the rule of focus. A toast is a panel of its own, and a critical one has its outline in `--danger`; a critical entry of the notification list has none.
- **Active:** a solid rust block with dark text.
- **Hover:** one surface step lighter, text inverted.
- **Focus:** a solid rust rule. The focused monitor's bar has it outside the bar, on the side facing the windows, so nothing in the bar moves.
- **Disabled:** muted, and the value reads `off`.
- **Readings:** a number behind a small capital label. A value gets colour only when it is wrong.
- **Cards:** a bone heading band, no border.
- **Lists:** a bone band names a card or a section, once. A list inside it is rows of that card, 1px apart over the ground, each headed by a small line, never a band of its own. A toast is a panel of its own and keeps its band.

## Icons

Solid pictograms with square ends, dark on a bone plate. In the bar, a three-letter capital label (`CPU`, `RAM`, `TMP`) replaces an icon wherever one exists.

## Wording

State the fact. Then, at most, one dry remark.

- In the bar and its panels, lowercase: `battery 12%. you knew.` / `nothing playing. good.` / `clock.lua, line 12. it was like that when I got here.`
- In documents, sentence case and the same rule: "Reloads on save. Config, module or sheet: edit, save, look. No restart."
- No exclamation marks, no apology, no emoji, nothing cute. A `!` is allowed as a mark of urgency, never to end a sentence: `! URGENT` on a critical notification, `!3` for unread critical ones.
- Reference text (a table of options, a protocol, an error code) gets no remark at all. Clarity wins every time the two disagree.

The tagline is "It's a bar. It shows the time."

## Badges

A badge in the README is a shields.io image, styled by its URL: `style=for-the-badge` with `labelColor=0c0c0d`. Its value is bone, `color=e6e3dc`. The release alone is rust, in the darker `color=c63d0a`: shields.io draws white text on it, which reaches 5.16:1 there and only 3.12:1 on `#ff5a1f`.

The CI badge is the exception. It sets no `color`, so it keeps the green and red of shields.io and a failure shows, even though its white text falls short of 4.5:1.

## Terminal palette

For a terminal, an editor or a desktop theme that should sit beside the bar. The contrast is measured against the background, `#0c0c0d`.

| | Colour | Contrast |
| --- | --- | --- |
| Background | `#0c0c0d` | |
| Foreground | `#e6e3dc` | 15.3:1 |
| Cursor | `#ff5a1f`, with `#0c0c0d` text | 6.3:1 |
| Selection | `#ff5a1f`, with `#0c0c0d` text | 6.3:1 |

| Slot | Name | Normal | Contrast | Slot | Bright | Contrast |
| --- | --- | --- | --- | --- | --- | --- |
| 0 | black | `#222226` | 1.2:1 | 8 | `#8f8f97` | 6.1:1 |
| 1 | red | `#f44c7c` | 5.7:1 | 9 | `#ff859f` | 8.5:1 |
| 2 | green | `#6eca73` | 9.6:1 | 10 | `#93e195` | 12.5:1 |
| 3 | yellow | `#ff5a1f` | 6.3:1 | 11 | `#ff9466` | 9.0:1 |
| 4 | blue | `#67aaed` | 8.0:1 | 12 | `#8cc3fc` | 10.5:1 |
| 5 | magenta | `#ce83de` | 7.4:1 | 13 | `#e0a4ee` | 10.0:1 |
| 6 | cyan | `#5ecbcb` | 10.1:1 | 14 | `#85e4e3` | 13.2:1 |
| 7 | white | `#b5b3ad` | 9.3:1 | 15 | `#ffffff` | 19.6:1 |

- Slot 0 is a surface, not a text colour: it is the one entry that is not legible on the background, as in most palettes. Comments and other dim text use slot 8.
- **Rust sits in the yellow slot**, so the brand's colour shows up in everyday output. There is no yellow.
- A terminal has no words to go with a colour, so the six hues are further apart than the bar's own tints. Red is a little pinker than `--danger` to keep it away from rust: the two are the closest pair, 11.0 apart (OKLab distance × 100), and green and cyan, and blue and cyan, follow at 11.7.
- Blue, magenta and cyan exist only here. The bar does not use them.
- Bright colours are lighter steps of the same hues.

As a kitty theme, for example:

```conf
background            #0c0c0d
foreground            #e6e3dc
cursor                #ff5a1f
cursor_text_color     #0c0c0d
selection_background  #ff5a1f
selection_foreground  #0c0c0d
color0  #222226
color8  #8f8f97
color1  #f44c7c
color9  #ff859f
color2  #6eca73
color10 #93e195
color3  #ff5a1f
color11 #ff9466
color4  #67aaed
color12 #8cc3fc
color5  #ce83de
color13 #e0a4ee
color6  #5ecbcb
color14 #85e4e3
color7  #b5b3ad
color15 #ffffff
```
