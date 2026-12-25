# Prefrontal's work.score_report samples

Copied byte for byte from prefrontal's `test-vectors/work-score-report-v1/` at
tag `work-score-report-v1.1` (a lightweight tag pointing directly at commit
`2a3620846feb54fe67528ccef1f75a2c33e1d4a0`; there is no tag object).
Every sample was checked against the producer's
`SHA256SUMS` before copying. That file's SHA-256 digest is
`81c9c21b74c6b5616b07f39f1e3eb5eaa799b386d032b407c083fa0d6cc216ef`.
This tag names the set on Prefrontal's main branch; the samples and
`SHA256SUMS` are unchanged from the untagged copy.

`work.score_report` answers, for a date range, which model scored which
worker model's delivered work: how many scores, how many were rejects, and the
low, median and high score of each pair. The samples are a report with effort
merged, the same split by effort, one filtered to a project, and two filtered
by task difficulty (a lower bound alone and a two-sided range). They also show
models prefrontal can't name, an empty time range, and refusals for a time range
over 366 days, reversed or out-of-range difficulty bounds, and a caller that
isn't the person's app.

`SHA256SUMS` is copied unchanged, as is the producer's README in
`PREFRONTAL-README.md`.
