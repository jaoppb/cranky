# Drawing in Figma

How to draw a proposal in the [Cranky Figma file](https://www.figma.com/design/b0g7xJzMHDk0mgPkMXhjep). When a drawing is needed and how it is approved is in "Design before code" in [`AGENTS.md`](../../AGENTS.md), the look in [`brand.md`](../brand.md), and the file's layout, font and icons in the [`figma-sync`](../../.agents/skills/figma-sync/SKILL.md) skill.

## Where

- Draw in the module's section on the `Bar`, `Status` or `Panels` page. A new module gets a section named after it.
- While the issue is open, the proposal sits beside the rebuild under one heading, `Proposal #<issue>`.
- Make the section look like its neighbours: no fill of its own, no wrapper frame, the same padding and title, and no frame over another.
- Once the change is merged, move the approved frames (move, not copy, so their links keep working) into the rebuild, in place of the old ones, and delete the other variants.

## What to draw

- One frame for each golden case the change adds or alters, named as the case: `<module>/<case>[-vertical]`. An alternative takes ` · B`. No 2x or other scales.
- At least one frame, the default, shows the part inside what surrounds it (bar, popup, panel, screen corner), at real size and on the same ground. A part that reads well alone can clash there.
- Check it in the Blunt block theme only.

## How to build

- Whatever exists on the `System` page is an instance of it. A part used twice and missing there is made a component there first.
- Bind every colour, size and font to a variable or a text style.
- An unchanged neighbour may be a picture from `just gallery`, labelled as one. Everything that changes is built from parts.

## Before you ask for approval

- [ ] Every case on your list is drawn.
- [ ] The parts are instances and the values are bound.
- [ ] The default is shown in context.
- [ ] A greyscale copy of the picture still tells every state apart: the maintainer's 2500 K blue light filter makes `--danger` and `--accent` look almost the same.
- [ ] The unchanged parts match `just gallery`.
- [ ] Whatever the design system lacks is asked for by name.

The request holds the link, the picture, its greyscale copy and the list of cases.
