<img alt="Perfectly wrong." src=".github/assets/banner.png">

> **Pre-alpha.** The tasks and the scoring will change. Please don't quote a result yet.
>
> This repository also holds the code that draws the reference sheets. An agent that runs it can score full marks without drawing anything. In a fair run the agent gets the task folder and nothing else: no copy of this repository, no `linesman` command and no network. Whoever holds the key does the grading.

## Would you build what your agent drew?

Linesman gives your agent a drawing job, takes back the file, and compares the lines in it with the part it should be. No language model does the judging, and a good explanation earns nothing.

```sh
uv tool install linesman-bench --find-links https://github.com/Archee-Studio/linesman/releases/expanded_assets/v0.0.1
linesman build --key my.key --out set
```

Each folder in `set/tasks` is one job. Copy it to a place where the agent can't reach the key, this repository or the network. Put the files it makes in `answers`, in a folder with the same name. Then grade them:

```sh
linesman grade set answers --key my.key
```

| Job | What the agent gets | What it hands back |
| --- | --- | --- |
| part | a request in words | a dimensioned drawing of a shaft, a flange, a gear blank |
| review | a drawing with mistakes planted in it | the mistakes, and where they are |
| fold | four views of a bent sheet-metal part | the flat pattern and the bends |
| cut | three views of a real robot part | the section that a tilted plane cuts through it |
| drive | the duty of a machine with up to 10,012 parts | the sizes, the parts list and the drawings |

## The test was wrong

Hubble's main mirror was polished into the wrong shape. The device that tested it had been put together with one lens 1.3 millimetres out of place, so it kept saying the mirror was fine. Two other tests showed the error, and people decided it was those two that were wrong. [NASA wrote it all down](https://ntrs.nasa.gov/citations/19910003124).

A drawing can go wrong the same way. It can be neat, complete and wrong, and so can the test that passes it. An early version of this one gave full marks to a page of scribbles, because the numbers in the file beside it were right.

Somebody cuts metal from a drawing. A pump for a village, a hinge on a hospital bed. They can't ask the paper what it meant, and most places that need the machine have nobody to redraw it. If agents are going to draw for them, the drawing has to be right, and we have to know that it is.

So we attack our own grader and [publish what worked](docs/cheats.md). If you get a bad drawing past it, that is the most useful thing you can send us.

## Get graded

You can grade yourself today, with a key of your own. There is no public grading service yet. For the set we publish, we hold the key and grade by hand. [How that works, and what it can't prove yet](docs/grading.md).

<sub>Photo: [NASA](https://images.nasa.gov/details/8108126)</sub>
