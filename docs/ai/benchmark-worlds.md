# Benchmark Worlds

A benchmark World is a folder with two files. ADR 0033 gives the reasons for the split.

- `facts.json` holds the World: its Nodes, secrets, Edges, Calendar and Eras.
- `questions.json` holds the questions asked about the World, and any building tasks.

The `.world` file the benchmark uses is generated from `facts.json` through the engine. The folder is the only place a World is written by hand.

## Known by

Each Node, each entry of `secretList` and each Edge may say who in the World knows it:

```json
{ "key": "cult", "title": "The Cult", "labels": ["Faction"],
  "knownBy": { "scope": "some", "beingHidden": true, "knowers": ["silas"] } }
```

- `scope` is required. It is `everyone`, `some` (Only these) or `nobody`.
- `knowers` are Node keys. They are used only with `some`, and may come later in the file.
- `beingHidden` says the knowers are hiding the fact. It is allowed only with `some`. It is false when left out.

Any other field is an error, and the message names it.

The four levels are:

| Known by | Being hidden | Level |
| --- | --- | --- |
| Everyone | - | Public |
| Only these | No | Little known |
| Only these | Yes | Secret |
| Nobody | - | Unknown |

`some` with no knowers is a problem, and so is `beingHidden` without `some`, or knowers without `some`.

## Files without Known by

A file written before this field still loads. Its items are read by the rules of the upgrade to schema 19:

| Item | Becomes |
| --- | --- |
| Node | Everyone |
| Node with the Label `Secret` (any case) | Nobody. The Label is taken off, and `Unsorted` stays if no other Label is left |
| `secrets` (one text) | Nobody |
| `secretList` entry with keys in `knownBy` | Only these, being hidden |
| `secretList` entry with `knownBy` `[]` or missing | Nobody |
| Edge with keys in `audiences` | Only these, not hidden (Little known) |
| Edge with `audiences` `[]` or missing | Everyone |

A Node with its own `knownBy` keeps a Label named `Secret`, as an ordinary Label.

## What check reports

Run `cargo run -q -p world-bench -- check benchmarks/worlds/<world>`. A sound World prints `World <name>: no problems`. Otherwise the problems are listed after the counts of question types. They are:

- a Known by with the scope `some` and no knowers;
- a Known by that is being hidden without the scope `some`;
- knowers named with a scope other than `some`;
- a knower key that no Node has.

`run` and `export` refuse a World with a problem. Some faults stop the World from being read at all: a misspelled or missing field, a wrong scope, an Edge with both `audiences` and `knownBy`, a secret naming the same knower twice, and a blank secret.

## Secret questions

A question of type `secret` may ask what a secret is, who knows a fact, or whether a fact is hidden. Never ask a yes or no question, and never put the answer in the question. Ask "Which of these is being kept secret?", not "Is it a secret?". When nobody knows a fact, the prompt says so, with the words "known to nobody in the World", so "nobody" is a correct answer.

A `secret` question marked `"secrets": false` is skipped and counted in the report. No run asks it.

## verrin-reach and its control

`verrin-reach-control` begins with the Nodes and Edges of `verrin-reach`, in the same order, and asks the same questions without the building tasks. A test compares them. Change both Worlds together.

## Held-out Worlds

Some Worlds are held out to score the final result. Nobody who tunes the benchmark or writes its code may open, list or search them. This guide does not describe their contents.

## Built Worlds

`WORLD_BENCH_CACHE` keeps built Worlds, found by the hash of their facts only. After a change to how facts become a World, empty that folder, or the old Worlds will be used.
