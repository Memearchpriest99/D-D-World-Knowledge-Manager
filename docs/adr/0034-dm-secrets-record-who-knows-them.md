# Secrets record who knows them, and a whole Node can be secret

status: built. Amended 2026-12-30 (known-by tickets 01 to 12, schema 19), and the sections after the amendment were brought in line with it on 2027-01-01. "What does X know" answers wait for ADR 0036. Built first of ADRs 0034 to 0036, which rely on it. Changes the DM Secret of ADR 0012 and adds knowers to it in the way ADR 0028 does for Edges.

## Amendment (DM, 2026-12-30): a secret is something its knowers hide, and nothing is hidden from the DM

The DM is the app's only user, so hiding lore from the DM, or from the AI that answers the DM, protects nobody and makes the answers worse. A secret is now a fact about the World: who knows it, and whether they are hiding it.

| Who knows it | Being hidden | Called |
|---|---|---|
| Everyone | - | Public |
| Some | No | Little known |
| Some | Yes | **Secret** |
| Nobody | Nobody can hide it | Unknown |

- **"Being hidden" is one switch per fact,** not one per knower.
- **The AI always sees everything.** The "Include DM Secrets" switch goes, and with it every rule that depends on it: the "Include secrets" section this ADR had, leaving out secret Nodes and links "with secrets off", earlier chat turns dropped because they read secrets, and World Rules or Era secrets sent only with the switch on. Session Log processing may read secrets too.
- **One search index per Node,** over its full text (this ends the two embeddings of ADR 0012).
- **The agent says that something is a secret when asked.** It does not have to point it out otherwise.
- **"What does X know" is still limited to what X knows.** That is about a correct answer, not about hiding. The rule that such an answer never shows who else knows also stays.
- **View as stays,** as a planning aid. It leaves out what the chosen Audience does not know, and shows the level of the Nodes and Edges that remain, because only the DM uses the app. It never shows who else knows them.
- **One "Known by" field** on Edges, secrets and Nodes: Everyone, Only these, or Nobody, with the "being hidden" switch for Only these. It replaces the empty list, which meant everyone on an Edge and nobody on a secret. An Edge can now be Unknown.
- **The `Secret` Label is no longer built in.** A Node's own Known by field does its job, because the name would be wrong for a Node that is Unknown or Little known. The app shows a badge for the level.
- "DM Secret" is renamed "Secret".
- **Upgrade (schema 19).** Secrets, secret Nodes and secret links with knowers become Secret, and those without become Unknown. An Edge with Audiences becomes Little known, because the file does not say whether they hide it.
- It is built before the World Agent, which relies on it.

Details approved with the spec (DM, 2026-12-30):

- **Deleting the only knower** makes the fact Unknown, on Edges too. ADR 0028 refused that delete because an empty list would have widened to everyone, which can no longer happen.
- **A link made by several secrets** is being hidden only if every one of those secrets that has knowers is.
- **The `Secret` Label is taken off every Node and deleted on upgrade.** A Node left with no Label gets `Unsorted`. If a height band uses the Label, it stays as an ordinary one. Nodes can be filtered by level instead.
- **The current Lore Assistant is given levels and knowers now,** without waiting for the reading step. "What does X know" stays unreliable until ADR 0036 is built.
- **An Edge suggested from a Session Log** starts as Everyone when both ends are Public, and otherwise with the knowers both ends share, or Nobody. The DM can change it before accepting, and Accept is no longer blocked.
- **Session Log prompts do not include secret texts,** although they may: the prompt does not need them and its space is small.
- **Benchmark questions of type `secret` asked "with secrets off" are skipped,** and the secret-leak check goes. Other questions with that mark are asked with secrets on, because most ordinary questions carried it. Old scores cannot be compared with new ones, so the Lore Assistant is scored again as the baseline for the gate in ADR 0036.

## Why secrets have knowers

A DM Secret was one block of hidden text on a Node, with nothing about who in the World knows it. So the World Agent could not answer "what does Silas know?" without either leaving secrets out or claiming that Silas knows them all.

## A Node holds several secrets, each with its knowers

- A secret stays on the Node it is about. "The Duke is a changeling" is a fact about Duke Perrin and belongs on his card.
- A Node may hold any number of secrets. Each has its own text and its own **Known by**: Everyone, Only these or Nobody, set with the same field as on an Edge and a Node. A new secret starts as Nobody.
- **Nobody means that nobody in the World knows, only the DM,** and the card says so. The choice is stored, so an empty list never has a meaning of its own.
- Knowledge is not inherited, as in ADR 0028: a Faction that knows a secret does not pass it to its members.
- Deleting a Node that is a secret's only knower is allowed. The secret then becomes Nobody, which narrows who knows it. An Edge or a Node that only it knew does the same.

We rejected turning each secret into a Node of its own. Every small secret would need a title and a place on the canvas, and existing secrets have no titles to convert.

## Knowing a secret is not knowing who else knows it

A Known by list is the DM's record. Nobody in the World knows it, not even those on it. If Silas and Lady Ysra both know that the Duke is a changeling, neither is taken to know that the other does.

