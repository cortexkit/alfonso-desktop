# Avatar vectors

Copied unchanged from the avatar repository's `vectors/` at commit
`27499662d56c9e8f931e2443210b83c95d41bc4b` (tag `avatarkit-wild-v2`). The
first four are byte for byte what the earlier tag `avatarkit-core-only-v1.1`
held:

    29092c973687a3a99ef294aa1fb2fbf68cafe37e7cc61dce1cca5f1ae1ea78b5  wild/wild-port-0005.hex
    fee8f854cd4dc828c7b2c140076591fe079e742c0e33608374fc1ffd65b7e1bd  tree-svg/wild-port-0005__working.svg
    4a688b4e922d0d58bf5f548a99d38a6b4d6593f2527b693217aa7f1382ee52f4  dna/cover_point_count_5.hex
    1ad4697466b22fe5f9b70b9038f2470219765dcb7704a253d55ab6378b1422dc  tree-svg/cover_point_count_5__waiting.svg
    9a999e964f60dee52ef3af5840137a54af799ed24c727123f83a7156d382244f  wild/wild-port-0022.hex
    d2469e486a5f241c03213ac203703a765fdd63c7a95c5fa47324a341ed50d6ec  tree-svg/wild-port-0022__v2__sleepy.svg
    153003e2aad2b69442d45efa89a901a1c21d7be734dec3252d5fbddcc624ab0f  tree-svg/wild-port-0022__v2__working.svg

The `.hex` files are stored genomes as entorhinal's `agent.avatar_read` sends
them: a `creature.wild` version 1 genome, a `creature.classic` version 2
one, and `wild-port-0022`, a `creature.wild` genome whose eyes are stretched
wider than they are tall. `creature.wild` version 2 draws the same genome with
its mood eyelids on the eye, where version 1 drew them beside a stretched
eye; the two `__v2__` files are that genome drawn as version 2. Each `.svg` is what the avatar repository's own serializer writes for
that genome in that mood, so the app's tests check that it hands the renderer
the genome, type, version and mood exactly as stored.
