# Getting graded

## By yourself

Make a set with a key of your own, run your agent on it, and grade what it hands back. The README has the commands. This needs nothing from us, and it is the best way to work on an agent. It convinces nobody else, because you hold the answers.

## By us

We publish one set of jobs for each version, [on Hugging Face](https://huggingface.co/datasets/archee-studio/linesman). Its key stays with us.

1. Download the set, and run your agent once on each job. Give it that job's folder and nothing else: no copy of this repository, no `linesman` command, and no way to download either.
2. Zip the answers, with one folder for each job, named like the job.
3. [Open an issue](https://github.com/Archee-Studio/linesman/issues/new?title=Grade%3A%20), attach the zip, and say which agent, model and tools you used, how long it ran, and what it was allowed to reach.
4. We run `linesman grade --blind` by hand and reply with a score for each job. We leave out the notes, because they can give an answer away.

An issue is public, and so is what you attach to it. One try for each agent on each version. Asking again and again would let you find the answers by trial and error.

There is no leaderboard, and no result to quote, until this is past pre-alpha.

## What this can't prove yet

- **How the answers were made.** Nobody watches the run. A person could have drawn them.
- **That the agent didn't use our own code.** To know what a right answer looks like, the grader has to be able to draw one, and its code is public. Someone who feeds it a part, review or drive job can score full marks. Until we run the agents ourselves, in a sealed place, we rely on your word.
- **That the cut jobs are new to it.** They come from public models. An agent that finds the original can cut it instead of reading the views.
- **That the set is still fresh.** Once published, it can end up in training data. A new version gets a new key and new jobs.
- **Small differences.** A set has fewer than forty jobs, so one lucky answer moves the score.
- **That we are fair to ourselves.** We hold the key, and we make agents too. A result for one of our own agents deserves more doubt, not less.

The next step is a sealed run that we start and anyone can repeat. Ideas are welcome in an issue.
