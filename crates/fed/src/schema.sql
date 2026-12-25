CREATE TABLE local_state (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    incarnation TEXT NOT NULL,
    ledger_epoch TEXT NOT NULL,
    sequence INTEGER NOT NULL DEFAULT 0 CHECK (sequence >= 0),
    catalog_generation INTEGER NOT NULL DEFAULT 0 CHECK (catalog_generation >= 0)
) STRICT;

CREATE TABLE send_log (
    incarnation TEXT NOT NULL,
    seq INTEGER NOT NULL CHECK (seq >= 0),
    peer TEXT NOT NULL,
    peer_incarnation TEXT NOT NULL,
    peer_ledger_epoch TEXT NOT NULL,
    module TEXT NOT NULL,
    name TEXT NOT NULL,
    state TEXT NOT NULL DEFAULT 'intent' CHECK (state IN ('intent', 'recorded', 'not_sent', 'ambiguous')),
    kind TEXT,
    body BLOB,
    binary INTEGER NOT NULL DEFAULT 0 CHECK (binary IN (0, 1)),
    CHECK ((state = 'recorded' AND kind IS NOT NULL AND body IS NOT NULL)
        OR (state != 'recorded' AND kind IS NULL AND body IS NULL AND binary = 0)),
    PRIMARY KEY (incarnation, seq)
) STRICT;
CREATE INDEX send_order ON send_log (peer, seq);
CREATE INDEX unsettled_order ON send_log (peer, seq) WHERE state = 'intent';
CREATE INDEX sentinel_order ON send_log (peer, peer_ledger_epoch, seq) WHERE state = 'recorded';

CREATE TABLE epoch_poison (
    peer TEXT NOT NULL,
    epoch TEXT NOT NULL,
    reason TEXT NOT NULL,
    PRIMARY KEY (peer, epoch)
) STRICT;

CREATE TABLE pairing (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    record BLOB NOT NULL
) STRICT;

CREATE TABLE pins (
    peer TEXT NOT NULL PRIMARY KEY,
    machine_id BLOB CHECK (length(machine_id) = 16)
) STRICT;
CREATE TABLE tombstones (peer TEXT NOT NULL PRIMARY KEY) STRICT;

CREATE TABLE registry (
    account_binding TEXT NOT NULL,
    peer TEXT NOT NULL,
    row BLOB NOT NULL,
    PRIMARY KEY (account_binding, peer)
) STRICT;

CREATE TABLE account_pin (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    account TEXT NOT NULL,
    key_id TEXT NOT NULL,
    public_key TEXT NOT NULL
) STRICT;
