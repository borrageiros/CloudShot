# src/model — pure logic

Applies to every file in this directory, in addition to the root CLAUDE.md.

- **Pure functions and plain data only.** No I/O, clock, randomness,
  environment, threads, logging or OS/UI crates. `tests/architecture.rs`
  enforces the imports, but the spirit matters too: inject anything that
  changes (time, sizes, scale factors) as a parameter.
- Allowed `crate::` imports: `geom`, `model`, `font`.
- Everything is in **image space** (physical pixels). Visual sizes come from
  `annotation::metrics` × `Element::scale`; never hard-code pixel sizes
  elsewhere.
- Every behaviour change comes with a unit test in the same file. Values
  from `docs/BEHAVIOUR.md` are asserted as written there.
- Keep types small and `Copy` where cheap. Express states with enums, not
  booleans plus comments.
