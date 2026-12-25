# Provider sign-in requirements

Copied unchanged from the vault’s `login-providers-own-client-v1.1` tag, at
claustrum master commit `3933b059`. `SHA256SUMS` covers the producer’s
README and both routes in `login-providers.json`. Its SHA-256 is
`90db8db07ddae3bf53b92fe0755d4589c049817746f01fdb29f31b656f611e87`.

The earlier `login-providers-own-client-v1` tag (`5a2e2eba`, manifest
`97326b28eebc6d20ce31c0ec067c822a1f8b57867554a6c5d1f03237c0c0e306`) lacked
Google's two browser sign-ins: v1.1 adds the `antigravity:google` and
`oauth:google` rows to both routes, with nothing else changed.
