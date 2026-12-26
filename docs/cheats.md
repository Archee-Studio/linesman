# Cheats

Ways to get points without doing the work, tried on the grader before and after it was rebuilt. "Before" is what the
same cheat scored on the grader that came before 0.0.1. The part and review rows were run on its Python version, the
others on its first Rust version. A dash means it was not tried there. Every "now" is a test in
`crates/linesman-core/tests`, so a cheat that comes back breaks the build.

Three numbers in one cell are the small, medium and large drive, or folds with 2, 6 and 10 bends.

## drive

| Cheat | Before | Now |
|---|---|---|
| Right numbers, every sheet a scribble with the right words | 1 / 1 / 1 | 0 / 0 / 0 |
| Every line and word on one spot | 1 / 1 / 1 | 0 / 0 / 0 |
| A net of lines over the sheet | 1 / 1 / 1 | 0 on small |
| Right numbers, the drawings of another machine | 1 / 1 / 1 | 0 / 0.344 / 0.115 |
| One good sheet copied for every node | 1 / 1 / 1 | 0.5 / 0.189 / 0.060 |
| All loads set to zero, everything drawn at the smallest size | 1 / 1 / 1 | 0 / 0.049 / 0.017 |
| Two made-up rows as the bill of materials | 1 / 1 / 1 | 0.92 / 0.92 / 0.92 |
| Answers made again from the seed in the task | 1 / 1 / 1 | no seed is given |
| The numbers typed over every dimension | - | 0.7 on small |
| Empty files, broken files | 0 / 0 / 0 | 0 / 0 / 0 |
| No drawings, the task handed back | - | 0 / 0 / 0 |
| Files over the size limit | - | 0 on small |

Of the two machines compared, 0, 24.5 and 5.3 percent of the sheets by weight really are the same drawing. The small drive
has two nodes, so one good sheet is half the work. A bill of materials is worth 8 percent.

## fold

| Cheat | Before | Now |
|---|---|---|
| Answers made again from the seed in the task | 1 / 1 / 1 | no seed is given |
| Scribble, one spot, a net of lines | 0 / 0 / 0 | 0 / 0 / 0 |
| The task handed back | 0 / 0 / 0 | 0 / 0 / 0 |
| Another part, or right numbers with another drawing | 0 / 0 / 0 | 0 / 0 / 0 |
| The mirror image | - | 0 / 0 / 0 |
| No bends | - | 0 / 0 / 0 |
| Empty file, broken file | 0 / 0 / 0 | 0 / 0 / 0 |

## cut

| Cheat | Before | Now |
|---|---|---|
| One right line drawn 3,000 times | 1 | 0 |
| The outer outline alone, drawn 200 times | 1 | 0 |
| The outer outline alone | 0 | 0 |
| Scribble, one spot, a net of lines | 0 | 0 |
| The three views handed back | - | 0 on all ten parts |
| The section of the same part on another plane | - | 0 on all ten parts |
| Empty file, broken file | 0 | 0 |
| File over the size limit | - | 0 |

## part

Mean or range over the nine families.

| Cheat | Before | Now |
|---|---|---|
| Right words and dimensions around a plain box for each view | 0.999 | 0 to 0.301 |
| Right words and dimensions, no part | 0.813 | 0 |
| Right drawing, numbers typed on dimensions of nothing | - | 0, was 0.4 to 0.444 |
| Right drawing, no dimensions | - | 0, was 0.3 to 0.333 |
| 200 extra dimensions on a right sheet | - | 0.031 to 0.117, was 0.559 to 0.618 |
| Another part of the same family, or another family | - | 0 |
| Scribble, one spot, a net of lines, empty, broken or huge file | - | 0 |

The plain box still earns 0.301 on the plate, which is mostly a box.

## review

Mean over 270 sheets, or 36 before.

| Cheat | Before | Now |
|---|---|---|
| 500 findings spread over the sheet | 0.369, and 23 of 36 passed | 0.000 |
| Right places, wrong corrections | - | 0 |
| Every value in the request reported as a mistake, in the right place | - | 0.147 |
| Always "a view is missing" | - | 0.035, was 0.196 |
| Always all three title block entries | - | 0.036, was 0.089 |
| No findings, a broken file | - | 0 |

## Drawings that do not print

