# Source

Replies of the CortexKit catalog service with invented connectors. Its repository
is private, so the links in `README.md`, which is the catalog's own, don't open;
its tag is `connectors-directory-vectors-v1.1`. The sha256 of `SHA256SUMS` is
`e28adb9c223a0ac6a72f84aacf2d8655bddcdb1614ba15c476705ca69547c297`, and every file
except this note is copied byte for byte.

The directory under `/v1/connectors/` is a public read with no credential.
Connector icons come only from `/v1/connectors/icons/{sha256}` on the catalog's
own host; the app never fetches a vendor's icon address.

An entry's `kind` is always `mcp_server`, and `category` comes from a closed list.
