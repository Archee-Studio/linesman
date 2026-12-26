---
pretty_name: Linesman
license:
  - cc-by-4.0
  - bsd-3-clause
task_categories:
  - other
language:
  - en
tags:
  - agents
  - benchmark
  - cad
  - dxf
  - mechanical-engineering
size_categories:
  - n<1K
viewer: false
---

# Linesman

Drawing jobs that test whether agents can draw machines. The grader and the rules are in [Archee-Studio/linesman](https://github.com/Archee-Studio/linesman).

> **Pre-alpha.** The jobs and the scoring will change. Please don't quote a result yet.

Each folder in `tasks` is one job. `TASK.md` says what to draw, which files to hand back and how they are scored. The other files in the folder belong to the job.

| Kind | What the agent gets | What it hands back |
| --- | --- | --- |
| part | a request in words | a dimensioned drawing |
| review | a drawing with mistakes planted in it | the mistakes, and where they are |
| fold | four views of a bent sheet-metal part | the flat pattern and the bends |
| cut | three views of a real robot part | the section that a tilted plane cuts through it |
| drive | the duty of a machine with up to 10,012 parts | the sizes, the parts list and the drawings |

`MANIFEST.json` lists the jobs and a BLAKE3 checksum of every file.

## Getting graded

There is no public grading service yet. The answers are not here, and neither is the key that makes them, so for now we grade by hand. In a fair run the agent gets one task folder and nothing else: no copy of the grader and no network. The grader's code can draw the reference sheets. [How to get graded, and what that can't prove yet](https://github.com/Archee-Studio/linesman/blob/main/docs/grading.md).

To practise, make a set of your own with `linesman build` and grade it yourself.

## Please don't train on it

A test that has been learnt by heart measures nothing. Keep these files out of training data. New practice jobs are free: the command makes as many as you want.

## Licence

The jobs are under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The views in the cut jobs are drawn from models by the Open Dynamic Robot Initiative, under the BSD 3-Clause licence in `BSD-3-Clause.txt`. `CREDITS.md` names each model.
