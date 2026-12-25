# Catalog review samples

Source: `cortexkit/entorhinal`, `test-vectors/catalog-review-v2/`, tag
`catalog-review-v2.20`, commit `ee9843e3f8b738b1ee221c33021cfab25e1db24b`.
The SHA-256 of `SHA256SUMS` is `b325372cacbafe02752903403e86c0900da89a69ec747e1bf0a345d1670ec57d`.
All files except this note are unchanged from the tag. Run `shasum -a 256 -c SHA256SUMS`
in this folder to check them.

The eleven `google-slack-*.json` files cover nine installations and two
updates on both routes. The tests read the original replies and check the
Fonso choices, the sign-in and each requested account permission together.
The updates add Gmail draft and send access and a test-only Slack permission.

`hire-github-skills.json` holds reviews of a persona whose two skills are
pinned to a commit on GitHub: such a row has `source` and `content_sha256`
in place of a publisher.

`incomplete.json` names the packages that could not be checked. The Linear
update in `plugin-update-picks-note.json` keeps existing access and puts a
note under the Fonso picker. The companion `-consumer.json` is the exchange
between services, not a call from the app.

`plugin-picks-packages.json` asks one question for several plugins: such a
list names them in `packages`, and comes only to an app that says it accepts
`picks.packages`. Its split case is the same review for an app that doesn't.

`update-removed-and-github.json` holds updates that drop a package, drop a
skill pinned on GitHub, and move such a skill to another commit.

`phone-checked.json` distinguishes the phone's checked install, update and
approval requests from Desktop's requests for the same reviews.

`plugin-picks.json` records a list of Fonsos that can use the plugin. An
empty selection on such a list is an explicit answer (`plugin-picks-empty.json`).
When a plugin has no server, the review has no such question and the request
omits selections (`plugin-connectorless.json`).

The Google Mail and Slack installation reviews list the permissions the
plugin requests from the account. The update reviews show changes to
actions, the server, sign-ins and how the server lists its tools. These
are complete installer replies, distinct from the Service Connections
examples in `fixtures/plugin-review-v2/`.

`in-use.json` includes a complete list of two uses and a list showing the
first 256 of 257 uses, each recorded on both paired routes.

In `sections.json`, the package rows have the same fields as in the
`catalog-review-v2` recordings. A `from_server` connector lists its tools
after connection; missing counts are not zeroes. A `card_section` is the
service’s plain text report for the packages it names.
