# Core's delivery lookup samples

Copied unchanged from prefrontal's `test-vectors/presence-delivery-v1/` at
tag `presence-delivery-vectors-v1` (commit
`c6ebf1f02ff5ca0603c611c50b58722af66c60a2`). They match the `SHA256SUMS`
beside them in that tree:

    75e14236acd63aaf87e84260ff87e1fb7801b875ee5ce755e438bba2f6fd282d  get-ask.json
    08615924e207e2c44fe9aa9dec3fed10b54e9149fc31805f6bb95708153e2534  get-card.json
    9f1d1f6f9a13579dfc02797e74c0a9ab25596b571179f83edef06fda0a7057e1  get-empty.json
    3c6205fc626b294c53e3db3a3028ee8881d68499b76d2e83ab3ad0035d6642b8  get-mention.json
    f3d32e9103aeb0268e1ec801c41a6f21eb599c8199586c76de6feff241a49733  refused-non-operator.json
    9a46d51f5d3f6007b746a1b55cce0e88697bcb5907d2a450743008bc0ab818a7  refused-too-many-ids.json

Each file is one `presence.delivery_get {ids, kind}` exchange: the request,
the route it came on and core's reply. Core answers where it sent each id it
has a decision for (`desktop`, `phone` or `none`), leaves out ids it has
none for and repeated ids, and refuses more than 100 ids at a time and
callers other than the person's own apps. The app looks up approval cards
this way, since cingulate's cards carry no destination of their own.
