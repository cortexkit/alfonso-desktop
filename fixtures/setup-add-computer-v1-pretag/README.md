# Adding this computer: Setup stream and join lines

These are the recordings supplied with the 1 January 2027 contract for the
Setup window, before a tag. The top-level JSONL files come from `ck setup join
--continue --json`, recorded with test account and hub state. They match the
producer's `SHA256SUMS`. The three files in `stream/` come from `ck setup
--stream`: the code is offered, the old sign-in is offered, or a required part
doesn't start and neither is offered. No code appears in the Setup stream.

The stream files were supplied without producer checksum rows. `SHA256SUMS`
here pins all eleven JSONL files copied byte for byte from the supplied set.
