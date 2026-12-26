# Tracks and scoring

Linesman is at 0.0.1. Tasks and scoring will change, so do not quote results yet.

## The five tracks

| Track | The entrant gets | The entrant writes |
|---|---|---|
| part | a request for one part, from nine families: plate, shaft, flange, bushing, gear-blank, bracket, pulley, lever, cover | `sheet.dxf` |
| review | the same kind of request and a sheet with two to four planted mistakes | `findings.json` |
| fold | four views of a folded sheet-metal part | `flat.dxf`, `bends.json` |
| cut | three views of a real open model and a skew plane | `section.dxf` |
| drive | loads and speeds of a drivetrain with 2, 16 or 158 nodes | `design_manifest.json`, `master_bom.json`, `ga.dxf`, `sheets/` |

Every task folder has a `TASK.md` with all the rules an entrant needs. Each part family comes in two levels: `given`
states the sizes, `calc` makes the entrant work some of them out from a standard or a load.

## Scores

Every task scores from 0 to 1. A track scores the mean of its tasks and the set scores the mean of its tracks. A missing,
broken or oversized answer scores 0. Notes in the report can give answers away; `--blind` leaves them out.

Drawings are read as they print on white paper. Whatever is on a layer that is off, frozen or set not to print, is white or
nearly white, or is almost fully transparent does not count, also through blocks. Colour 7 prints black. An entity that
gives two colours or two transparencies is read as the fainter one if that one would not print.

Whatever is drawn later lies on top. Lines, texts and dimensions under a solid or dense hatch, a wipeout, a picture, a
solid, a wide polyline, a text mask or white lines do not count, and neither does what a clipped block cuts off. The order
is the one the file gives, with its sort table. A line at the edge of a fill still counts, and so does a line under small
dark fills such as arrowheads, as long as they hide less than 5 % of the sheet's lines.

### part

The grader finds each view on the sheet and compares its lines with the true part at 0.05 mm: the share that is there
times the share that belongs there. Under one half the sheet scores 0. The square of that number multiplies the rest:

| Part of the score | Weight | Checks |
|---|---|---|
| dimensions | 40 % | `dims.recall`, `dims.attached`, `dims.scale`, `dims.true`, `dims.precision` |
| views | 20 % | `views.present`, `views.section`, `views.aligned`, `views.first_angle` |
| fits | 10 % | `fits.shown` |
| title block | 10 % | `titleblock.fields` |
| drafting | 10 % | `drafting.on_sheet`, `drafting.text`, `drafting.clear`, `drafting.linetypes` |
| surface marks | 10 % | `finish.roughness` |

`gate.opens` and `views.outline` stand before all of them. A dimension counts only when its number is right, its points
lie on the part and the distance between those points is that number. Fits and surface marks count only on such dimensions.
Everything but the dimensions counts in full once half of them are right, and falls to zero with them.
Families without fits or surface marks share the weight among the rest.

### review

A finding counts when its kind and its correction are right and it points within 15 mm of the mistake. For a
missing dimension any edge or centre it could measure will do, in any view that shows it. The score is `review.recall`
times `review.precision`. A missing view and a wrong title field are easy to guess, so each weighs a quarter of any other
mistake in the recall. Every sheet holds at least one mistake of the other kinds.

### fold

The grader folds the flat part again. Panels in the right place make 60 %, holes 25 % and the bend table 15 %. A mirror
image, a part that hits itself, or fewer than 55 % of the panels in place scores 0.

### cut

The drawn and the true outline are compared both ways at 0.25 mm. Up to 2 % off is a full score, 25 % off is 0.

Models whose section is shorter than 100 mm give no task, because almost any plane would then match.

### drive

A node scores its numbers times its sheet. The numbers are worked out again from the loads. The sheet is compared with the
sizes the entrant states, and the match is squared. The general arrangement and the bill of materials count only as far as
the nodes do.

The strength rules are short models printed in `TASK.md`. They are not ISO 6336. The bearing catalogue belongs to the
task: sizes follow ISO 15 and ISO 355, and the ratings are computed from them, so they are no maker's values:

- ball: C = 0.019 (D - d)^1.8 ((D + d) / (D - d))^(2/3) kN
- tapered: C = 0.033 (D - d) B ((D + d) / (D - d))^0.75 kN

One e, X and Y stands for all ball bearings and one for all tapered ones. Real catalogues vary them with size and load.

## How answers stay private

Tasks are made from a key, a file with 64 hexadecimal digits. `linesman build` writes the tasks and never the answers, and
it refuses to put the key among them. `linesman grade` makes the answers again from the key. Whoever holds the key holds
every answer, so the holder of the key has to do the grading. Anyone can build a set with a key of their own and grade
others with it.

No service grades answers for outsiders yet.

## What the score does not prove

- The code that draws the reference sheets is public. An entrant that runs it on a part or drive task, or compares a review
  sheet with it, can score full marks without drawing anything itself. Entrants must work without this repository and
  without the package, and a result that nobody watched proves little.
- The cut models are public. An entrant that recognises one can cut the original.
- A drawing can score 1 and still be a poor one to work from. The grader does not judge layout beyond the drafting checks.
- Many drive nodes come out alike, because sizes come from short lists. A sheet drawn for another machine can be right by
  chance.
- The number of equal holes, as in `4x`, is not checked.