- **An answer about what X knows never shows a Known by list,** or says or hints that anyone else knows the same thing. Code removes the lists before the model sees the lore. This holds for secrets, Nodes and Edges.
- **Asked as the DM,** "who knows the Duke is a changeling?" gives the full list.
- **If X does know that Y knows,** the DM records that as a fact of its own: a secret on Lady Ysra's card, "She knows the Duke is a changeling", known by Silas. Without such a record, the answer to "does Silas know that Ysra knows?" is that the World does not say.
- View as hides the lists too.

## A whole Node can be secret

Some things are secret in themselves, such as a cult nobody knows exists.

- Every Node has its own Known by, with the same choices as an Edge and a secret, so a Node can be Little known, Secret or Unknown. The app shows a badge for the level. (It was first built as a Label named `Secret`, which the amendment replaced.)
- In an answer about what X knows, a Node that X does not know is left out, with its Edges, even if X knows one of them.
- The DM's own canvas still shows everything. **View as** (ADR 0028) leaves out the Nodes and secrets that the chosen Audience does not know.

Separately, a Node that holds at least one secret shows a **has secrets** badge and can be filtered by it. The app sets the badge; it is not a Label. Both are off during View as.

## The AI sees every secret

There is no switch (amendment of 2026-12-30). Asked as the DM, the Lore Assistant gets every secret, each with who knows it. Asked what Silas knows, the World Agent is given only what Silas knows (ADR 0036, not built yet).

## Search

- There is one search index per Node, over its full text, which holds all of its secrets. Every Node is found, whatever its level.
- Knowers are not embedded. The filter by knower runs after search and before anything reaches the model.

## Mentions

An `@` mention in a secret creates an Edge, as any mention does, but the Edge is **a secret link**: it takes its Known by from the secret. Before this, that Edge was known to everyone, so it gave away the link the secret is hiding.

- The Edge joins the Node that holds the secret to the Node it mentions. It says nothing about who knows the secret, and there is never an Edge to a knower for being one. If Duke Perrin's secret reads "He reports to the @Boar Guard", the Edge joins Duke Perrin and the Boar Guard. It does not mean that the Boar Guard knows the secret.
- Those who know the secret know that link, because it is part of what the secret says. The Edge follows the secret's Known by when it changes. If nobody knows the secret, nobody knows the Edge. As above, knowing the Edge does not tell anyone who else knows it.
- A secret link that nobody knows is known by nobody, until a secret at its other end names it. That secret's knowers then know it.
- The agent is given the Edge with its level, and the DM can ask about it like any other. An answer about what X knows uses it only if X knows the secret.
- If the same Node is also mentioned in the public text, the Edge is an ordinary public one. If several secrets mention it, whoever knows any of them knows the Edge.
- The DM's canvas shows it, marked with its level. View as hides it from an Audience that does not know it.

## Choices made before building (DM, 2026-12-28)

- **Renaming a secret link keeps it one.** It becomes public when the same Node is mentioned in public text. (The upgrade below still leaves an Edge renamed before it as public.)
- **Public text may name a Node that is not Public.** The app warns and does not block. A secret known to everyone counts as public text.
- **Deleting a secret does not remove it from older Checkpoints,** and the confirmation says so.
- **Session Logs.** The local model may see the title of every Node that a Session Log names, and the current Edges of those Nodes, whatever their level, but no secret text and no Known by. A suggested Edge starts with what both ends share, as the amendment says.
- **View as is a planning aid, not a screen for players** (DM, 2026-12-29). It leaves out the Nodes, links and secrets that the Audience does not know, on the canvas and the card. The Nodes list, the title search and the mention list always show everything.
- **An Event made from a Session Log that is not Public** (DM, 2026-12-29) gets the log's Known by, unless the DM turns off the switch shown with the conversion. The switch starts on and is shown only for such a log.

## Upgrade

- Schema 17 stores each secret as a row of its own, with its knowers, and drops the old text column. Each Node's text becomes one secret with no knowers. Nothing is split or guessed.
- Schema 18 adds the secret flag on Edges, and the rows that say which secrets make a link secret.
- Schema 19 tells the DM, once, what it changed: how many Nodes and secrets became Secret or Unknown, how many Edges became Little known, and what happened to the `Secret` Label. A World from before schema 17 gets this notice in place of the one of schema 17.
- In a World from before schema 17 that has a custom Label named `Secret`, the Nodes with it become Unknown, because the file names no knowers, and the DM is told how many. The Label itself is retired as the amendment says.
- A mention Edge that came only from a secret becomes a secret link (schema 18), unless the DM renamed or reversed it. Its own Known by list is dropped, with a notice, because the Edge now follows the secret's Known by. The Checkpoint keeps that list. A renamed or reversed one stays as it was, so it may still be public: the DM may have meant it to be, and the file does not say that it came from a mention.

## Consequences

- Changes to the World file, the card editor, search, the Undo step for a Node, View as, and the pinned World Rules, which are pinned whatever their level.
- The benchmark Worlds (ADR 0033) carry knowers on their secrets (ticket 09). Their questions of the form "what does X know" wait for ADR 0036.

## Known gaps

- An Era's secret (ADR 0026) has no Known by. The prompt says that nobody in the World knows it, and it is left out of every "what does X know" answer.
- When an Audience learned something is not recorded, as in ADR 0028.
- A secret link that nobody knows can be taken over by a secret at its other end. Its knowers then see the name the DM gave the link, and a public mention at the first end makes no public link while that lasts.
