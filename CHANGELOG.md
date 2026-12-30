# Changelog

## [Unreleased]

### Added

- First specification, architecture, decisions, plan, testing and research documents.
- `tsr` tasks, with a check of the documents.
- The Rust workspace, lints, CI, and a check of which crates each process may
  contain and where `unsafe` may be.
- The HTML tokeniser. It passes the html5lib tokeniser tests.
- What each engine is responsible for and how they meet, checked by `tsr crates`.
- Fuzzing, with targets for the HTML tokeniser and tree builder.
- The HTML tree builder and the document tree. Pages that are too large or too
  deep stop with an error. It passes the tree-construction tests of Web Platform
  Tests, except for scripts, quirks mode and `<selectedcontent>`.
- The CSS parser: tokens, rules, declarations and `An+B`, with a fuzz target. It
  passes css-parsing-tests, brought up to date with the standard.
- CSS selectors: which are valid, how specific they are, and which elements they
  match, also in nested rules. A budget ends those that ask for too much work, and
  `:visited` never matches, so that a page cannot learn where the user has been.
  They pass the selector tests of Web Platform Tests that need no scripts.
- Media queries, and `calc()` in them. Most answers are the same for every user, so
  that a page cannot tell machines apart by them. They pass the tests of Web Platform
  Tests that we can read without running scripts.
- The cascade: which rule wins for each element, with layers, nesting, `@media`,
  `@supports`, `!important`, `revert` and custom properties. A budget ends style
  sheets that ask for too much work. It passes the tests of Web Platform Tests that we
  can read without running scripts.
- The layout engine, so far for blocks, their margins, images, floating boxes, lines of
  text with inline boxes, boxes with a `position`, flexboxes, grids, and tables. It tells how far each
  box can be scrolled. OTF Fonts shapes the text and breaks the lines, also
  where wrapping and spacing differ inside a line, so far with the one font that
  comes with the browser. After a change only what it affects is laid out again.
- Drawing: background colours, borders and text as a 2D-Engine scene, in the order of CSS.
  Only what is seen is drawn, and there is a limit on how much that can be. The browser
  does not show it yet.
- Backgrounds of rows, columns and their groups, drawn in the cells and not between them.
- Linear and radial gradients, `background` with places, sizes and repeats, round corners,
  `box-shadow` and `opacity`. A picture that is painted over too often is not drawn.
- An inline box that goes on in another line has no border where it is broken.
- `tsr test:layout`: the tests of Web Platform Tests that state positions in the page, by
  area, with a list of the known failures and why they fail.
- Limits on the work and memory of styles and layout, counted so that a page ends in the
  same way on every machine, and `tsr test:hostile`, which lays out pages made to be deep,
  wide or slow.
- Inline boxes at the top and bottom of their line, with `vertical-align`.
- `align-self` and `justify-self` for boxes with `position: absolute` or `fixed`.
- `justify-self` and `justify-items` for blocks.
- `unicode-bidi`, and with it `<bdi>`, `<bdo>` and the `dir` attribute in a line. An inline
  box begins on the side of its own direction.
- Windows on Wayland, in `otf-browser-os`: pictures, whole and broken scales, the mouse,
  and keys. The browser does not open one yet. `tsr test:window` tries them on a desktop
  without a screen.
- A page works and is drawn on threads of its own, so that a window never waits for it. `tsr
  show -- page.html` shows a file in a window, with the wheel and the arrow keys to scroll.
- What keys type, from the keyboard layout of the desktop: modifiers, AltGr, several
  layouts, and keys that repeat. Accents that wait for a letter do not work yet. `tsr
  test:keymaps` compares it with libxkbcommon, and `tsr test:typing` presses real keys.
- `text-align-last`.
- White space between other text after a `<col>` in a `<template>` is kept.
- A limit on the work for the text of one paragraph, so that no single call holds up a page
  for long.
- `tsr fuzz` fails for a target if too few of its inputs reach what it tests.
- `tsr fuzz:trim` makes the saved inputs of the fuzz targets few again.
- `text-indent` only for the first lines of a block, justified text beside floating boxes,
  and the place of floating and positioned boxes where a line ends, also between text of
  both directions.
- Lines, inline boxes and `vertical-align` use the height of a font in whole pixels. A
  no-break space at the end of a line takes room, and an object with a negative width
  makes room.
- `ex`, `ch`, `cap`, `ic` and `lh` have the sizes of the real font.
- Percentages of heights count when a box gets its width from its content, and columns of a
  flexbox that wraps are as wide as all their lines.
- An item of a flexbox that cannot shrink, and whose `flex-basis` is a percentage or its
  content, can be as narrow as its longest word where the smallest width is asked for.
- Text is set by OTF Fonts 0.11, from crates.io.
- A grid that repeats columns with `auto-fill` or `auto-fit` counts a percentage in its
  `max-width` or padding when it is as wide as its content.
- A grid as wide as its content knows how high its rows are, and repeats columns with
  `auto-fill` as its height allows if it has an `aspect-ratio`.
- The tracks of a grid can be scrolled to, also if nothing is in them.
- Text right in a box that is moved with `position: relative` moves once, not twice.
- A box that can be scrolled, and whose height is a percentage, no longer makes the cell of
  a table that it is in higher.
- The [design for the layout engine](docs/ARCHITECTURE.md#8-layout-engine).
- Computed values: the properties for boxes, text, fonts, borders, flexboxes,
  grids and alignment, with their shorthands, logical properties, `calc()` with percentages, and
  colours. The browser has its own style sheet for HTML. The rest, such as
  backgrounds, is still ignored.
