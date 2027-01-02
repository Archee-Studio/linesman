# linesman

Tests whether agents can draw machines. It writes drawing jobs from a private key, takes back DXF files, and grades them by their geometry. It is pre-alpha.

We build the agents that build the machines that build the world, so that more people get to build and more places get the pump. Its part: tell a drawing that is right from one that only looks right, and be just as strict with itself.

## Where things are

| Path | Holds |
| --- | --- |
| `crates/linesman-core` | the jobs, the reference drawings and the graders |
| `crates/linesman-cli` | the `linesman` command: `build`, `grade` and `calibrate` |
| `docs/scoring.md` | what each kind of job asks for and how it is scored |
| `docs/cheats.md` | the tricks we tried on the grader, and what stops them |
| `docs/grading.md` | how someone outside is graded, and what that can't prove |
| `docs/release.md` | how a version and its set of jobs go out |
| `data` | the open models behind the cut jobs, their licence, and the dataset card |
| `NOTICE` | licences and attribution, including every crate inside the command |

## Around it

| Repository | How it connects |
| --- | --- |
| [gearbox](https://github.com/Archee-Studio/gearbox) | a worked example of the kind of machine the drive jobs ask for |
| [cadaver](https://github.com/Archee-Studio/cadaver) | will read and write the DXF files an agent hands in |
| [archee-studio](https://github.com/Archee-Studio/archee-studio) | the app whose agents should pass this |

## Rules

- A key makes every answer. Never commit, print or upload one. No answer, drawing or model file belongs in this repository.
- Score what is drawn, never what is claimed. Words, layer names and typed-over dimensions prove nothing.
- Every new score comes with an attempt to cheat it. Put the attempt in a test and in `docs/cheats.md`.
- A correct drawing scores 1 whatever tool made it. If one doesn't, the grader is wrong.
- Files handed in are hostile. Read them within the limits in `limits.rs`.
- Any change to a job or a score raises the version. Scores from two versions are never compared.
- No results in this repository while it is pre-alpha.
- No comments in code. The reason for something goes in `docs`.
- Names and notes are in English. Lengths are in millimetres.
- Commits and pull request titles read `type(scope): what changed`, for example `fix(fold): refuse a mirrored part`.
- Commits, pull requests and issues credit people only.

## Check

`just check` needs [just](https://just.systems) and [Bun](https://bun.sh). It checks the layout, the versions, the links and the text. `just test` needs [Rust](https://rustup.rs). It runs the tests, then makes the grader grade its own answers. GitHub runs it after the merge, and before that only for a pull request from a fork, once one of us starts it.
