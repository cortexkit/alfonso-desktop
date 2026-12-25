# Connections that share a name and a sign-in

Service Connections' (plexus) `connections-app-v1.19` samples, copied on
23 December 2026, before the tag. Only the file this app reads newly is here;
the tagged set replaces this folder.

`overview-github-purposes.json` is the body of `connections.overview {}` with
several connections that use one key. Rows can share `name` and `credential`:
they are separate connections. Such a row can have a `purpose`, a short text
for a person that tells it from the others. Every other row has none. Labels
and IDs are synthetic.
