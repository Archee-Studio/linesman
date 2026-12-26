# Linesman

Tests whether agents can draw machines. It makes drawing jobs from a private key, takes back DXF files, and grades them by their geometry.

**Pre-alpha.** The jobs and the scoring will change. Please don't quote a result yet.

```sh
uv tool install linesman-bench
linesman build --key my.key --out set
linesman grade set answers --key my.key
```

`set/tasks` holds one folder for each job. Your agent's files go in `answers`, in folders with the same names. This package can draw the reference sheets, so an agent that can run it can score without drawing. Give the agent its task folder and nothing else: no key, no package and no network.

[The jobs, the rules and how the grading works](https://github.com/Archee-Studio/linesman).
