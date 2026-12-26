# Release

`VERSION` is the version. `Cargo.toml`, `Cargo.lock` and `pyproject.toml` repeat it because their tools need it, and `just check` fails when they differ.

1. Change the version, and add what changed to `CHANGELOG.md`.
2. Run `just licences` if the crates changed, then `just check` and `just test`. All must pass.
3. Merge, then push the tag `v` followed by the version.
4. GitHub builds the packages and drafts the release. Download them, install one on a clean machine and grade something with it.
5. Delete `out`, then make a new key and a new set with `just set KEY`, where `KEY` is a path outside this repository. Keep the key somewhere private with a backup. Losing it means nobody can grade that set again.
6. Upload `out/dataset` to Hugging Face. Look through it first: it must hold no key and no answers.
7. Publish the draft, then upload its packages to PyPI with `uv publish`. PyPI never takes the same version twice.

To grade what someone sends in, use the released version of the command and `linesman grade out/dataset ANSWERS --key KEY --corpus models --blind`.
