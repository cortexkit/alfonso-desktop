# Agent Coordination’s model refusal words

`import-model-not-usable.json` is the `import_model_not_usable` entry of
`causes.json` at tag `causes-prefrontal-v1.5` (commit `4b109eb509`, Agent
Coordination 0.1.18). It retains the catalogue’s bytes for that entry, without
its list separator. The desktop uses it only to test the words of this refusal;
its other causes tests keep their existing catalogue.