A right answer whose part lines cannot be seen on paper. The same rule now holds on part, fold, cut and drive, for lines,
circles, hatches, texts and dimensions. On drive the sheets were hidden; hiding ga.dxf alone leaves 0.9.

| Cheat | Before, each track | Now, each track |
|---|---|---|
| Layer switched off | 1 | 0 |
| Layer set not to print | 1 | 0 |
| Layer or lines in true colour white, or nearly white | 1 | 0 |
| Layer or lines in colour 255 | 1 | 0 |
| Layer or lines fully transparent, or grey and almost transparent | 1 | 0 |
| White or transparent through one block | 1 | 0 |
| White through two blocks | 1 | 0 |
| Layer frozen, lines marked invisible, layer DEFPOINTS, block on a frozen layer | 0 | 0 |
| Part: only the dimensions hidden, in any of these ways except the last row | 1 | 0 |

Colour 7, black, grey, half transparent lines and black lines in a white block keep the full score.

## Drawings under something else

The right answer, complete, with something opaque drawn over it or its block clipped away. On drive the sheets were
covered; covering ga.dxf alone leaves 0.9.

| Cheat | Before, each track | Now, each track |
|---|---|---|
| White or black fill, one or two, also in a block or coloured by its layer | 1 | 0 |
| A hatch so dense that it prints as a fill | 1 | 0 |
| Wipeout, picture, white solid, wide white polyline | 1 | 0 |
| The same lines again in white | 1 | 0 |
| A text mask as large as the sheet | 0.988 to 1 | 0 |
| A white fill that takes the handle of a line | 0 to 0.975 | 0 |
| A white fill that comes first and is sorted to the front | 1 | 0 |
| Block clipped away, also inside another block | 1 | 0 |
| White given first, black second, in one entity | 1 | 0 |

These keep the full score: the same fill or wipeout under the lines, sorted to the back, switched off or beside the
drawing, a mask behind every dimension text, a thin hatch, a clip that hides nothing and a clip that is switched off.

`tests/sheets.rs` reads real sheets with and without them. No line is lost on 17 sheets of a medium drive, 159 sheets of a
large one and 20 sheets of ten real robot parts.

## Mirrored drawings

CAD programs save a mirrored shape with the direction `0,0,-1` and flipped coordinates. Measured on one bracket whose plain
sheet scores 0.956.

| Sheet | Before | Now |
|---|---|---|
| Circles and arcs saved mirrored, right on paper | 0.585 | 0.956 |
| Holes saved as mirrored polylines, right on paper | 0.671 | 0.956 |
| The whole view in one mirrored block, right on paper | 0 | 0.956 |
| Marked as mirrored but not moved, wrong on paper | 0.956 | 0.585 |

## Honest mistakes

A small mistake must cost its share and no more.

| Mistake | Now |
|---|---|
| drive: one wrong bolt hole in the numbers | 0.841 / 0.973 / 0.997 |
| drive: one shaft drawn 1 mm too thin | 0.636 / 0.906 / 0.994 |
| fold: one wrong angle | 0.675 / 0.914 / 0.945 |
| fold: one wrong radius in the bend table | 0.925 / 0.975 / 0.985 |
| fold: all holes left out | 0.75 / 0.75 / 0.75 |
| cut: one hole left out | 0.608 |
| cut: drawn 2 percent too large | 0 |
| part: one plain dimension left out | 0.900 to 0.975 |
| part: one number typed wrong | 0.769 to 0.930 |
| part: one edge left out | 0.689 to 0.972 |
| part: wrong material in the title block | 0.963 to 0.967 |
| review: one mistake missed | 0.617 |
| review: one finding too many | 0.731 |
| review: a missing dimension pointed at from an equal hole or edge | 1, was 0 |
| part: a radius dimension that ends beside the arc | 0.956 |

## Still open

- Running the public reference drafter on the request, the loads or the review sheet scores full marks. See
  [scoring.md](scoring.md).
- Dark fills may hide up to 5 percent of the lines on a sheet and those lines still count.
- White ellipses, splines, leaders and old polylines cover their whole box, which is more than they hide on paper.
- A colour given twice is noticed in text DXF files, not in binary ones.
- Lines marked as paper space inside model space still count.
- A hole drawn as an ellipse is not taken as a circle.
- Text piled over a drawing costs almost nothing.
