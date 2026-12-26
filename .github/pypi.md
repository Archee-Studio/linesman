# Linesman

Tests whether agents can draw machines. It makes drawing jobs from a private key, takes back DXF files, and grades them by their geometry.

**Pre-alpha.** The jobs and the scoring will change. Please don't quote a result yet.

```sh
uv tool install linesman-bench
linesman build --key my.key --out set
linesman grade set answers --key my.key
```

`set/tasks` holds one folder for each job. Your agent's files go in `answers`, in folders with the same names. Keep the key away from the agent, because it makes the answers.

[The jobs, the rules and how the grading works](https://github.com/Archee-Studio/linesman).
